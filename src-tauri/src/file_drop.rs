// 📦 Thả file vào pet (PLAN.md 23): file thường thì hỏi rồi nén thành .7z / .zip, file .zip / .7z
// thì hỏi rồi giải nén ra cạnh nó. Phần nén ở archive.rs; ở đây là sự kiện kéo thả của cửa sổ
// pet, thẻ hỏi / tiến độ / kết quả (app/media/webview/file-drop.js) và câu nói.
//
// Trang pet chỉ gửi về mã của lần thả và nút đã bấm. Đường dẫn file luôn nằm ở phía Rust và chỉ
// đến từ chính cú thả của người dùng: trang không thể bảo app nén hay mở một đường dẫn tự đặt.
//
// Tên file chỉ hiện trên thẻ, không đưa vào câu pet nói: câu nói có thể đi qua giọng đọc trên mạng.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, DragDropEvent, Emitter};

use crate::archive::{self, Error, Format, Kind, Phase, Progress};
use crate::lines::{self, Key};
use crate::persona::{self, Address, Lang};
use crate::{click_through, store};

const TICK: Duration = Duration::from_millis(200);
/// Tên dài hơn thì cắt giữa cho vừa thẻ, giữ phần cuối vì đuôi file nằm ở đó.
const NAME_CHARS: usize = 34;
/// Nêu tối đa bấy nhiêu tên file bị bỏ qua.
const SKIPPED_SHOWN: usize = 3;

/// Việc đang chờ người dùng bấm nút trên thẻ.
enum Pending {
    Pack { scan: archive::Scan, dir: PathBuf, stem: String },
    Unpack(Vec<(PathBuf, Format)>),
    Foreign(PathBuf),
}

struct State {
    /// Tăng mỗi lần thả: nút của thẻ cũ không điều khiển được lần mới.
    id: u64,
    job: Option<Arc<Progress>>,
    pending: Option<Pending>,
    result: Option<PathBuf>,
    /// Thẻ đang hiện, để vẽ lại khi trang pet nạp lại (đổi model).
    card: Value,
}

static STATE: Mutex<State> = Mutex::new(State { id: 0, job: None, pending: None, result: None, card: Value::Null });
/// Đang có file lơ lửng trên pet: hook chuột đừng coi cú kéo này là bôi đen chữ.
static HOVER: AtomicBool = AtomicBool::new(false);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn hovering() -> bool {
    HOVER.load(Ordering::Relaxed)
}

fn pet(app: &AppHandle, payload: Value) {
    let _ = app.emit_to("main", "pet-message", payload);
}

fn face(app: &AppHandle, expression: &str) {
    pet(app, json!({ "command": "setExpression", "expression": expression, "duration": 6000 }));
}

fn address(app: &AppHandle) -> Address {
    persona::address(&store::load_settings(app))
}

/// Nói thành tiếng + bong bóng. Không bao giờ đưa tên file vào đây (xem đầu file).
fn say(app: &AppHandle, text: &str) {
    pet(app, json!({ "command": "showMessage", "text": text }));
    crate::tts::say(app, text);
}

/// Đặt thẻ của lần thả `id`. Lần khác đã bắt đầu thì thôi.
fn show(app: &AppHandle, id: u64, card: Value) {
    let mut st = state();
    if st.id != id {
        return;
    }
    let mut card = card;
    card["command"] = json!("filedrop:card");
    card["id"] = json!(id);
    card["lang"] = json!(address(app).lang.code());
    st.card = card.clone();
    drop(st);
    pet(app, card);
}

// ─── Chữ (thuần) ─────────────────────────────────────────────────────────────

/// "850 KB", "12,4 MB", "3,2 GB": đơn vị 1024 như Explorer, dấu thập phân theo ngôn ngữ.
pub fn fmt_size(bytes: u64, lang: Lang) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    let (n, unit) = match b {
        b if b < K => return format!("{bytes} B"),
        b if b < K * K => (b / K, "KB"),
        b if b < K * K * K => (b / K / K, "MB"),
        b => (b / K / K / K, "GB"),
    };
    let s = if n >= 100.0 { format!("{n:.0}") } else { format!("{n:.1}") };
    let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
    format!("{} {unit}", if lang == Lang::Vi { s.replace('.', ",") } else { s })
}

fn short_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= NAME_CHARS {
        return name.to_string();
    }
    let tail = NAME_CHARS / 3;
    let head = NAME_CHARS - tail - 1;
    chars[..head].iter().chain(&['…']).chain(&chars[chars.len() - tail..]).collect()
}

fn file_name(path: &Path) -> String {
    short_name(&path.file_name().map(|n| n.to_string_lossy()).unwrap_or_else(|| path.to_string_lossy()))
}

/// Tên cho thẻ hỏi: một thứ thì nêu tên, nhiều thứ thì nêu số lượng.
fn title(paths: &[PathBuf], lang: Lang) -> String {
    match (paths, lang) {
        ([one], _) => file_name(one),
        (_, Lang::Vi) => format!("{} mục", paths.len()),
        (_, Lang::Ja) => format!("{} 個の項目", paths.len()),
        (_, Lang::En) => format!("{} items", paths.len()),
    }
}

/// Câu báo lỗi trên thẻ. `name` = file đang làm.
fn error_text(e: &Error, name: &str, a: &Address) -> String {
    let size = |n: u64| fmt_size(n, a.lang);
    match e {
        Error::Cancelled => lines::line(Key::FileCancelled, a, &[]),
        Error::Password => lines::line(Key::FilePassword, a, &[]),
        Error::Unsupported => lines::line(Key::FileUnsupported, a, &[]),
        Error::Broken => lines::line(Key::FileBroken, a, &[("what", name)]),
        Error::Unsafe => lines::line(Key::FileUnsafe, a, &[]),
        Error::NoSpace { need: 0, .. } => lines::line(Key::FileDiskFull, a, &[]),
        Error::NoSpace { need, free } => lines::line(Key::FileNoSpace, a, &[("need", &size(*need)), ("free", &size(*free))]),
        Error::TooMany => lines::line(Key::FileTooMany, a, &[("n", &archive::MAX_ITEMS.to_string())]),
        Error::NoParent => lines::line(Key::FileWholeDrive, a, &[]),
        Error::Nothing => lines::line(Key::FileNothing, a, &[]),
        Error::Denied(p) => lines::line(Key::FileDenied, a, &[("what", &file_name(p))]),
        Error::Other(why) => lines::line(Key::FileFailed, a, &[("err", why)]),
    }
}

/// "⚠️ 5 mục không đọc được nên em bỏ qua: a, b, c…" — phải nói ra, vì người dùng có thể xoá
/// bản gốc sau khi nén. None = không bỏ gì.
fn skipped_text(skipped: &[String], a: &Address) -> Option<String> {
    if skipped.is_empty() {
        return None;
    }
    let mut what: Vec<String> = skipped.iter().take(SKIPPED_SHOWN).map(|s| short_name(s)).collect();
    if skipped.len() > SKIPPED_SHOWN {
        what.push("…".into());
    }
    Some(lines::line(Key::FileSkipped, a, &[("n", &skipped.len().to_string()), ("what", &what.join(", "))]))
}

/// Thứ vừa thả vào là để giải nén, để nén, hay phải nhờ app khác.
#[derive(Debug, PartialEq, Eq)]
enum Want {
    Pack,
    Unpack(Vec<(PathBuf, Format)>),
    Foreign,
}

/// Toàn .zip / .7z thì giải nén; một file .rar… thì nhờ app khác; còn lại (kể cả lẫn lộn) thì nén.
/// `is_file` tách ra để test: thư mục đặt tên "anh.zip" vẫn là thư mục.
fn wanted(paths: &[PathBuf], is_file: impl Fn(&Path) -> bool) -> Want {
    let all: Option<Vec<_>> = paths
        .iter()
        .map(|p| match archive::kind_of(p) {
            Kind::Archive(f) if is_file(p) => Some((p.clone(), f)),
            _ => None,
        })
        .collect();
    match (all, paths) {
        (Some(list), _) if !list.is_empty() => Want::Unpack(list),
        (_, [one]) if archive::kind_of(one) == Kind::Foreign && is_file(one) => Want::Foreign,
        _ => Want::Pack,
    }
}

// ─── Kéo, thả ────────────────────────────────────────────────────────────────

/// Sự kiện kéo thả của cửa sổ pet (main.rs, luồng chính): trả về ngay.
pub fn on_event(app: &AppHandle, event: &DragDropEvent) {
    match event {
        DragDropEvent::Enter { .. } => {
            HOVER.store(true, Ordering::Relaxed);
            click_through::file_entered();
            let text = lines::line(Key::FileHover, &address(app), &[]);
            pet(app, json!({ "command": "filedrop:hover", "on": true, "text": text }));
            face(app, "surprised");
        }
        DragDropEvent::Leave => leave(app),
        DragDropEvent::Drop { paths, .. } => {
            leave(app);
            dropped(app, paths.clone());
        }
        _ => {}
    }
}

fn leave(app: &AppHandle) {
    HOVER.store(false, Ordering::Relaxed);
    pet(app, json!({ "command": "filedrop:hover", "on": false }));
    click_through::file_left(app);
}

fn dropped(app: &AppHandle, paths: Vec<PathBuf>) {
    let p = Arc::new(Progress::default());
    let id = {
        let mut st = state();
        if st.job.is_some() {
            None
        } else {
            st.id += 1;
            st.pending = None;
            st.result = None;
            st.job = Some(p.clone());
            Some(st.id)
        }
    };
    let Some(id) = id else {
        say(app, &lines::line(Key::FileBusy, &address(app), &[]));
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let a = address(&app);
        let name = title(&paths, a.lang);
        // Thư mục lớn đếm mất vài giây: cho thấy là pet đã nhận, và huỷ được.
        show(&app, id, json!({ "state": "run", "title": name, "text": lines::line(Key::FileLooking, &a, &[]) }));
        match look(&paths, &p, &a) {
            Ok((pending, mut card)) => {
                card["state"] = json!("ask");
                card["title"] = json!(name);
                // Cùng một lần khoá: lần thả khác chen vào giữa thì không nhận nhầm việc này.
                let mut st = state();
                st.job = None;
                st.pending = Some(pending);
                drop(st);
                show(&app, id, card);
            }
            Err(e) => {
                state().job = None;
                fail(&app, id, &e, &name, &a);
            }
        }
    });
}

/// Lỗi kèm file gây ra nó: thả ba file nén một lúc thì thẻ phải nói file nào hỏng.
struct Failure {
    error: Error,
    path: Option<PathBuf>,
}

impl Failure {
    fn at(error: Error, path: &Path) -> Self {
        Failure { error, path: Some(path.to_path_buf()) }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Failure { error, path: None }
    }
}

type Tried<T> = Result<T, Failure>;

/// Xem thứ vừa thả là gì, trả việc chờ và nội dung thẻ hỏi. Chưa ghi gì ra đĩa.
fn look(paths: &[PathBuf], p: &Progress, a: &Address) -> Tried<(Pending, Value)> {
    if paths.is_empty() {
        return Err(Error::Nothing.into());
    }
    match wanted(paths, |p| p.is_file()) {
        Want::Foreign => {
            let text = lines::line(Key::FileForeign, a, &[]);
            Ok((Pending::Foreign(paths[0].clone()), json!({ "kind": "foreign", "text": text })))
        }
        Want::Unpack(list) => {
            let (mut files, mut bytes) = (0u64, 0u64);
            for (path, format) in &list {
                let info = archive::peek(path, *format).map_err(|e| Failure::at(e, path))?;
                files += info.files;
                bytes = bytes.saturating_add(info.bytes);
            }
            let vars = [("n", &*files.to_string()), ("size", &*fmt_size(bytes, a.lang))];
            let card = json!({
                "kind": "unpack",
                "text": lines::line(Key::FileAskUnpack, a, &[]),
                "detail": lines::line(Key::FileInside, a, &vars),
            });
            Ok((Pending::Unpack(list), card))
        }
        Want::Pack => {
            let scan = archive::scan(paths, p)?;
            let dir = paths[0].parent().ok_or(Error::NoParent)?.to_path_buf();
            let vars = [("n", &*scan.files.to_string()), ("size", &*fmt_size(scan.bytes, a.lang))];
            let card = json!({
                "kind": "pack",
                "text": lines::line(Key::FileAskPack, a, &[]),
                "detail": lines::line(Key::FileCount, a, &vars),
                "warn": skipped_text(&scan.skipped, a),
            });
            Ok((Pending::Pack { scan, dir, stem: archive::output_stem(paths) }, card))
        }
    }
}

fn fail(app: &AppHandle, id: u64, f: &Failure, title: &str, a: &Address) {
    let name = f.path.as_deref().map_or_else(|| title.to_string(), file_name);
    let cancelled = f.error == Error::Cancelled;
    if !cancelled {
        face(app, "shy");
    }
    // Người dùng tự bấm Dừng thì không phải lỗi: thẻ tự đóng sớm.
    let state = if cancelled { "stopped" } else { "error" };
    show(app, id, json!({ "state": state, "title": name, "text": error_text(&f.error, &name, a) }));
}

// ─── Nút trên thẻ ────────────────────────────────────────────────────────────

/// Lệnh từ trang pet (main.rs pet_command).
pub fn handle(app: &AppHandle, cmd: &str, payload: &Value) {
    // Trang pet vừa nạp lại: vẽ lại thẻ đang có.
    if cmd == "filedrop:sync" {
        let card = state().card.clone();
        if !card.is_null() {
            pet(app, card);
        }
        return;
    }
    if cmd == "filedrop:rect" {
        let rect = payload.get("rect").and_then(click_through::Rect::from_json);
        click_through::set_island(app, "filedrop", rect);
        return;
    }
    let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
    let mut st = state();
    if st.id != id {
        return;
    }
    match cmd {
        "filedrop:cancel" => {
            if let Some(p) = &st.job {
                p.cancel();
            }
        }
        "filedrop:close" => {
            if st.job.is_none() {
                st.pending = None;
                st.card = Value::Null;
            }
        }
        "filedrop:show" => {
            if let Some(path) = st.result.clone() {
                st.card = Value::Null;
                drop(st);
                reveal(path);
            }
        }
        "filedrop:go" => {
            if st.job.is_some() {
                return;
            }
            let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
            match (st.pending.take(), action) {
                (Some(Pending::Pack { scan, dir, stem }), "7z" | "zip") => {
                    let format = if action == "7z" { Format::SevenZ } else { Format::Zip };
                    run(app, st, move |p| Ok(Outcome::Packed(archive::pack(scan, &dir, &stem, format, p)?)));
                }
                (Some(Pending::Unpack(list)), "unpack") => run(app, st, move |p| unpack_all(&list, p)),
                (Some(Pending::Foreign(path)), "open") => {
                    st.card = Value::Null;
                    drop(st);
                    open_with_system(app, path);
                }
                // Nút không khớp với thẻ: giữ nguyên việc đang chờ.
                (pending, _) => st.pending = pending,
            }
        }
        _ => {}
    }
}

enum Outcome {
    Packed(archive::Packed),
    Unpacked { path: PathBuf, files: u64, skipped: Vec<String> },
}

fn unpack_all(list: &[(PathBuf, Format)], p: &Progress) -> Tried<Outcome> {
    let (mut files, mut skipped, mut last) = (0, Vec::new(), PathBuf::new());
    for (path, format) in list {
        let out = archive::unpack(path, *format, p).map_err(|e| Failure::at(e, path))?;
        files += out.files;
        skipped.extend(out.skipped);
        last = out.path;
    }
    Ok(Outcome::Unpacked { path: last, files, skipped })
}

/// Chạy `work` ở luồng riêng, báo tiến độ lên thẻ, rồi báo kết quả.
fn run(
    app: &AppHandle,
    mut st: MutexGuard<'_, State>,
    work: impl FnOnce(&Arc<Progress>) -> Tried<Outcome> + Send + 'static,
) {
    let p = Arc::new(Progress::default());
    st.job = Some(p.clone());
    let id = st.id;
    let name = st.card["title"].as_str().unwrap_or("").to_string();
    drop(st);
    pet(app, json!({ "command": "filedrop:eat" }));
    face(app, "happy");

    let ticking = Arc::new(AtomicBool::new(true));
    let (app2, p2, on, name2) = (app.clone(), p.clone(), ticking.clone(), name.clone());
    let ticker = std::thread::spawn(move || {
        let a = address(&app2);
        let mut last = None;
        let mut text = (None, String::new());
        while on.load(Ordering::SeqCst) {
            let now = p2.now();
            if last != Some(now) {
                last = Some(now);
                // Mỗi giai đoạn một câu; câu có nhiều cách nói nên chỉ bốc một lần.
                if text.0 != Some(now.0) {
                    let key = match now.0 {
                        Phase::Look => Key::FileLooking,
                        Phase::Pack => Key::FilePacking,
                        Phase::Check => Key::FileChecking,
                        Phase::Unpack => Key::FileUnpacking,
                    };
                    text = (Some(now.0), lines::line(key, &a, &[]));
                }
                show(&app2, id, json!({ "state": "run", "title": name2, "text": text.1, "pct": now.1 }));
            }
            std::thread::sleep(TICK);
        }
    });

    let app = app.clone();
    std::thread::spawn(move || {
        let out = work(&p);
        // Dừng luồng tiến độ trước, để thẻ kết quả không bị thẻ tiến độ vẽ đè.
        ticking.store(false, Ordering::SeqCst);
        let _ = ticker.join();
        state().job = None;
        let a = address(&app);
        match out {
            Ok(out) => done(&app, id, out, &a),
            Err(e) => fail(&app, id, &e, &name, &a),
        }
    });
}

fn done(app: &AppHandle, id: u64, out: Outcome, a: &Address) {
    let size = |n: u64| fmt_size(n, a.lang);
    let (path, card, line) = match out {
        Outcome::Packed(o) => {
            // Ảnh, video, file đã nén: nói thật là không nhỏ đi được bao nhiêu.
            let same = o.after.saturating_mul(100) > o.before.saturating_mul(95);
            let (from, to) = (size(o.before), size(o.after));
            let key = if same { Key::FilePackedSame } else { Key::FilePacked };
            let card = json!({
                "detail": format!("{from} → {to}"),
                "note": lines::line(Key::FileKept, a, &[]),
            });
            (o.path, card, lines::line(key, a, &[("from", &from), ("to", &to)]))
        }
        Outcome::Unpacked { path, files, skipped } => {
            let n = files.to_string();
            let card = json!({
                "detail": lines::line(Key::FileOut, a, &[("n", &n)]),
                "warn": skipped_text(&skipped, a),
            });
            (path, card, lines::line(Key::FileUnpacked, a, &[("n", &n)]))
        }
    };
    let mut card = card;
    card["state"] = json!("done");
    card["title"] = json!(file_name(&path));
    let mut st = state();
    if st.id == id {
        st.result = Some(path);
    }
    drop(st);
    show(app, id, card);
    face(app, "happy");
    say(app, &line);
}

/// Mở Explorer / Finder và chọn sẵn file vừa tạo.
fn reveal(path: PathBuf) {
    std::thread::spawn(move || {
        if let Err(e) = tauri_plugin_opener::reveal_item_in_dir(&path) {
            eprintln!("[file-drop] không mở được thư mục: {e}");
        }
    });
}

fn open_with_system(app: &AppHandle, path: PathBuf) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = tauri_plugin_opener::open_path(&path, None::<&str>) {
            let a = address(&app);
            let id = state().id;
            fail(&app, id, &Failure::at(Error::Other(e.to_string()), &path), "", &a);
        }
    });
}

/// Trước khi thoát app: dừng việc đang chạy và chờ nó dọn chỗ tạm (tối đa vài giây).
pub fn on_quit() {
    let Some(p) = state().job.clone() else { return };
    p.cancel();
    let start = Instant::now();
    while state().job.is_some() && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_explorer_in_each_language() {
        for (n, vi, en) in [
            (0, "0 B", "0 B"),
            (1023, "1023 B", "1023 B"),
            (1024, "1 KB", "1 KB"),
            (850 * 1024, "850 KB", "850 KB"),
            (13_002_342, "12,4 MB", "12.4 MB"),
            (3_435_973_837, "3,2 GB", "3.2 GB"),
            (250 << 30, "250 GB", "250 GB"),
        ] {
            assert_eq!(fmt_size(n, Lang::Vi), vi);
            assert_eq!(fmt_size(n, Lang::En), en);
        }
    }

    #[test]
    fn long_names_keep_their_ending() {
        assert_eq!(short_name("ngắn.txt"), "ngắn.txt");
        let s = short_name("Biên bản nghiệm thu dự án giai đoạn hai bản cuối cùng thật.docx");
        assert_eq!(s.chars().count(), NAME_CHARS);
        assert!(s.starts_with("Biên bản nghiệm") && s.ends_with("ật.docx"), "{s}");
    }

    #[test]
    fn only_archives_are_unpacked_everything_else_is_packed() {
        let p = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let file = |_: &Path| true;
        assert_eq!(wanted(&p(&["a.zip"]), file), Want::Unpack(vec![("a.zip".into(), Format::Zip)]));
        assert_eq!(
            wanted(&p(&["a.zip", "b.7z"]), file),
            Want::Unpack(vec![("a.zip".into(), Format::Zip), ("b.7z".into(), Format::SevenZ)])
        );
        assert_eq!(wanted(&p(&["a.zip", "b.txt"]), file), Want::Pack);
        assert_eq!(wanted(&p(&["a.rar"]), file), Want::Foreign);
        assert_eq!(wanted(&p(&["a.rar", "b.rar"]), file), Want::Pack);
        assert_eq!(wanted(&p(&["a.docx"]), file), Want::Pack);
        assert_eq!(wanted(&p(&["a.zip"]), |_| false), Want::Pack, "thư mục tên a.zip");
        assert_eq!(wanted(&[], file), Want::Pack);
    }

    /// Trọn vòng trên file thật: thả thư mục → nén, thả file nén → bung ra, rồi một file nén
    /// hỏng nằm giữa hai file lành thì lỗi phải chỉ đúng nó.
    #[test]
    fn a_folder_goes_in_and_comes_back_the_same() {
        let a = persona::address(&store::Settings::default());
        let p = Arc::new(Progress::default());
        let root = std::env::temp_dir().join(format!("dc-filedrop-{}", std::process::id()));
        let src = root.join("Ảnh hè");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("một.txt"), "xin chào ".repeat(500)).unwrap();

        let Ok((Pending::Pack { scan, dir, stem }, card)) = look(&[src.clone()], &p, &a) else { panic!("phải hỏi nén") };
        assert_eq!((card["kind"].as_str(), stem.as_str()), (Some("pack"), "Ảnh hè"));
        assert_eq!(dir, root, "file nén nằm cạnh thư mục gốc");
        let made = archive::pack(scan, &dir, &stem, Format::SevenZ, &p).unwrap().path;
        assert!(src.join("một.txt").is_file(), "bản gốc còn nguyên");

        let Ok((Pending::Unpack(list), card)) = look(&[made.clone()], &p, &a) else { panic!("phải hỏi giải nén") };
        assert_eq!(card["kind"], "unpack");
        let Ok(Outcome::Unpacked { path, files, skipped }) = unpack_all(&list, &p) else { panic!("phải bung được") };
        assert_eq!((files, skipped.len()), (1, 0));
        assert_ne!(path, src, "không ghi đè thư mục đang có");
        assert_eq!(std::fs::read(path.join("một.txt")).unwrap(), std::fs::read(src.join("một.txt")).unwrap());

        let bad = root.join("hỏng.zip");
        std::fs::write(&bad, b"khong phai zip").unwrap();
        let Err(f) = look(&[made.clone(), bad.clone(), made], &p, &a) else { panic!("phải báo hỏng") };
        assert_eq!((f.error, f.path), (Error::Broken, Some(bad)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn skipped_files_are_named_but_not_all_of_them() {
        let a = persona::address(&store::Settings::default());
        assert_eq!(skipped_text(&[], &a), None);
        let many: Vec<String> = (1..=5).map(|i| format!("f{i}.txt")).collect();
        let s = skipped_text(&many, &a).unwrap();
        assert!(s.contains('5') && s.contains("f1.txt, f2.txt, f3.txt, …") && !s.contains("f4"), "{s}");
    }

    /// Mỗi lỗi có câu riêng, nêu đúng thứ người dùng cần biết.
    #[test]
    fn every_error_has_its_own_sentence() {
        let a = persona::address(&store::Settings::default());
        let all = [
            Error::Cancelled,
            Error::Password,
            Error::Unsupported,
            Error::Broken,
            Error::Unsafe,
            Error::NoSpace { need: 0, free: 0 },
            Error::NoSpace { need: 5 << 30, free: 1 << 30 },
            Error::TooMany,
            Error::NoParent,
            Error::Nothing,
            Error::Denied("C:/x/bí mật.txt".into()),
            Error::Other("mã 32".into()),
        ];
        let texts: Vec<String> = all.iter().map(|e| error_text(e, "a.zip", &a)).collect();
        let unique: std::collections::HashSet<_> = texts.iter().collect();
        assert_eq!(unique.len(), all.len(), "{texts:#?}");
        assert!(texts.iter().all(|t| !t.contains('{')), "{texts:#?}");
        assert!(texts[6].contains("5 GB") && texts[6].contains("1 GB"), "{}", texts[6]);
        assert!(texts[10].contains("bí mật.txt") && !texts[10].contains("C:/x"), "{}", texts[10]);
        assert!(texts[11].contains("mã 32"));
    }
}
