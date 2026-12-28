// 📋 Lịch sử clipboard (PLAN.md mục 21, chỉ Windows, mặc định tắt): nghe clipboard, giữ danh
// sách, lưu mã hoá trên đĩa, cửa sổ chọn và dán. Luật thêm / dọn / tìm: clip_history.rs;
// đọc clipboard, phân biệt lần chép tạm của app, DPAPI: clip_os.rs.
//
// KHÔNG ghi nội dung clipboard vào log. Trang chỉ nhận bản rút gọn từng mục (Row); toàn văn
// và ảnh gốc ở lại đây, lấy theo id.
//
// Đĩa (thư mục dữ liệu cục bộ của app, không roaming):
//   clips/index.bin   danh sách + chữ, JSON mã hoá bằng DPAPI
//   clips/<id>.png.bin, clips/<id>.thumb.bin   ảnh gốc và ảnh thu nhỏ, cũng mã hoá

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::clip_history::{self as hist, Clip, Kind, Limits, Row};
use crate::store::Settings;

pub const LABEL: &str = "clips";
const WIDTH: f64 = 480.0;
const HEIGHT: f64 = 560.0;
const PAUSE_MS: i64 = 15 * 60 * 1000;
/// Số dòng nhiều nhất gửi cho trang một lần.
const ROWS_MAX: usize = 200;

struct State {
    list: Vec<Clip>,
    loaded: bool,
    next_id: u64,
    /// Lỗi lưu đĩa gần nhất (mã "encrypt" | "write" | "reset"), rỗng = ổn.
    store_err: &'static str,
}

static STATE: Mutex<State> = Mutex::new(State { list: Vec::new(), loaded: false, next_id: 1, store_err: "" });
static PAUSED_UNTIL: AtomicI64 = AtomicI64::new(0);
/// Cửa sổ đang focus lúc mở danh sách (0 = không có): nơi sẽ dán vào.
static TARGET: AtomicIsize = AtomicIsize::new(0);
static SAVE_GEN: AtomicU64 = AtomicU64::new(0);
static BUILD: Mutex<()> = Mutex::new(());

fn now() -> i64 {
    crate::commands::now_millis() as i64
}

fn log(msg: &str) {
    eprintln!("[clips] {msg}");
}

fn limits(s: &Settings) -> Limits {
    Limits { items: hist::clean_items(s.clips_max) as usize, days: hist::clean_days(s.clips_days) }
}

fn on(s: &Settings) -> bool {
    cfg!(windows) && s.clips_enabled
}

// ─── Đĩa ─────────────────────────────────────────────────────────────────────

#[cfg(windows)]
use crate::clip_os::{protect, unprotect};
#[cfg(not(windows))]
fn protect(_: &[u8]) -> Option<Vec<u8>> {
    None
}
#[cfg(not(windows))]
fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
    None
}

fn dir(app: &AppHandle) -> Option<PathBuf> {
    let d = app.path().app_local_data_dir().ok()?.join("clips");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn blob(app: &AppHandle, id: u64, thumb: bool) -> Option<PathBuf> {
    Some(dir(app)?.join(format!("{id}.{}.bin", if thumb { "thumb" } else { "png" })))
}

fn remove_blobs(app: &AppHandle, ids: &[u64]) {
    for &id in ids {
        for thumb in [false, true] {
            if let Some(f) = blob(app, id, thumb) {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

/// Ảnh của mục `id` (PNG).
pub fn image(app: &AppHandle, id: u64, thumb: bool) -> Option<Vec<u8>> {
    unprotect(&std::fs::read(blob(app, id, thumb)?).ok()?)
}

/// Chạy `f` trên danh sách (đọc đĩa ở lần đầu).
fn with<R>(app: &AppHandle, f: impl FnOnce(&mut State) -> R) -> R {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !st.loaded {
        st.loaded = true;
        load(app, &mut st);
    }
    f(&mut st)
}

fn load(app: &AppHandle, st: &mut State) {
    let Some(dir) = dir(app) else { return };
    let file = dir.join("index.bin");
    match std::fs::read(&file) {
        Ok(raw) => match unprotect(&raw).and_then(|j| serde_json::from_slice::<Vec<Clip>>(&j).ok()) {
            Some(list) => st.list = list,
            None => {
                // File hỏng hoặc của tài khoản Windows khác: cất sang bên, bắt đầu lại.
                let _ = std::fs::rename(&file, dir.join("index.bad"));
                st.store_err = "reset";
                log("không đọc được danh sách đã lưu, bắt đầu danh sách mới");
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            st.store_err = "write";
            log(&format!("không đọc được danh sách: {}", e.kind()));
        }
    }
    st.next_id = st.list.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    // Mục ảnh mất file thì bỏ; file không thuộc mục nào thì xoá.
    st.list.retain(|c| c.kind == Kind::Text || dir.join(format!("{}.png.bin", c.id)).is_file());
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".bin").and_then(|n| n.split('.').next()).and_then(|n| n.parse::<u64>().ok()) else { continue };
        // Không dùng lại id của file mồ côi, phòng khi xoá không được.
        st.next_id = st.next_id.max(id + 1);
        if !st.list.iter().any(|c| c.id == id) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn write_index(app: &AppHandle) {
    with(app, |st| {
        let Some(dir) = dir(app) else {
            st.store_err = "write";
            return;
        };
        let json = serde_json::to_vec(&st.list).unwrap_or_default();
        // Không mã hoá được thì KHÔNG ghi chữ thường: chỉ còn trong RAM, Cài đặt báo.
        let Some(enc) = protect(&json) else {
            st.store_err = "encrypt";
            return;
        };
        let tmp = dir.join("index.tmp");
        let ok = std::fs::write(&tmp, enc).and_then(|()| std::fs::rename(&tmp, dir.join("index.bin")));
        if ok.is_err() {
            st.store_err = "write";
        } else if st.store_err != "reset" {
            st.store_err = "";
        }
    });
}

/// Ghi đĩa sau 2 giây yên, để chép liên tiếp chỉ ghi một lần.
fn save_soon(app: &AppHandle) {
    let gen = SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        if SAVE_GEN.load(Ordering::SeqCst) == gen {
            write_index(&app);
        }
    });
}

/// Ghi ngay phần đang chờ (xoá thì phải mất trên đĩa ngay, không đợi).
fn save_now(app: &AppHandle) {
    SAVE_GEN.fetch_add(1, Ordering::SeqCst);
    write_index(app);
}

fn changed(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "clips-changed", ());
}

// ─── Thêm, xoá ───────────────────────────────────────────────────────────────

fn prune(app: &AppHandle, st: &mut State, s: &Settings) -> bool {
    let gone = hist::prune(&mut st.list, limits(s), now());
    remove_blobs(app, &gone);
    !gone.is_empty()
}

fn add(app: &AppHandle, s: &Settings, mut clip: Clip, png: Option<(Vec<u8>, Vec<u8>)>) {
    let ok = with(app, |st| {
        if !hist::touch_same(&mut st.list, &clip) {
            clip.id = st.next_id;
            st.next_id += 1;
            if let Some((full, thumb)) = png {
                for (data, is_thumb) in [(&full, false), (&thumb, true)] {
                    let done = protect(data).zip(blob(app, clip.id, is_thumb)).is_some_and(|(enc, f)| std::fs::write(f, enc).is_ok());
                    if !done {
                        remove_blobs(app, &[clip.id]);
                        st.store_err = "write";
                        return false;
                    }
                }
            }
            st.list.insert(0, clip);
        }
        prune(app, st, s);
        true
    });
    if ok {
        save_soon(app);
    }
    changed(app);
}

pub fn delete(app: &AppHandle, id: u64) {
    with(app, |st| st.list.retain(|c| c.id != id));
    remove_blobs(app, &[id]);
    save_now(app);
}

/// Xoá hết; `all` = cả mục 📍. Dọn luôn file danh sách hỏng còn cất lại.
pub fn clear(app: &AppHandle, all: bool) {
    let gone: Vec<u64> = with(app, |st| {
        let gone = st.list.iter().filter(|c| all || !c.pinned).map(|c| c.id).collect();
        st.list.retain(|c| !all && c.pinned);
        st.store_err = "";
        gone
    });
    remove_blobs(app, &gone);
    if let Some(d) = dir(app) {
        let _ = std::fs::remove_file(d.join("index.bad"));
    }
    save_now(app);
    changed(app);
}

/// Giữ lại / thôi giữ. Lỗi "pins" = đã đủ số mục 📍.
pub fn set_pinned(app: &AppHandle, id: u64, pinned: bool) -> Result<(), &'static str> {
    with(app, |st| {
        if pinned && st.list.iter().filter(|c| c.pinned).count() >= hist::PIN_MAX {
            return Err("pins");
        }
        if let Some(c) = st.list.iter_mut().find(|c| c.id == id) {
            c.pinned = pinned;
        }
        Ok(())
    })?;
    save_soon(app);
    Ok(())
}

pub fn get(app: &AppHandle, id: u64) -> Option<Clip> {
    with(app, |st| st.list.iter().find(|c| c.id == id).cloned())
}

pub fn paused_ms() -> i64 {
    (PAUSED_UNTIL.load(Ordering::SeqCst) - now()).max(0)
}

pub fn pause(pause: bool) {
    PAUSED_UNTIL.store(if pause { now() + PAUSE_MS } else { 0 }, Ordering::SeqCst);
}

/// (các dòng khớp, tổng số mục đang giữ, lỗi lưu đĩa).
pub fn rows(app: &AppHandle, query: &str, filter: &str) -> (Vec<Row>, usize, &'static str) {
    let s = crate::store::load_settings(app);
    with(app, |st| {
        if prune(app, st, &s) {
            save_soon(app);
        }
        (hist::search(&st.list, query, filter).into_iter().take(ROWS_MAX).map(hist::row).collect(), st.list.len(), st.store_err)
    })
}

pub fn store_error() -> &'static str {
    STATE.lock().map(|s| s.store_err).unwrap_or("")
}

/// Đặt mục `id` vào clipboard; `paste` = dán luôn vào app đang dùng trước khi mở danh sách.
/// Trả mã kết quả (`clips.done.<mã>`): "copied" | "pasted" | "notarget" | lỗi của
/// selection::paste_clipboard (đã chép, chưa dán). Err = chưa chép được.
pub fn use_clip(app: &AppHandle, id: u64, paste: bool) -> Result<&'static str, &'static str> {
    let clip = get(app, id).ok_or("missing")?;
    {
        let _borrow = crate::clip_os::borrow(); // đừng tự ghi lại thứ vừa lấy ra
        match clip.kind {
            Kind::Text => crate::shot::copy_text(&clip.text)?,
            Kind::Image => crate::shot::copy(&image(app, id, false).ok_or("missing")?)?,
        }
    }
    with(app, |st| hist::touch(&mut st.list, id, now()));
    save_soon(app);
    if !paste {
        return Ok("copied");
    }
    let target = TARGET.load(Ordering::SeqCst);
    if target == 0 {
        return Ok("notarget");
    }
    match crate::selection::paste_clipboard(target) {
        Ok(()) => {
            hide(app);
            Ok("pasted")
        }
        Err(code) => Ok(code),
    }
}

// ─── Nghe clipboard ──────────────────────────────────────────────────────────

#[cfg(windows)]
mod watch {
    use super::*;
    use crate::clip_os::{self, Content};
    use windows_sys::Win32::System::DataExchange::{AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetMessageW, PeekMessageW, PostThreadMessageW,
        HWND_MESSAGE, MSG, PM_REMOVE, WM_CLIPBOARDUPDATE, WM_QUIT,
    };

    /// Luồng đang nghe, None = đang tắt.
    static THREAD: Mutex<Option<u32>> = Mutex::new(None);

    pub fn set(app: &AppHandle, on: bool) {
        let mut cur = THREAD.lock().unwrap_or_else(|e| e.into_inner());
        match (*cur, on) {
            (Some(tid), false) => {
                // SAFETY: luồng này do `set` dựng và chỉ kết thúc khi nhận WM_QUIT.
                unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
                *cur = None;
            }
            (None, true) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let app = app.clone();
                std::thread::spawn(move || {
                    let mut last = clip_os::seq();
                    run(tx, || on_change(&app, &mut last));
                });
                *cur = rx.recv().ok().flatten();
                if cur.is_none() {
                    log("không nghe được clipboard");
                }
            }
            _ => {}
        }
    }

    pub fn running() -> bool {
        THREAD.lock().map(|t| t.is_some()).unwrap_or(false)
    }

    /// Nghe tới khi luồng nhận WM_QUIT. `ready` nhận id luồng, hoặc None nếu không nghe được.
    fn run(ready: std::sync::mpsc::Sender<Option<u32>>, mut changed: impl FnMut()) {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: cửa sổ chỉ nhận thông điệp, sống và chết trong luồng này. WM_CLIPBOARDUPDATE
        // là thông điệp gửi vào hàng đợi nên lấy thẳng ở GetMessageW, không cần wndproc riêng.
        unsafe {
            let hwnd = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            if hwnd.is_null() || AddClipboardFormatListener(hwnd) == 0 {
                if !hwnd.is_null() {
                    DestroyWindow(hwnd);
                }
                let _ = ready.send(None);
                return;
            }
            let _ = ready.send(Some(GetCurrentThreadId()));
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message != WM_CLIPBOARDUPDATE {
                    DispatchMessageW(&msg);
                    continue;
                }
                // App nguồn vừa đóng clipboard; nhiều app (Excel…) ghi làm mấy lượt.
                std::thread::sleep(Duration::from_millis(80));
                while PeekMessageW(&mut msg, hwnd, WM_CLIPBOARDUPDATE, WM_CLIPBOARDUPDATE, PM_REMOVE) != 0 {}
                changed();
            }
            RemoveClipboardFormatListener(hwnd);
            DestroyWindow(hwnd);
        }
    }

    fn on_change(app: &AppHandle, last: &mut u32) {
        // Bông hoa đang mượn clipboard: chờ trả xong rồi mới biết là của ai.
        for _ in 0..120 {
            if !clip_os::borrowed() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let seq = clip_os::seq();
        if seq == *last || clip_os::borrowed() {
            return;
        }
        *last = seq;
        if clip_os::is_ours(seq) || super::paused_ms() > 0 {
            return;
        }
        let s = crate::store::load_settings(app);
        // SAFETY: chỉ hỏi cửa sổ.
        let (owner, front) = unsafe { (GetClipboardOwner(), GetForegroundWindow()) };
        let owner = crate::selection::exe_of_window(owner as isize);
        let front = crate::selection::exe_of_window(front as isize);
        if [&owner, &front].into_iter().flatten().any(|e| hist::is_blocked(&s.clips_block, e)) {
            return;
        }
        let mut clip = Clip {
            id: 0,
            kind: Kind::Text,
            text: String::new(),
            app: owner.or(front).unwrap_or_default(),
            at: super::now(),
            pinned: false,
            bytes: 0,
            w: 0,
            h: 0,
            hash: String::new(),
        };
        match clip_os::read() {
            Content::Text(t) if !t.trim().is_empty() && t.len() <= hist::TEXT_MAX => {
                clip.text = t;
                super::add(app, &s, clip, None);
            }
            Content::Image if s.clips_images => {
                let Some(img) = arboard::Clipboard::new().ok().and_then(|mut c| c.get_image().ok()) else { return };
                // Clipboard đổi giữa lúc kiểm dấu "không lưu" và lúc đọc ảnh: bỏ, sẽ có lượt sau.
                if clip_os::seq() != seq {
                    return;
                }
                let (w, h) = (img.width as u32, img.height as u32);
                let (tw, th) = hist::thumb_size(w, h, 240, 120);
                let packed = super::png(&img.bytes, w, h).zip(super::png(&hist::shrink(&img.bytes, w, h, tw, th), tw, th));
                let Some((full, thumb)) = packed else { return };
                clip.kind = Kind::Image;
                clip.bytes = (full.len() + thumb.len()) as u64;
                (clip.w, clip.h) = (w, h);
                if clip.bytes > hist::IMAGE_MAX {
                    log("ảnh quá lớn, không lưu");
                    return;
                }
                use sha2::Digest;
                clip.hash = sha2::Sha256::digest(&img.bytes).iter().map(|b| format!("{b:02x}")).collect();
                super::add(app, &s, clip, Some((full, thumb)));
            }
            _ => {}
        }
    }

    /// Đụng clipboard thật (giữ rồi trả lại): `cargo test live_clipboard -- --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn live_clipboard_listener_hears_every_copy_and_stops() {
        let before = clip_os::save();
        assert!(!matches!(before, clip_os::Saved::Unsavable), "clipboard đang có thứ không giữ được, bỏ qua test");
        let (tx, rx) = std::sync::mpsc::channel();
        let (etx, erx) = std::sync::mpsc::channel();
        let th = std::thread::spawn(move || run(tx, || etx.send(clip_os::is_ours(clip_os::seq())).unwrap()));
        let tid = rx.recv().unwrap().expect("không đăng ký nghe được");
        let mut cb = arboard::Clipboard::new().unwrap();
        cb.set_text("người dùng chép").unwrap();
        let user = erx.recv_timeout(Duration::from_secs(3));
        let ours = {
            let _b = clip_os::borrow();
            cb.set_text("app chép tạm").unwrap();
            cb.set_text("người dùng chép").unwrap();
            drop(_b);
            erx.recv_timeout(Duration::from_secs(3))
        };
        // SAFETY: luồng của chính test này.
        unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
        th.join().unwrap();
        before.restore();
        assert_eq!((user, ours), (Ok(false), Ok(true)));
    }
}

/// RGBA → PNG, nén nhanh.
#[cfg_attr(not(windows), allow(dead_code))]
fn png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut wr = enc.write_header().ok()?;
    wr.write_image_data(rgba).ok()?;
    wr.finish().ok()?;
    Some(out)
}

// ─── Phím tắt (cùng khuôn với launcher.rs) ───────────────────────────────────

struct Rt {
    shortcut: Option<tauri_plugin_global_shortcut::Shortcut>,
    status: String,
}

static RT: Mutex<Rt> = Mutex::new(Rt { shortcut: None, status: String::new() });

/// Đăng ký (lại) phím tắt; tính năng tắt thì không giữ phím nào.
pub fn register(app: &AppHandle) {
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
    let s = crate::store::load_settings(app);
    let spec = s.clips_hotkey.trim().to_string();
    let gs = app.global_shortcut();
    let mut rt = RT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sc) = rt.shortcut.take() {
        let _ = gs.unregister(sc);
    }
    rt.status.clear();
    if spec.is_empty() || !on(&s) {
        return;
    }
    match Shortcut::from_str(&spec) {
        Ok(sc) => match gs.register(sc) {
            Ok(()) => rt.shortcut = Some(sc),
            Err(e) => rt.status = format!("Phím {spec} không đăng ký được (app khác đã dùng?): {e}"),
        },
        Err(_) => rt.status = format!("Phím {spec} sai cú pháp (vd: {}).", hist::DEFAULT_HOTKEY),
    }
}

pub fn hotkey_error() -> String {
    RT.lock().map(|rt| rt.status.clone()).unwrap_or_default()
}

/// Đang bật mà không nghe được clipboard.
pub fn deaf(app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        on(&crate::store::load_settings(app)) && !watch::running()
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        false
    }
}

pub fn is_shortcut(sc: &tauri_plugin_global_shortcut::Shortcut) -> bool {
    RT.lock().ok().and_then(|rt| rt.shortcut).is_some_and(|mine| mine.id() == sc.id())
}

// ─── Vòng đời + cửa sổ ───────────────────────────────────────────────────────

/// Áp cài đặt: bật / tắt bộ nghe, dựng sẵn hoặc bỏ cửa sổ. Phím tắt đăng ký riêng (register).
pub fn configure(app: &AppHandle, s: &Settings) {
    #[cfg(windows)]
    watch::set(app, on(s));
    let (app, on) = (app.clone(), on(s));
    // Dựng / huỷ cửa sổ ngoài main thread (xem windows.rs).
    std::thread::spawn(move || {
        if on {
            let _ = window(&app);
        } else {
            let _guard = BUILD.lock().unwrap_or_else(|e| e.into_inner());
            // Đang hiện (người dùng đang đọc phần giới thiệu) thì để lần tắt app dọn.
            if let Some(w) = app.get_webview_window(LABEL).filter(|w| !w.is_visible().unwrap_or(false)) {
                let _ = w.destroy();
            }
        }
    });
}

/// Mở app. "Xoá khi thoát" xoá cả ở đây, phòng lần trước app tắt đột ngột.
pub fn start(app: &AppHandle) {
    let s = crate::store::load_settings(app);
    if s.clips_clear_exit {
        clear(app, false);
    }
    if on(&s) {
        configure(app, &s);
    }
}

/// Thoát app từ khay: ghi nốt phần đang chờ, hoặc xoá nếu người dùng chọn vậy.
pub fn on_quit(app: &AppHandle) {
    let s = crate::store::load_settings(app);
    if s.clips_clear_exit {
        clear(app, false);
    } else if STATE.lock().is_ok_and(|st| st.loaded) {
        save_now(app);
    }
}

fn window(app: &AppHandle) -> Option<(tauri::WebviewWindow, bool)> {
    let _guard = BUILD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some((w, false));
    }
    tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("clips.html".into()))
        .title("Clipboard")
        .inner_size(WIDTH, HEIGHT)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .build()
        .map_err(|e| log(&format!("không dựng được cửa sổ: {e}")))
        .ok()
        .map(|w| (w, true))
}

/// Phím tắt, khay, menu pet: đang hiện thì ẩn, đang ẩn thì hiện ở màn hình có con trỏ.
pub fn toggle(app: &AppHandle) {
    if !cfg!(windows) {
        return;
    }
    if app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false)) {
        hide(app);
        return;
    }
    // Nhớ nơi sẽ dán TRƯỚC khi cửa sổ của mình lấy focus.
    TARGET.store(crate::selection::paste_target().unwrap_or(0), Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let Some((w, fresh)) = window(&app) else { return };
        let area = crate::launcher::area_at_cursor(&app);
        // Đặt vị trí trước để cửa sổ nhận DPI của màn hình đó, rồi mới tính cỡ thật.
        let _ = w.set_position(PhysicalPosition::new(area.0, area.1));
        let scale = w.scale_factor().unwrap_or(1.0);
        let _ = w.set_size(tauri::LogicalSize::new(WIDTH, HEIGHT));
        let (x, y) = place(area, ((WIDTH * scale) as i32, (HEIGHT * scale) as i32));
        let _ = w.set_position(PhysicalPosition::new(x, y));
        let _ = w.show();
        let _ = w.set_focus();
        // Trang vừa dựng tự nạp; phát sự kiện lúc này nó chưa kịp nghe.
        if fresh {
            crate::windows::force_repaint(&app, LABEL);
        }
        let _ = app.emit_to(LABEL, "clips-show", ());
    });
}

/// Giữa vùng làm việc, không tràn ra ngoài.
fn place(area: (i32, i32, i32, i32), size: (i32, i32)) -> (i32, i32) {
    (area.0 + ((area.2 - size.0) / 2).max(0), area.1 + ((area.3 - size.1) / 2).max(0))
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip() {
        let px: Vec<u8> = (0..6 * 4 * 4).map(|i| (i * 3) as u8).collect();
        let bytes = png(&px, 6, 4).unwrap();
        let back = tauri::image::Image::from_bytes(&bytes).unwrap();
        assert_eq!((back.width(), back.height(), back.rgba()), (6, 4, px.as_slice()));
    }

    #[test]
    fn window_stays_inside_the_work_area() {
        assert_eq!(place((0, 0, 1920, 1040), (480, 560)), (720, 240));
        assert_eq!(place((-1280, 0, 1280, 500), (480, 560)), (-880, 0));
    }
}
