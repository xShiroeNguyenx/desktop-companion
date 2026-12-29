// Nén và giải nén file cho 📦 thả file vào pet (PLAN.md 23). Module này không biết gì về
// Tauri: nhận đường dẫn, trả kết quả; phần hỏi và báo trên pet ở file_drop.rs.
//
// Luật giữ an toàn cho file của người dùng:
// - Không bao giờ đụng tới file gốc, không bao giờ ghi đè file có sẵn (tự thêm " (2)").
// - Ghi vào chỗ tạm `.part` ngay cạnh đích, kiểm xong mới đổi tên. Lỗi hay huỷ thì dọn chỗ tạm.
// - Nén xong đọc lại TOÀN BỘ file nén, so CRC và số byte: người dùng có thể xoá bản gốc vì tin
//   vào câu "xong rồi" của pet.
// - Giải nén: đường dẫn trong file nén là dữ liệu lạ. Có `..` hay đường dẫn tuyệt đối thì từ
//   chối cả file; symlink thì bỏ qua; không ghi quá số byte file nén khai báo; file từ mạng thì
//   file con cũng mang dấu "từ mạng" để Windows còn cảnh báo khi chạy.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sevenz_rust2::encoder_options::{EncoderOptions, Lzma2Options};
use sevenz_rust2::{
    ArchiveEntry, ArchiveReader, ArchiveWriter, EncoderConfiguration, EncoderMethod, Error as SevenError, Password,
    SourceReader,
};
use zip::result::ZipError;

use crate::reminders;

/// Trần số mục trong một lần nén / giải nén: giữ RAM cho danh sách ở mức vừa phải.
pub const MAX_ITEMS: usize = 200_000;
/// Luôn chừa lại ngần này trên ổ đĩa.
const DISK_RESERVE: u64 = 200 * 1024 * 1024;
const BUF: usize = 256 * 1024;
/// Mức nén .7z, đo 2026-12-29 trên 12,4 MB code: mức 6 ra 1,27 MB, mức 9 ra 1,26 MB, WinRAR mức
/// cao nhất 1,45 MB. RAM đỉnh ~310 MB với 4 luồng, nên không đáng lên cao hơn.
const LEVEL: u32 = 6;
const CHUNK: u64 = 32 * 1024 * 1024;
/// Đổi tên thư mục vừa ghi xong có thể bị trình diệt virus giữ lại một lúc.
const RENAME_TRIES: u32 = 12;

// ─── Loại file, lỗi, tiến độ ─────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    SevenZ,
    Zip,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::SevenZ => "7z",
            Format::Zip => "zip",
        }
    }
}

/// Một thứ vừa thả vào pet là gì.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Mở được.
    Archive(Format),
    /// File nén nhưng app chưa đọc được: mời mở bằng app của máy.
    Foreign,
    /// File hay thư mục thường.
    Plain,
}

/// Chỉ nhìn đuôi file: .docx, .jar cũng là zip nhưng người dùng thả vào là để nén.
pub fn kind_of(path: &Path) -> Kind {
    let ext = path.extension().and_then(OsStr::to_str).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "zip" => Kind::Archive(Format::Zip),
        "7z" => Kind::Archive(Format::SevenZ),
        "rar" | "tar" | "gz" | "tgz" | "bz2" | "tbz2" | "xz" | "txz" | "zst" | "cab" | "lzh" | "arj" => Kind::Foreign,
        _ => Kind::Plain,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    /// File nén có mật khẩu.
    Password,
    /// Kiểu nén bên trong app chưa đọc được.
    Unsupported,
    /// File nén hỏng hoặc thiếu.
    Broken,
    /// Có đường dẫn trỏ ra ngoài thư mục đích.
    Unsafe,
    /// Ổ đĩa không đủ chỗ: cần / còn (byte); 0 = không biết con số.
    NoSpace { need: u64, free: u64 },
    TooMany,
    /// Thả cả ổ đĩa, hay thứ không có thư mục cha để đặt kết quả vào.
    NoParent,
    /// Thư mục rỗng, hoặc mọi file đều không đọc được.
    Nothing,
    /// Không được phép đọc / ghi ở đường dẫn này.
    Denied(PathBuf),
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

fn io_err(e: io::Error, path: &Path) -> Error {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Error::NoSpace { need: 0, free: 0 },
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Error::Denied(path.to_path_buf()),
        _ => Error::Other(e.to_string()),
    }
}

fn seven_err(e: SevenError, path: &Path) -> Error {
    match e {
        SevenError::PasswordRequired | SevenError::MaybeBadPassword(_) => Error::Password,
        SevenError::UnsupportedCompressionMethod(m) if m.to_ascii_uppercase().contains("AES") => Error::Password,
        SevenError::UnsupportedCompressionMethod(_)
        | SevenError::Unsupported(_)
        | SevenError::UnsupportedVersion { .. }
        | SevenError::ExternalUnsupported
        | SevenError::MaxMemLimited { .. } => Error::Unsupported,
        // Bộ giải mã báo dữ liệu sai bằng lỗi đọc: phân biệt với lỗi thật của ổ đĩa.
        SevenError::Io(e, _) | SevenError::FileOpen(e, _) => match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => {
                Error::Broken
            }
            _ => io_err(e, path),
        },
        _ => Error::Broken,
    }
}

fn zip_err(e: ZipError, path: &Path) -> Error {
    match e {
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => Error::Password,
        ZipError::UnsupportedArchive(_) => Error::Unsupported,
        ZipError::Io(e) => match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => {
                Error::Broken
            }
            _ => io_err(e, path),
        },
        _ => Error::Broken,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Đang đếm file.
    Look = 0,
    Pack = 1,
    /// Đọc lại file nén vừa tạo.
    Check = 2,
    Unpack = 3,
}

/// Tiến độ dùng chung giữa luồng làm việc và luồng báo lên pet.
#[derive(Default)]
pub struct Progress {
    phase: AtomicU64,
    done: AtomicU64,
    total: AtomicU64,
    cancel: Arc<AtomicBool>,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Giai đoạn đang chạy và phần trăm (None = chưa biết tổng).
    pub fn now(&self) -> (Phase, Option<u8>) {
        let phase = match self.phase.load(Ordering::SeqCst) {
            1 => Phase::Pack,
            2 => Phase::Check,
            3 => Phase::Unpack,
            _ => Phase::Look,
        };
        let total = self.total.load(Ordering::SeqCst);
        let done = self.done.load(Ordering::SeqCst).min(total);
        (phase, (total > 0).then(|| (done as f64 * 100.0 / total as f64) as u8))
    }

    fn start(&self, phase: Phase, total: u64) {
        self.done.store(0, Ordering::SeqCst);
        self.total.store(total, Ordering::SeqCst);
        self.phase.store(phase as u64, Ordering::SeqCst);
    }

    fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    fn check(&self) -> Result<()> {
        if self.cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Người dùng đã bấm huỷ thì lỗi nào cũng chỉ là hệ quả của việc huỷ.
    fn or_cancelled(&self, e: Error) -> Error {
        if self.cancelled() {
            Error::Cancelled
        } else {
            e
        }
    }
}

// ─── Đặt tên ─────────────────────────────────────────────────────────────────

/// Tên (chưa có đuôi) cho file nén: một file thì lấy tên file, một thư mục thì lấy nguyên tên
/// thư mục, nhiều thứ thì lấy tên thư mục chứa chúng.
pub fn output_stem(paths: &[PathBuf]) -> String {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let stem = match paths {
        [one] if one.is_dir() => name(one),
        [one] => one.file_stem().map(|n| n.to_string_lossy().into_owned()),
        [first, ..] => first.parent().and_then(name),
        [] => None,
    };
    stem.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "files".into())
}

/// Đường dẫn chưa có gì ở đó: `tên.7z`, rồi `tên (2).7z`…
pub fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let dot = if ext.is_empty() { "" } else { "." };
    let mut path = dir.join(format!("{stem}{dot}{ext}"));
    let mut n = 2;
    while fs::symlink_metadata(&path).is_ok() {
        path = dir.join(format!("{stem} ({n}){dot}{ext}"));
        n += 1;
    }
    path
}

/// Tên có hợp với tên file Windows không; ký tự cấm thì thay bằng `_` (file nén tạo trên máy
/// Mac / Linux có thể chứa `:` hay `?`). Kiểm như nhau trên mọi hệ: file có thể chép sang máy khác.
fn clean_part(part: &str) -> String {
    let mut out: String = part
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    // Windows tự cắt dấu chấm / khoảng trắng ở cuối: "a." và "a" thành một.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
        out.push('_');
    }
    let base = out.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| {
        base.strip_prefix(p).is_some_and(|r| {
            let mut c = r.chars();
            matches!((c.next(), c.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
        })
    };
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT") {
        out.insert(0, '_');
    }
    out
}

/// Đường dẫn tương đối an toàn cho một mục trong file nén. None = trỏ ra ngoài (`..`, đường
/// dẫn tuyệt đối, có ổ đĩa): coi cả file nén là đáng ngờ.
pub fn safe_relative(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let b = name.as_bytes();
    if name.starts_with('/') || name.contains('\0') || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => out.push(clean_part(p)),
        }
    }
    // Chốt cuối: dù làm sạch thế nào, kết quả cũng chỉ được gồm các phần tên thường.
    (!out.as_os_str().is_empty() && out.components().all(|c| matches!(c, Component::Normal(_)))).then_some(out)
}

// ─── Đếm file ────────────────────────────────────────────────────────────────

pub struct Item {
    path: PathBuf,
    /// Tên trong file nén, ngăn bằng `/`.
    name: String,
    dir: bool,
    size: u64,
}

#[derive(Default)]
pub struct Scan {
    items: Vec<Item>,
    pub files: u64,
    pub bytes: u64,
    /// Những thứ không đọc được (đang bị app khác khoá, không có quyền, lối tắt hệ thống).
    pub skipped: Vec<String>,
}

/// Liệt kê mọi thứ sẽ nén. Mở thử từng file: file đang bị khoá thì bỏ qua và ghi tên lại, để
/// người dùng biết ngay từ đầu chứ không hỏng cả lần nén.
pub fn scan(paths: &[PathBuf], p: &Progress) -> Result<Scan> {
    p.start(Phase::Look, 0);
    let mut out = Scan::default();
    let mut used = HashSet::new();
    for path in paths {
        let Some(base) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return Err(Error::NoParent);
        };
        // Hai thứ trùng tên từ hai thư mục khác nhau.
        let mut name = base.clone();
        let mut n = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("({n}) {base}");
            n += 1;
        }
        // Đi từng thư mục bằng ngăn xếp: cây sâu không làm tràn stack.
        let mut stack = vec![(path.clone(), name)];
        while let Some((path, name)) = stack.pop() {
            p.check()?;
            if out.items.len() >= MAX_ITEMS {
                return Err(Error::TooMany);
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                out.skipped.push(name);
                continue;
            };
            // Symlink / junction: đi theo thì có thể lặp vô tận hoặc kéo theo cả ổ đĩa khác.
            if meta.file_type().is_symlink() {
                out.skipped.push(name);
            } else if meta.is_dir() {
                match fs::read_dir(&path) {
                    Ok(list) => {
                        let mut kids: Vec<_> = list.flatten().map(|e| e.file_name()).collect();
                        kids.sort();
                        for kid in kids.into_iter().rev() {
                            stack.push((path.join(&kid), format!("{name}/{}", kid.to_string_lossy())));
                        }
                        out.items.push(Item { path, name, dir: true, size: 0 });
                    }
                    Err(_) => out.skipped.push(name),
                }
            } else if File::open(&path).is_ok() {
                out.files += 1;
                out.bytes += meta.len();
                out.items.push(Item { path, name, dir: false, size: meta.len() });
            } else {
                out.skipped.push(name);
            }
        }
    }
    if out.files == 0 {
        return Err(Error::Nothing);
    }
    Ok(out)
}

// ─── Nén ─────────────────────────────────────────────────────────────────────

/// Đọc một file, chỉ mở khi tới lượt (thư mục vài chục nghìn file không mở cùng lúc được), báo
/// tiến độ và dừng ngay khi người dùng huỷ.
struct Feed {
    path: PathBuf,
    file: Option<BufReader<File>>,
    ended: bool,
    p: Arc<Progress>,
    /// Tổng byte đã đọc của cả lần nén, để so với lúc kiểm lại.
    read: Arc<AtomicU64>,
    /// File đọc hỏng giữa chừng, để báo đúng tên.
    failed: Arc<std::sync::Mutex<Option<(PathBuf, io::ErrorKind)>>>,
}

impl Read for Feed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ended {
            return Ok(0);
        }
        if self.p.cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        let fail = |e: io::Error| {
            *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some((self.path.clone(), e.kind()));
            e
        };
        if self.file.is_none() {
            self.file = Some(BufReader::with_capacity(BUF, File::open(&self.path).map_err(fail)?));
        }
        let n = match self.file.as_mut() {
            Some(f) => f.read(buf).map_err(fail)?,
            None => 0,
        };
        if n == 0 && !buf.is_empty() {
            self.file = None;
            self.ended = true;
        }
        self.p.add(n as u64);
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

#[derive(Debug)]
pub struct Packed {
    pub path: PathBuf,
    pub before: u64,
    pub after: u64,
}

/// Xoá chỗ tạm khi ra khỏi hàm mà chưa `keep`: lỗi, huỷ, hay return sớm đều dọn.
struct Part {
    path: PathBuf,
    armed: bool,
}

impl Part {
    fn keep(mut self) {
        self.armed = false;
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let r = if self.path.is_dir() { fs::remove_dir_all(&self.path) } else { fs::remove_file(&self.path) };
        if let Err(e) = r {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("[archive] không dọn được chỗ tạm: {e}");
            }
        }
    }
}

fn threads() -> u32 {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    (cores / 2).clamp(1, 4) as u32
}

/// Nén `scan` thành `stem.<đuôi>` trong `dir`.
pub fn pack(scan: Scan, dir: &Path, stem: &str, format: Format, p: &Arc<Progress>) -> Result<Packed> {
    let part = Part { path: free_path(dir, &format!("{stem}.{}", format.ext()), "part"), armed: true };
    let out = File::create_new(&part.path).map_err(|e| io_err(e, dir))?;
    p.start(Phase::Pack, scan.bytes);

    let read = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(std::sync::Mutex::new(None));
    let feed = |path: PathBuf| Feed {
        path,
        file: None,
        ended: false,
        p: p.clone(),
        read: read.clone(),
        failed: failed.clone(),
    };
    let files = scan.files;
    let written = match format {
        Format::SevenZ => pack_7z(scan, out, feed, p, &part.path),
        Format::Zip => pack_zip(scan, out, feed, &part.path),
    };
    if let Err(e) = written {
        // Lỗi ở file nguồn thì báo tên file nguồn, đừng đổ cho file nén.
        let src = failed.lock().unwrap_or_else(|e| e.into_inner()).take();
        return Err(p.or_cancelled(match src {
            Some((path, _)) => Error::Denied(path),
            None => e,
        }));
    }

    let before = read.load(Ordering::SeqCst);
    p.start(Phase::Check, before);
    let (n, bytes) = verify(&part.path, format, p).map_err(|e| p.or_cancelled(e))?;
    if (n, bytes) != (files, before) {
        return Err(Error::Other(format!("check failed: {n}/{files} files, {bytes}/{before} bytes")));
    }
    p.check()?;

    let after = fs::metadata(&part.path).map_err(|e| io_err(e, dir))?.len();
    let path = free_path(dir, stem, format.ext());
    rename(&part.path, &path)?;
    part.keep();
    Ok(Packed { path, before, after })
}

fn pack_7z(scan: Scan, out: File, feed: impl Fn(PathBuf) -> Feed, p: &Progress, part: &Path) -> Result<()> {
    let err = |e| seven_err(e, part);
    let mut w = ArchiveWriter::new(out).map_err(err)?;
    let mut opt = Lzma2Options::from_level_mt(LEVEL, threads(), CHUNK);
    opt.set_cancellation(p.cancel.clone());
    w.set_content_methods(vec![EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(EncoderOptions::Lzma2(opt))]);

    let (dirs, mut files): (Vec<_>, Vec<_>) = scan.items.into_iter().partition(|i| i.dir);
    for d in dirs {
        w.push_archive_entry(ArchiveEntry::from_path(&d.path, d.name), None::<File>).map_err(err)?;
    }
    // Cùng đuôi nằm cạnh nhau thì nén nhỏ hơn (7-Zip cũng xếp vậy).
    files.sort_by_cached_key(|i| (i.path.extension().map(OsStr::to_ascii_lowercase), i.name.clone()));
    // File rỗng không có dữ liệu để đưa vào khối nén chung.
    let (full, empty): (Vec<_>, Vec<_>) = files.into_iter().partition(|i| i.size > 0);
    for f in empty {
        let entry = ArchiveEntry::from_path(&f.path, f.name);
        w.push_archive_entry(entry, None::<File>).map_err(err)?;
    }
    if !full.is_empty() {
        let entries = full.iter().map(|i| ArchiveEntry::from_path(&i.path, i.name.clone())).collect();
        let readers = full.into_iter().map(|i| SourceReader::new(feed(i.path))).collect();
        w.push_archive_entries(entries, readers).map_err(err)?;
    }
    let mut out = w.finish().map_err(|e| io_err(e, part))?;
    out.flush().and_then(|_| out.sync_all()).map_err(|e| io_err(e, part))
}

fn pack_zip(scan: Scan, out: File, feed: impl Fn(PathBuf) -> Feed, part: &Path) -> Result<()> {
    let offset = reminders::local_offset_min();
    let mut w = zip::ZipWriter::new(BufWriter::with_capacity(BUF, out));
    for i in scan.items {
        let meta = fs::metadata(&i.path).ok();
        let mut opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            // Dạng zip64 cho file từ ~4 GB; chừa lề vì file có thể dài thêm trong lúc đọc.
            .large_file(i.size > 3_900_000_000);
        if let Some(t) = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| dos_time(t, offset)) {
            opt = opt.last_modified_time(t);
        }
        #[cfg(unix)]
        if let Some(m) = &meta {
            use std::os::unix::fs::PermissionsExt;
            opt = opt.unix_permissions(m.permissions().mode());
        }
        if i.dir {
            w.add_directory(i.name, opt).map_err(|e| zip_err(e, part))?;
        } else {
            w.start_file(i.name, opt).map_err(|e| zip_err(e, part))?;
            io::copy(&mut feed(i.path), &mut w).map_err(|e| io_err(e, part))?;
        }
    }
    let mut out = w.finish().map_err(|e| zip_err(e, part))?;
    out.flush().and_then(|_| out.get_ref().sync_all()).map_err(|e| io_err(e, part))
}

/// Giải mã toàn bộ file nén mà không ghi ra đâu cả: CRC từng file được thư viện so. Trả về
/// (số file, số byte).
fn verify(path: &Path, format: Format, p: &Progress) -> Result<(u64, u64)> {
    let (mut files, mut bytes) = (0u64, 0u64);
    walk(path, format, p, &mut |e, r| {
        if !e.dir {
            files += 1;
            bytes += copy(r, &mut io::sink(), u64::MAX, p, path)?;
        }
        Ok(())
    })?;
    Ok((files, bytes))
}

fn copy(r: &mut dyn Read, w: &mut dyn Write, max: u64, p: &Progress, path: &Path) -> Result<u64> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        p.check()?;
        let n = match r.read(&mut buf) {
            Ok(0) => return Ok(total),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // Lỗi khi đọc ra từ bộ giải mã = dữ liệu nén hỏng.
            Err(_) => return Err(Error::Broken),
        };
        total += n as u64;
        if total > max {
            return Err(Error::Broken);
        }
        w.write_all(&buf[..n]).map_err(|e| io_err(e, path))?;
        p.add(n as u64);
    }
}

// ─── Đọc file nén ────────────────────────────────────────────────────────────

/// Một mục trong file nén, chung cho .7z và .zip.
struct Entry<'a> {
    name: &'a str,
    dir: bool,
    link: bool,
    size: u64,
    modified: Option<SystemTime>,
}

type OnEntry<'a> = &'a mut dyn FnMut(&Entry, &mut dyn Read) -> Result<()>;

/// Phần quyền Unix nằm ở nửa trên thuộc tính của .7z; 0x400 = reparse point của Windows.
fn is_link_attr(attr: u32) -> bool {
    (attr >> 16) & 0o170000 == 0o120000 || attr & 0x400 != 0
}

fn open_7z(path: &Path) -> Result<ArchiveReader<BufReader<File>>> {
    let file = File::open(path).map_err(|e| io_err(e, path))?;
    let mut r = ArchiveReader::new(BufReader::with_capacity(BUF, file), Password::empty()).map_err(|e| seven_err(e, path))?;
    r.set_thread_count(threads());
    Ok(r)
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<BufReader<File>>> {
    let file = File::open(path).map_err(|e| io_err(e, path))?;
    zip::ZipArchive::new(BufReader::with_capacity(BUF, file)).map_err(|e| zip_err(e, path))
}

/// Tên trong .zip: chuẩn cũ coi tên là CP437, nhưng nhiều công cụ ghi UTF-8 mà quên bật cờ.
fn zip_name(name: &str, raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(utf8) if !raw.is_ascii() => utf8.to_string(),
        _ => name.to_string(),
    }
}

/// Đi qua từng mục theo thứ tự trong file nén, đưa dữ liệu đã giải mã cho `each`.
fn walk(path: &Path, format: Format, p: &Progress, each: OnEntry) -> Result<()> {
    match format {
        Format::SevenZ => {
            let mut r = open_7z(path)?;
            // Lỗi của `each` phải đi vòng qua kiểu lỗi của thư viện.
            let mut inner = None;
            let res = r.for_each_entries(|e, rd| {
                let entry = Entry {
                    name: e.name(),
                    dir: e.is_directory(),
                    link: e.has_windows_attributes && is_link_attr(e.windows_attributes()),
                    size: e.size(),
                    modified: e.has_last_modified_date.then(|| e.last_modified_date().into()),
                };
                match p.check().and_then(|_| each(&entry, rd)) {
                    Ok(()) => Ok(true),
                    Err(err) => {
                        inner = Some(err);
                        Err(SevenError::Other("stopped".into()))
                    }
                }
            });
            match (inner, res) {
                (Some(e), _) => Err(e),
                (None, Err(e)) => Err(seven_err(e, path)),
                (None, Ok(())) => Ok(()),
            }
        }
        Format::Zip => {
            let mut z = open_zip(path)?;
            let offset = reminders::local_offset_min();
            for i in 0..z.len() {
                p.check()?;
                let mut f = z.by_index(i).map_err(|e| zip_err(e, path))?;
                let name = zip_name(f.name(), f.name_raw());
                let entry = Entry {
                    name: &name,
                    dir: f.is_dir(),
                    link: f.is_symlink(),
                    size: f.size(),
                    modified: f.last_modified().and_then(|t| from_dos_time(t, offset)),
                };
                each(&entry, &mut f)?;
            }
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peek {
    pub files: u64,
    /// Tổng số byte sau khi bung ra, theo khai báo trong file nén.
    pub bytes: u64,
}

/// Đọc mục lục, chưa giải nén gì: số file, dung lượng, có mật khẩu không, có đường dẫn lạ không.
pub fn peek(path: &Path, format: Format) -> Result<Peek> {
    let mut out = Peek { files: 0, bytes: 0 };
    let mut add = |name: &str, dir: bool, size: u64| -> Result<()> {
        // Mục "./" chỉ chính thư mục đích: vô hại.
        if safe_relative(name).is_none() && !matches!(name, "." | "./") {
            return Err(Error::Unsafe);
        }
        if !dir {
            out.files += 1;
            out.bytes = out.bytes.checked_add(size).ok_or(Error::Broken)?;
        }
        Ok(())
    };
    let count = match format {
        Format::SevenZ => {
            let r = open_7z(path)?;
            let a = r.archive();
            for (i, e) in a.files.iter().enumerate() {
                if a.is_file_encrypted(i) {
                    return Err(Error::Password);
                }
                add(e.name(), e.is_directory(), e.size())?;
            }
            a.files.len()
        }
        Format::Zip => {
            let mut z = open_zip(path)?;
            for i in 0..z.len() {
                let f = z.by_index_raw(i).map_err(|e| zip_err(e, path))?;
                if f.encrypted() {
                    return Err(Error::Password);
                }
                add(&zip_name(f.name(), f.name_raw()), f.is_dir(), f.size())?;
            }
            z.len()
        }
    };
    if count > MAX_ITEMS {
        return Err(Error::TooMany);
    }
    if count == 0 {
        return Err(Error::Nothing);
    }
    Ok(out)
}

// ─── Giải nén ────────────────────────────────────────────────────────────────

#[derive(Debug)]
pub struct Unpacked {
    /// Thư mục (hay file, nếu bên trong chỉ có đúng một file) vừa bung ra.
    pub path: PathBuf,
    pub files: u64,
    pub skipped: Vec<String>,
}

/// Giải nén `path` ra ngay cạnh nó. Mọi thứ vào một thư mục mới, trừ khi bên trong đã gói sẵn
/// trong đúng một thư mục (hay chỉ có một file) thì đưa thẳng cái đó ra, khỏi lồng hai lớp.
pub fn unpack(path: &Path, format: Format, p: &Progress) -> Result<Unpacked> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else { return Err(Error::NoParent) };
    let info = peek(path, format)?;
    if let Some(free) = free_space(dir) {
        if info.bytes.saturating_add(DISK_RESERVE) > free {
            return Err(Error::NoSpace { need: info.bytes, free });
        }
    }
    let stem = stem.to_string_lossy().into_owned();
    let part = Part { path: free_path(dir, &stem, "part"), armed: true };
    fs::create_dir(&part.path).map_err(|e| io_err(e, dir))?;
    p.start(Phase::Unpack, info.bytes);

    let zone = read_zone(path);
    let mut out = Unpacked { path: PathBuf::new(), files: 0, skipped: Vec::new() };
    let mut left = info.bytes;
    let root = part.path.clone();
    walk(path, format, p, &mut |e, r| {
        if e.link {
            out.skipped.push(e.name.to_string());
            return Ok(());
        }
        let Some(rel) = safe_relative(e.name) else {
            return if matches!(e.name, "." | "./") { Ok(()) } else { Err(Error::Unsafe) };
        };
        let to = root.join(rel);
        if e.dir {
            return fs::create_dir_all(&to).map_err(|e| io_err(e, dir));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| io_err(e, dir))?;
        }
        // "A.txt" và "a.txt" là một trên Windows: giữ cả hai, đừng đè.
        let to = if fs::symlink_metadata(&to).is_ok() { sibling(&to) } else { to };
        let mut f = File::create_new(&to).map_err(|e| io_err(e, dir))?;
        let n = copy(r, &mut f, e.size.min(left), p, dir)?;
        if n != e.size {
            return Err(Error::Broken);
        }
        left -= n;
        drop(f);
        if let Some(z) = &zone {
            write_zone(&to, z);
        }
        // Sau cùng, vì ghi thêm gì vào file cũng đổi ngày sửa.
        if let Some(t) = e.modified {
            let _ = File::options().write(true).open(&to).and_then(|f| f.set_modified(t));
        }
        out.files += 1;
        Ok(())
    })
    .map_err(|e| p.or_cancelled(e))?;
    p.check()?;

    let mut top: Vec<_> = fs::read_dir(&root).map_err(|e| io_err(e, dir))?.flatten().map(|e| e.path()).collect();
    if let (1, Some(only)) = (top.len(), top.pop()) {
        out.path = match only.is_dir() {
            true => free_path(dir, &only.file_name().unwrap_or_default().to_string_lossy(), ""),
            false => free_sibling_in(dir, &only),
        };
        rename(&only, &out.path)?;
        // Chỗ tạm giờ rỗng: để `part` tự dọn.
    } else {
        out.path = free_path(dir, &stem, "");
        rename(&part.path, &out.path)?;
        part.keep();
    }
    Ok(out)
}

fn free_sibling_in(dir: &Path, file: &Path) -> PathBuf {
    let s = |o: Option<&OsStr>| o.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    free_path(dir, &s(file.file_stem()), &s(file.extension()))
}

fn sibling(file: &Path) -> PathBuf {
    free_sibling_in(file.parent().unwrap_or(Path::new("")), file)
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && tries < RENAME_TRIES => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(io_err(e, to)),
        }
    }
}

// ─── Ngày giờ kiểu DOS của .zip (giờ địa phương, chẵn 2 giây) ────────────────

fn dos_time(t: SystemTime, offset_min: i32) -> Option<zip::DateTime> {
    let ms = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis() as i64 + offset_min as i64 * 60_000;
    let (y, m, d) = reminders::civil_from_days(ms.div_euclid(reminders::DAY_MS));
    let s = ms.rem_euclid(reminders::DAY_MS) / 1000;
    zip::DateTime::from_date_and_time(
        u16::try_from(y).ok()?,
        m as u8,
        d as u8,
        (s / 3600) as u8,
        (s / 60 % 60) as u8,
        (s % 60) as u8,
    )
    .ok()
}

fn from_dos_time(t: zip::DateTime, offset_min: i32) -> Option<SystemTime> {
    // File nén hỏng có thể ghi tháng 0, giờ 31: thà không có ngày còn hơn ngày sai.
    if !(1..=12).contains(&t.month()) || !(1..=31).contains(&t.day()) || t.hour() > 23 || t.minute() > 59 {
        return None;
    }
    let day = reminders::days_from_civil(t.year() as i64, t.month() as u32, t.day() as u32);
    let ms = reminders::local_ms(day, t.hour() as u32, t.minute() as u32, offset_min) + t.second() as i64 * 1000;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(u64::try_from(ms).ok()?))
}

// ─── Ổ đĩa, dấu "từ mạng" ────────────────────────────────────────────────────

#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: chuỗi kết thúc bằng 0; con trỏ trỏ tới biến cục bộ, hai con trỏ còn lại được phép null.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0;
    ok.then_some(free)
}

#[cfg(not(windows))]
fn free_space(_dir: &Path) -> Option<u64> {
    // Hết chỗ thì lần ghi tự báo lỗi (StorageFull).
    None
}

fn zone_path(file: &Path) -> PathBuf {
    let mut s: OsString = file.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    s.into()
}

/// Dấu "tải từ mạng" của Windows trên file nén, nếu có. Không chép nó sang file con thì file
/// chạy được trong file nén lách qua cảnh báo SmartScreen (CVE-2025-0411 của 7-Zip).
fn read_zone(archive: &Path) -> Option<Vec<u8>> {
    if !cfg!(windows) {
        return None;
    }
    let mut out = Vec::new();
    File::open(zone_path(archive)).ok()?.take(4096).read_to_end(&mut out).ok()?;
    (!out.is_empty()).then_some(out)
}

fn write_zone(file: &Path, zone: &[u8]) {
    // Ổ FAT32 / exFAT không giữ được dấu này: bỏ qua.
    let _ = fs::write(zone_path(file), zone);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    /// Thư mục riêng cho một test, tự xoá khi xong.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::SeqCst);
            let d = std::env::temp_dir().join(format!("dc-archive-{}-{n}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn put(&self, rel: &str, data: &[u8]) -> PathBuf {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, data).unwrap();
            p
        }
        /// Mọi thứ trong thư mục, đường dẫn tương đối ngăn bằng `/`, đã xếp thứ tự.
        fn list(&self) -> Vec<String> {
            fn go(root: &Path, d: &Path, out: &mut Vec<String>) {
                for e in fs::read_dir(d).unwrap().flatten() {
                    let rel = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    if e.path().is_dir() {
                        out.push(rel + "/");
                        go(root, &e.path(), out);
                    } else {
                        out.push(rel);
                    }
                }
            }
            let mut out = Vec::new();
            go(&self.0, &self.0, &mut out);
            out.sort();
            out
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn progress() -> Arc<Progress> {
        Arc::new(Progress::default())
    }

    fn pack_paths(paths: &[PathBuf], dir: &Path, format: Format) -> Result<Packed> {
        let p = progress();
        pack(scan(paths, &p)?, dir, &output_stem(paths), format, &p)
    }

    /// Dữ liệu nhìn như ngẫu nhiên nhưng lần nào cũng như nhau.
    fn noise(len: usize, mut seed: u64) -> Vec<u8> {
        (0..len)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 33) as u8
            })
            .collect()
    }

    fn zip_with(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn a_folder_comes_back_exactly_as_it_was() {
        for format in [Format::SevenZ, Format::Zip] {
            let d = Dir::new();
            let big = noise(1_000_000, 7);
            d.put("Dự án/báo cáo tháng 12.txt", "xin chào".as_bytes());
            d.put("Dự án/日本/資料.txt", &b"abc".repeat(5000));
            d.put("Dự án/ảnh.bin", &big);
            d.put("Dự án/rỗng.txt", b"");
            fs::create_dir_all(d.0.join("Dự án/thư mục rỗng")).unwrap();
            let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            File::options().write(true).open(d.0.join("Dự án/ảnh.bin")).unwrap().set_modified(old).unwrap();

            let made = pack_paths(&[d.0.join("Dự án")], &d.0, format).unwrap();
            assert_eq!(made.path, d.0.join(format!("Dự án.{}", format.ext())));
            assert_eq!(made.before, "xin chào".len() as u64 + 15_000 + 1_000_000);
            assert!(made.after < made.before);
            assert_eq!(peek(&made.path, format).unwrap(), Peek { files: 4, bytes: made.before });

            // Bên trong chỉ có một thư mục: đưa thẳng nó ra, tránh tên đang có.
            let out = unpack(&made.path, format, &progress()).unwrap();
            assert_eq!(out.path, d.0.join("Dự án (2)"), "{format:?}");
            assert_eq!((out.files, out.skipped.len()), (4, 0));
            assert_eq!(fs::read(out.path.join("ảnh.bin")).unwrap(), big);
            assert_eq!(fs::read(out.path.join("日本/資料.txt")).unwrap(), b"abc".repeat(5000));
            assert!(out.path.join("thư mục rỗng").is_dir(), "{format:?}: giữ thư mục rỗng");
            let back = fs::metadata(out.path.join("ảnh.bin")).unwrap().modified().unwrap();
            assert_eq!(back, old, "{format:?}: giữ ngày sửa");
            assert!(!d.list().iter().any(|n| n.contains(".part")), "{format:?}: không để lại chỗ tạm");
        }
    }

    #[test]
    fn several_things_land_in_one_new_folder_and_nothing_is_overwritten() {
        for format in [Format::SevenZ, Format::Zip] {
            let d = Dir::new();
            let files = [d.put("goc/a.txt", b"moi"), d.put("goc/b.txt", b"b")];
            let ext = format.ext();
            let first = pack_paths(&files, &d.0.join("goc"), format).unwrap();
            assert_eq!(first.path, d.0.join(format!("goc/goc.{ext}")), "lấy tên thư mục chứa");
            let second = pack_paths(&files, &d.0.join("goc"), format).unwrap();
            assert_eq!(second.path, d.0.join(format!("goc/goc (2).{ext}")), "không đè file nén cũ");

            fs::write(&files[0], b"da sua").unwrap();
            let out = unpack(&first.path, format, &progress()).unwrap();
            assert_eq!(out.path, d.0.join("goc/goc"));
            assert_eq!(fs::read(out.path.join("a.txt")).unwrap(), b"moi");
            assert_eq!(fs::read(&files[0]).unwrap(), b"da sua", "file gốc còn nguyên");
        }
    }

    #[test]
    fn a_single_file_goes_next_to_the_archive() {
        let d = Dir::new();
        let f = d.put("ghi chú.txt", b"cu");
        let made = pack_paths(&[f], &d.0, Format::Zip).unwrap();
        assert_eq!(made.path, d.0.join("ghi chú.zip"));
        let out = unpack(&made.path, Format::Zip, &progress()).unwrap();
        assert_eq!(out.path, d.0.join("ghi chú (2).txt"));
        assert_eq!(d.list(), ["ghi chú (2).txt", "ghi chú.txt", "ghi chú.zip"]);
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        for bad in ["../x", "a/../../x", "..\\x", "/etc/x", "\\x", "C:/x", "c:x", "a/..", "", ".", "a\0b"] {
            assert_eq!(safe_relative(bad), None, "{bad:?}");
        }
        assert_eq!(safe_relative("a//./b\\c.txt"), Some(["a", "b", "c.txt"].iter().collect()));
        // Dấu hai chấm mở luồng phụ của NTFS; CON, NUL là thiết bị; dấu chấm cuối bị Windows cắt.
        for (name, want) in [
            ("x.txt:evil", "x.txt_evil"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("com10", "com10"),
            ("a.", "a_"),
            ("a ", "a_"),
            ("hỏi?.txt", "hỏi_.txt"),
            ("...", ".._"),
        ] {
            assert_eq!(safe_relative(name), Some(PathBuf::from(want)), "{name:?}");
        }
    }

    #[test]
    fn a_zip_that_writes_outside_is_rejected_as_a_whole() {
        let d = Dir::new();
        for (i, evil) in ["../thoat.txt", "a/../../thoat.txt", "/thoat.txt"].iter().enumerate() {
            let p = d.0.join(format!("evil{i}.zip"));
            zip_with(&p, &[("ok.txt", b"ok"), (evil, b"xau")]);
            assert_eq!(peek(&p, Format::Zip), Err(Error::Unsafe), "{evil}");
            assert_eq!(unpack(&p, Format::Zip, &progress()).unwrap_err(), Error::Unsafe, "{evil}");
        }
        assert_eq!(d.list(), ["evil0.zip", "evil1.zip", "evil2.zip"], "không ghi ra thứ gì");
    }

    #[test]
    fn links_inside_an_archive_are_skipped_and_reported() {
        let d = Dir::new();
        let p = d.0.join("link.zip");
        let mut w = zip::ZipWriter::new(File::create(&p).unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        w.add_symlink("ra-ngoai", "..", opt).unwrap();
        w.start_file("a.txt", opt).unwrap();
        w.write_all(b"a").unwrap();
        w.start_file("b.txt", opt).unwrap();
        w.finish().unwrap();
        let out = unpack(&p, Format::Zip, &progress()).unwrap();
        assert_eq!((out.files, out.skipped), (2, vec!["ra-ngoai".to_string()]));
        assert_eq!(d.list(), ["link.zip", "link/", "link/a.txt", "link/b.txt"]);
        assert!(is_link_attr(0o120777 << 16) && is_link_attr(0x400) && !is_link_attr(0o100644 << 16 | 0x20));
    }

    #[test]
    fn names_differing_only_by_case_are_both_kept() {
        let d = Dir::new();
        let p = d.0.join("hoa.zip");
        zip_with(&p, &[("A.txt", b"1"), ("a.txt", b"22")]);
        let out = unpack(&p, Format::Zip, &progress()).unwrap();
        let mut sizes: Vec<u64> = fs::read_dir(&out.path).unwrap().flatten().map(|e| e.metadata().unwrap().len()).collect();
        sizes.sort();
        assert_eq!(sizes, [1, 2]);
    }

    #[test]
    fn passwords_damage_and_wrong_types_get_their_own_error() {
        let d = Dir::new();
        let p = d.0.join("mk.zip");
        zip_with(&p, &[("a.txt", b"noi dung")]);
        // Bật cờ "có mật khẩu" ở cả hai chỗ ghi thông tin file.
        let mut raw = fs::read(&p).unwrap();
        for (sig, at) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
            let i = raw.windows(4).position(|w| w == sig).unwrap();
            raw[i + at] |= 1;
        }
        fs::write(&p, raw).unwrap();
        assert_eq!(peek(&p, Format::Zip), Err(Error::Password));

        for (format, name) in [(Format::Zip, "x.zip"), (Format::SevenZ, "x.7z")] {
            let p = d.put(name, b"day khong phai file nen");
            assert_eq!(peek(&p, format), Err(Error::Broken), "{name}");
            let p = d.put(&format!("rong-{name}"), b"");
            assert_eq!(peek(&p, format), Err(Error::Broken), "{name} rỗng");
        }
    }

    #[test]
    fn damaged_data_is_noticed_and_leaves_nothing_behind() {
        for format in [Format::SevenZ, Format::Zip] {
            let d = Dir::new();
            let f = d.put("a.bin", &noise(200_000, 3));
            let made = pack_paths(&[f.clone()], &d.0, format).unwrap();
            fs::remove_file(&f).unwrap();
            let mut raw = fs::read(&made.path).unwrap();
            let mid = raw.len() / 2;
            raw[mid] ^= 0x55;
            fs::write(&made.path, &raw).unwrap();
            assert_eq!(verify(&made.path, format, &progress()), Err(Error::Broken), "{format:?}");
            assert_eq!(unpack(&made.path, format, &progress()).unwrap_err(), Error::Broken, "{format:?}");
            assert_eq!(d.list(), [format!("a.{}", format.ext())], "{format:?}: dọn sạch chỗ tạm");
        }
    }

    #[test]
    fn a_file_that_grows_past_its_declared_size_is_stopped() {
        let d = Dir::new();
        let p = d.0.join("bom.zip");
        let mut w = zip::ZipWriter::new(File::create(&p).unwrap());
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("bom.bin", opt).unwrap();
        w.write_all(&vec![0u8; 5_000_000]).unwrap();
        w.finish().unwrap();
        // Khai gian: chỉ 10 byte (cỡ sau khi bung nằm ở byte 24 của mục trong danh mục cuối file).
        let mut raw = fs::read(&p).unwrap();
        let i = raw.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        raw[i + 24..i + 28].copy_from_slice(&10u32.to_le_bytes());
        fs::write(&p, raw).unwrap();
        assert_eq!(peek(&p, Format::Zip).unwrap().bytes, 10);
        assert_eq!(unpack(&p, Format::Zip, &progress()).unwrap_err(), Error::Broken);
        assert_eq!(d.list(), ["bom.zip"]);
    }

    #[test]
    fn cancelling_stops_and_cleans_up() {
        for format in [Format::SevenZ, Format::Zip] {
            let d = Dir::new();
            let f = d.put("to.bin", &noise(9_000_000, 9));
            let p = progress();
            let s = scan(&[f.clone()], &p).unwrap();
            let (p2, dir) = (p.clone(), d.0.clone());
            let t = std::thread::spawn(move || pack(s, &dir, "to", format, &p2));
            while p.now() == (Phase::Look, None) || p.now() == (Phase::Pack, Some(0)) {
                std::thread::sleep(Duration::from_millis(1));
            }
            p.cancel();
            assert_eq!(t.join().unwrap().unwrap_err(), Error::Cancelled, "{format:?}");
            assert_eq!(d.list(), ["to.bin"], "{format:?}");
        }
        let p = progress();
        p.cancel();
        assert_eq!(scan(&[std::env::temp_dir()], &p).err(), Some(Error::Cancelled));
    }

    #[test]
    fn what_cannot_be_packed_is_said_so() {
        let d = Dir::new();
        fs::create_dir_all(d.0.join("rong/con")).unwrap();
        assert_eq!(scan(&[d.0.join("rong")], &progress()).err(), Some(Error::Nothing));
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert_eq!(scan(&[root.into()], &progress()).err(), Some(Error::NoParent), "cả ổ đĩa");
        // Có file thật nên vẫn nén, còn thứ không có thì được nêu tên.
        let s = scan(&[d.put("a.txt", b"a"), d.0.join("khong-co.txt")], &progress()).unwrap();
        assert_eq!((s.files, s.skipped), (1, vec!["khong-co.txt".to_string()]));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_locked_by_another_app_is_skipped_by_name() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = Dir::new();
        d.put("t/doc.txt", b"doc");
        let locked = d.put("t/khoa.txt", b"khoa");
        let _hold = File::options().read(true).write(true).share_mode(0).open(&locked).unwrap();
        let s = scan(&[d.0.join("t")], &progress()).unwrap();
        assert_eq!((s.files, s.skipped), (1, vec!["t/khoa.txt".to_string()]));
    }

    #[cfg(windows)]
    #[test]
    fn files_from_a_downloaded_archive_keep_the_warning_mark() {
        let d = Dir::new();
        let f = d.put("setup.exe", b"MZ");
        for format in [Format::SevenZ, Format::Zip] {
            let made = pack_paths(&[f.clone()], &d.0, format).unwrap();
            let out = unpack(&made.path, format, &progress()).unwrap();
            assert_eq!(read_zone(&out.path), None, "file nén tự làm thì không có dấu");
            let mark = b"[ZoneTransfer]\r\nZoneId=3\r\n";
            fs::write(zone_path(&made.path), mark).unwrap();
            let out = unpack(&made.path, format, &progress()).unwrap();
            assert_eq!(read_zone(&out.path).as_deref(), Some(&mark[..]), "{format:?}");
            assert_eq!(fs::read(&out.path).unwrap(), b"MZ");
        }
    }

    #[test]
    fn output_names_follow_what_was_dropped() {
        let d = Dir::new();
        let (a, b) = (d.put("Tài liệu/a.b.txt", b"a"), d.put("Tài liệu/c.txt", b"c"));
        assert_eq!(output_stem(&[a.clone()]), "a.b");
        assert_eq!(output_stem(&[d.0.join("Tài liệu")]), "Tài liệu");
        assert_eq!(output_stem(&[a, b]), "Tài liệu");
        fs::create_dir_all(d.0.join("v1.2")).unwrap();
        assert_eq!(output_stem(&[d.0.join("v1.2")]), "v1.2", "thư mục thì giữ nguyên cả dấu chấm");
        assert_eq!(output_stem(&[]), "files");
        // Hai file trùng tên từ hai thư mục: cả hai đều vào.
        let same = [d.put("x/ten.txt", b"1"), d.put("y/ten.txt", b"2")];
        let names: Vec<_> = scan(&same, &progress()).unwrap().items.into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["ten.txt", "(2) ten.txt"]);
    }

    #[test]
    fn kinds_come_from_the_extension() {
        for (name, want) in [
            ("a.ZIP", Kind::Archive(Format::Zip)),
            ("a.7z", Kind::Archive(Format::SevenZ)),
            ("a.rar", Kind::Foreign),
            ("a.tar.gz", Kind::Foreign),
            ("a.docx", Kind::Plain),
            ("zip", Kind::Plain),
        ] {
            assert_eq!(kind_of(Path::new(name)), want, "{name}");
        }
    }

    #[test]
    fn dos_dates_round_trip_and_reject_nonsense() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_766_998_800);
        for offset in [0, 420, 540, -330] {
            assert_eq!(from_dos_time(dos_time(t, offset).unwrap(), offset), Some(t), "{offset}");
        }
        assert!(dos_time(SystemTime::UNIX_EPOCH, 0).is_none(), "trước 1980 thì không ghi ngày");
    }

    /// File nén là dữ liệu lạ: hỏng kiểu gì cũng chỉ được trả lỗi, không được làm sập app (bản
    /// phát hành dùng panic = "abort") hay ghi ra ngoài thư mục của test.
    #[test]
    fn random_damage_never_panics() {
        for format in [Format::SevenZ, Format::Zip] {
            let d = Dir::new();
            let files = [d.put("s/a.txt", &b"hello ".repeat(300)), d.put("s/b.bin", &noise(3000, 5)), d.put("s/c.txt", b"")];
            let made = pack_paths(&files, &d.0, format).unwrap();
            let good = fs::read(&made.path).unwrap();
            let bad = d.0.join("bad");
            let rnd = noise(120 * 8, 42);
            let mut refused = 0;
            for r in rnd.chunks(8) {
                let mut raw = good.clone();
                let at = u32::from_le_bytes([r[0], r[1], r[2], r[3]]) as usize;
                // Nửa số lần đánh vào phần mục lục ở cuối file, nơi có nhiều con số để hỏng nhất.
                let at = if r[4] & 1 == 0 { at % raw.len() } else { raw.len() - 1 - at % 200.min(raw.len()) };
                match r[5] % 3 {
                    0 => raw[at] = r[6],
                    1 => raw[at] ^= 1 << (r[6] % 8),
                    _ => raw.truncate(at),
                }
                fs::write(&bad, &raw).unwrap();
                let _ = peek(&bad, format);
                refused += verify(&bad, format, &progress()).is_err() as u32;
            }
            assert!(refused > 30, "{format:?}: chỉ {refused} lần bị phát hiện");
        }
    }

    /// Thử chéo với công cụ khác: DC_ARC_DIR là thư mục chứa .7z / .zip cần mở; nếu có thư mục
    /// con `in` thì nén nó vào `ours` để công cụ kia kiểm lại.
    #[test]
    #[ignore]
    fn live_other_tools() {
        let dir = PathBuf::from(std::env::var("DC_ARC_DIR").expect("đặt DC_ARC_DIR"));
        for e in fs::read_dir(&dir).unwrap().flatten() {
            let Kind::Archive(format) = kind_of(&e.path()) else { continue };
            let name = e.file_name();
            println!("{name:?}: {:?}", peek(&e.path(), format));
            println!("    -> {:?}", unpack(&e.path(), format, &progress()));
        }
        if let Ok(list) = fs::read_dir(dir.join("in")) {
            let paths: Vec<_> = list.flatten().map(|e| e.path()).collect();
            for format in [Format::SevenZ, Format::Zip] {
                println!("{:?}", pack_paths(&paths, &dir.join("ours"), format));
            }
        }
    }
}
