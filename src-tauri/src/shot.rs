// 📸 Chụp màn hình (PLAN.md 20): phím tắt toàn cục (mặc định Print Screen), khay hoặc menu
// của pet → chụp màn hình đang chứa con trỏ → cửa sổ `shot` phủ kín màn hình đó cho người
// dùng khoanh vùng, vẽ chú thích, rồi chép vào clipboard hoặc lưu PNG.
//
// Ảnh không rời khỏi máy: khung hình gốc nằm trong RAM (FRAME) cho tới khi trang lấy về,
// trang chỉ gửi lại vùng đã cắt khi người dùng bấm chép / lưu. Ngoại lệ duy nhất là đọc chữ
// bằng AI (ocr.rs), chỉ chạy khi người dùng bấm hoặc đã bật trong Cài đặt.
//
// Cửa sổ dựng SẴN và ẩn (`warm`): dựng lúc bấm phím mất ~300 ms, thấy rõ là khựng. Đóng thì
// ẩn + nạp lại trang cho sạch, chờ lần sau. Chụp xong thì trang trong suốt phủ lớp tối lên
// màn hình thật NGAY, ảnh (vài MB) lắp vào bên dưới sau. Cửa sổ được "che" (DWM cloak) tới
// khi lớp tối vẽ xong rồi mới lộ ra một lần, không nháy, không hiệu ứng phóng to của Windows. Hình học vùng chọn: app/js/shot-core.js (thuần). Chỉ Windows.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};

pub const LABEL: &str = "shot";
pub const DEFAULT_HOTKEY: &str = "PrintScreen";
/// Phím mặc định tới v0.12.12: ai còn để nguyên thì chuyển sang phím mới (store.rs).
pub const OLD_DEFAULT_HOTKEY: &str = "Ctrl+Alt+X";

/// Trần cho ảnh trang gửi về (PNG của vùng cắt): màn 8K nén PNG vẫn dưới mức này.
const PNG_MAX: usize = 60 * 1024 * 1024;
/// Trang không báo sẵn sàng trong ngần này thì coi như hỏng, dọn đi để lần sau còn chụp được.
const READY_TIMEOUT_MS: u64 = 8000;

/// Đang có một lần chụp (từ lúc bấm phím tới khi cửa sổ bị huỷ).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Quá ngần này sau khi trang sẵn sàng mà chưa báo đã vẽ thì cứ lộ cửa sổ ra.
const REVEAL_TIMEOUT_MS: u64 = 300;

/// Trang đã nhận lần chụp và vẽ lớp tối (cửa sổ có thể còn đang che, xem `reveal`).
static READY: AtomicBool = AtomicBool::new(false);
/// Cửa sổ của lần chụp này đã lộ ra cho người dùng thấy.
static REVEALED: AtomicBool = AtomicBool::new(false);
/// Giữ trong lúc dựng cửa sổ: bộ dựng sẵn và phím tắt không cùng dựng một label.
static BUILD: Mutex<()> = Mutex::new(());
/// Số thứ tự lần chụp: bộ canh giờ của lần trước không được dọn nhầm lần sau.
static RUN: AtomicU64 = AtomicU64::new(0);
/// Lần chụp gần nhất đã bị đóng (Esc, ✕, xong việc): việc chạy lâu (đọc chữ bằng AI) hỏi
/// `still_open` để không mở cửa sổ dịch cho một lần chụp người dùng đã huỷ.
static CLOSED_RUN: AtomicU64 = AtomicU64::new(0);
/// Khung hình gốc (file BMP 24-bit) chờ trang lấy về; lấy xong là bỏ khỏi đây.
static FRAME: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// Góc trên-trái (pixel thật, toạ độ desktop ảo) của màn hình vừa chụp: ảnh ghim đặt lại
/// đúng chỗ vùng chọn nhờ nó.
static ORIGIN: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// Ảnh vừa đưa cho OCR của Windows, giữ lại trong RAM để cửa sổ dịch còn "đọc lại bằng AI"
/// được: bộ đọc sai ngôn ngữ (máy chỉ có gói tiếng Anh, ảnh là chữ Nhật) không báo lỗi mà
/// trả chữ rác, và người dùng chỉ thấy điều đó sau khi lớp phủ đã đóng. Gắn với `seq` của
/// đoạn chữ OCR; bỏ đi khi chụp lần mới, khi đã đọc lại, hoặc sau REREAD_TTL.
struct Reread {
    seq: u64,
    png: Vec<u8>,
    at: std::time::Instant,
}

static REREAD: Mutex<Option<Reread>> = Mutex::new(None);
const REREAD_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Giữ `png` cho đoạn chữ `seq`. Ảnh lớn hơn trần gửi cho AI thì không giữ (không có nút).
pub fn keep_reread(seq: u64, png: Vec<u8>) {
    let keep = png.len() <= crate::ocr::AI_IMAGE_MAX;
    *REREAD.lock().unwrap_or_else(|e| e.into_inner()) =
        keep.then(|| Reread { seq, png, at: std::time::Instant::now() });
}

/// Ảnh đang giữ cho đoạn chữ `seq`, nếu còn hạn.
pub fn reread_png(seq: u64) -> Option<Vec<u8>> {
    let mut guard = REREAD.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_some_and(|r| r.at.elapsed() > REREAD_TTL) {
        *guard = None;
    }
    guard.as_ref().filter(|r| r.seq == seq).map(|r| r.png.clone())
}

pub fn clear_reread() {
    *REREAD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// selection.rs hỏi để KHÔNG coi cú kéo khoanh vùng là bôi đen văn bản.
pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Số thứ tự của lần chụp đang mở (0 = chưa chụp lần nào).
pub fn current_run() -> u64 {
    RUN.load(Ordering::SeqCst)
}

/// Lần chụp `run` còn mở không: chưa bị đóng và chưa có lần chụp mới thay thế.
pub fn still_open(run: u64) -> bool {
    run_open(run, RUN.load(Ordering::SeqCst), CLOSED_RUN.load(Ordering::SeqCst))
}

// ─── Hàm thuần ───────────────────────────────────────────────────────────────

/// Số byte một dòng BMP 24-bit: 3 byte mỗi pixel, tròn lên bội của 4.
pub fn bmp_stride(w: u32) -> usize {
    (w as usize * 3).div_ceil(4) * 4
}

/// Header file BMP 24-bit, dòng trên cùng đứng trước (chiều cao âm), cho ảnh w × h. 24-bit
/// chứ không 32: không có byte alpha rác phải sửa từng pixel, và nhẹ hơn khi gửi sang trang.
pub fn bmp_header(w: u32, h: u32) -> [u8; 54] {
    let pixels = bmp_stride(w) * h as usize;
    let mut b = [0u8; 54];
    b[0] = b'B';
    b[1] = b'M';
    b[2..6].copy_from_slice(&((54 + pixels) as u32).to_le_bytes());
    b[10..14].copy_from_slice(&54u32.to_le_bytes());
    b[14..18].copy_from_slice(&40u32.to_le_bytes());
    b[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    b[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
    b[26..28].copy_from_slice(&1u16.to_le_bytes());
    b[28..30].copy_from_slice(&24u16.to_le_bytes());
    b[34..38].copy_from_slice(&(pixels as u32).to_le_bytes());
    b
}

/// `run` còn mở khi nó là lần chụp hiện tại và chưa bị đóng.
pub fn run_open(run: u64, current: u64, closed: u64) -> bool {
    run != 0 && run == current && run != closed
}

/// Màn hình (x, y, w, h) chứa điểm (px, py); không màn nào chứa thì lấy màn đầu.
pub fn monitor_at(mons: &[(i32, i32, i32, i32)], px: i32, py: i32) -> Option<(i32, i32, i32, i32)> {
    mons.iter()
        .copied()
        .find(|&(x, y, w, h)| px >= x && px < x + w && py >= y && py < y + h)
        .or_else(|| mons.first().copied())
}

/// Giải `data:image/png;base64,…` từ canvas của trang. Lỗi là mã cho giao diện tự dịch
/// (`shot.err.<mã>`): sai dạng, không phải PNG, hoặc quá lớn đều là "image".
pub fn png_from_data_url(url: &str) -> Result<Vec<u8>, &'static str> {
    use base64::Engine;
    let b64 = url.strip_prefix("data:image/png;base64,").ok_or("image")?;
    if b64.len() / 4 * 3 > PNG_MAX {
        return Err("image");
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| "image")?;
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Err("image");
    }
    Ok(bytes)
}

/// Tên file gợi ý cho hộp Lưu: chỉ giữ chữ, số, `-`, `_`, `.`; luôn kết thúc bằng `.png`.
pub fn safe_name(name: &str) -> String {
    let stem = name.strip_suffix(".png").unwrap_or(name);
    let clean: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(80)
        .collect();
    format!("{}.png", if clean.is_empty() { "Screenshot" } else { &clean })
}

// ─── Phím tắt (cùng khuôn với launcher.rs) ───────────────────────────────────

struct Rt {
    shortcut: Option<tauri_plugin_global_shortcut::Shortcut>,
    status: String,
    /// Đang dùng đúng phím Print Screen (không kèm Ctrl / Alt / Shift).
    prtsc: bool,
}

static RT: Mutex<Rt> = Mutex::new(Rt { shortcut: None, status: String::new(), prtsc: false });

/// Đưa các cách gõ quen tay ("Prt Sc", "prtscn", "Print Screen") về tên thư viện phím tắt
/// hiểu; giữ nguyên phần Ctrl / Alt / Shift và mọi phím khác.
pub fn clean_hotkey(spec: &str) -> String {
    let spec = spec.trim();
    let (mods, key) = match spec.rfind('+') {
        Some(i) => spec.split_at(i + 1),
        None => ("", spec),
    };
    let bare: String = key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    match bare.as_str() {
        "prtsc" | "prtscn" | "prtscr" | "prntscrn" | "printscreen" | "printscrn" => format!("{mods}PrintScreen"),
        _ => spec.to_string(),
    }
}

/// Windows 11 có đang dành phím Print Screen cho Snipping Tool không. `setting` là
/// PrintScreenKeyForSnippingEnabled; chưa từng chỉnh (None) thì từ bản 22H2 mặc định là bật.
fn snipping_owns_key(setting: Option<u32>, build: u32) -> bool {
    setting.map_or(build >= 22621, |v| v != 0)
}

#[cfg(windows)]
fn snipping_active() -> bool {
    use windows_sys::Win32::System::Registry::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn read(root: HKEY, path: &str, name: &str, kind: u32, buf: &mut [u8]) -> Option<usize> {
        let mut len = buf.len() as u32;
        // SAFETY: hai chuỗi kết thúc bằng 0, buf dài đúng len byte.
        let rc = unsafe {
            RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), kind, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
        };
        (rc == 0).then_some(len as usize)
    }
    let mut dw = [0u8; 4];
    let setting = read(HKEY_CURRENT_USER, r"Control Panel\Keyboard", "PrintScreenKeyForSnippingEnabled", RRF_RT_REG_DWORD, &mut dw)
        .map(|_| u32::from_le_bytes(dw));
    let mut text = [0u8; 32];
    let build = read(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild", RRF_RT_REG_SZ, &mut text)
        .map(|n| text[..n].chunks_exact(2).map(|c| c[0] as char).take_while(char::is_ascii_digit).collect::<String>())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    snipping_owns_key(setting, build)
}

#[cfg(not(windows))]
fn snipping_active() -> bool {
    false
}

/// Đăng ký (lại) phím tắt. Gọi lúc khởi động, khi đổi trong Cài đặt, và sau mỗi lần phím
/// bắt chữ gọi `unregister_all` (main.rs). Ngoài Windows thì không đăng ký gì.
pub fn register(app: &AppHandle) {
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
    let spec = crate::store::load_settings(app).shot_hotkey.trim().to_string();
    let is_prtsc = spec.eq_ignore_ascii_case(DEFAULT_HOTKEY);
    let gs = app.global_shortcut();
    let mut rt = RT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sc) = rt.shortcut.take() {
        let _ = gs.unregister(sc);
    }
    rt.status.clear();
    rt.prtsc = is_prtsc;
    if spec.is_empty() || !cfg!(windows) {
        return;
    }
    // Đăng ký thất bại (sai cú pháp, trùng app khác) thì API không ồn ào gì: ghi lại để
    // Cài đặt báo cho người dùng.
    match Shortcut::from_str(&spec) {
        Ok(sc) => match gs.register(sc) {
            Ok(()) => rt.shortcut = Some(sc),
            Err(e) => {
                rt.status = format!("Phím {spec} không đăng ký được (app khác đã dùng?): {e}");
                log(&rt.status);
            }
        },
        Err(_) => rt.status = format!("Phím {spec} sai cú pháp (vd: PrintScreen hoặc Ctrl+Alt+X)."),
    }
}

/// Lỗi đăng ký phím gần nhất, rỗng = ổn. Print Screen đang bị Windows giành cũng báo ở đây:
/// đăng ký vẫn "thành công" nhưng bấm phím lại mở Snipping Tool. Đọc lại mỗi lần hỏi nên
/// người dùng tắt bên Windows xong là hết báo.
pub fn status() -> String {
    let (status, prtsc) = RT.lock().map(|rt| (rt.status.clone(), rt.prtsc)).unwrap_or_default();
    if prtsc && snipping_active() {
        return "Windows đang dành phím Print Screen cho Snipping Tool. Tắt ở: Cài đặt Windows → Trợ năng → Bàn phím → \"Dùng phím Print screen để mở chụp màn hình\", hoặc chọn phím khác ở đây.".into();
    }
    status
}

pub fn is_shortcut(sc: &tauri_plugin_global_shortcut::Shortcut) -> bool {
    RT.lock().ok().and_then(|rt| rt.shortcut).is_some_and(|mine| mine.id() == sc.id())
}

// ─── Chụp + cửa sổ ───────────────────────────────────────────────────────────

fn log(msg: &str) {
    eprintln!("[shot] {msg}");
}

/// Bắt đầu một lần chụp. `delay_ms`: mở từ menu thì chờ menu đóng hẳn rồi mới chụp, kẻo
/// menu dính vào ảnh. Đang chụp dở thì bỏ qua.
pub fn start(app: &AppHandle, delay_ms: u64) {
    if !cfg!(windows) || ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    READY.store(false, Ordering::SeqCst);
    REVEALED.store(false, Ordering::SeqCst);
    clear_reread();
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    // Luồng riêng: dựng cửa sổ trên main thread làm treo WebView2 (xem windows.rs).
    std::thread::spawn(move || {
        if delay_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        }
        if let Err(e) = open(&app) {
            log(&format!("không chụp được: {e}"));
            close(&app);
            return;
        }
        // Trang hỏng (ảnh không nạp, JS lỗi) thì không bao giờ gọi shot_ready: dọn đi,
        // nếu không ACTIVE kẹt mãi và phím tắt thành vô dụng.
        std::thread::sleep(std::time::Duration::from_millis(READY_TIMEOUT_MS));
        if RUN.load(Ordering::SeqCst) == run && ACTIVE.load(Ordering::SeqCst) && !READY.load(Ordering::SeqCst) {
            log("trang không báo sẵn sàng, huỷ lần chụp");
            close(&app);
        }
    });
}

fn open(app: &AppHandle) -> Result<(), String> {
    let mons: Vec<(i32, i32, i32, i32)> = app
        .available_monitors()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32))
        .collect();
    let (cx, cy) = cursor();
    let (x, y, w, h) = monitor_at(&mons, cx, cy).ok_or("không thấy màn hình nào")?;
    let frame = capture(x, y, w, h)?;
    *ORIGIN.lock().unwrap_or_else(|e| e.into_inner()) = (x, y);
    // Cất khung hình TRƯỚC khi gọi trang: trang đang nạp dở thì tự lấy lúc nạp xong, trang
    // đã sẵn sàng thì lấy khi nhận "shot-go".
    *FRAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);

    let win = window(app)?;
    // Dời sang đúng màn hình trước rồi mới đặt cỡ: đổi màn hình là đổi DPI của cửa sổ.
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
    // Hiện nhưng còn che: WebView2 chỉ vẽ khi cửa sổ đang hiện. Kèm cỡ ảnh để trang vẽ lớp
    // tối ngay, khỏi chờ nhận ảnh.
    cloak(&win, true);
    let _ = win.show();
    app.emit_to(LABEL, "shot-go", (w, h)).map_err(|e| e.to_string())
}

/// Cửa sổ chụp (ẩn): lấy cái đang chờ sẵn, chưa có thì dựng. Chạy ngoài main thread.
fn window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    let _guard = BUILD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    let win = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("shot.html".into()))
        .title("Chụp màn hình")
        // Trong suốt: lớp tối phủ lên màn hình thật trước khi ảnh tới, và khung nào lọt ra
        // sớm thì người dùng chỉ thấy đúng màn hình đang có chứ không nháy đen.
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    no_animation(&win);
    Ok(win)
}

/// Dựng sẵn cửa sổ chụp để bấm phím là có ngay. Tắt phím tắt = ít dùng: không giữ (đỡ tốn
/// RAM cho một trang WebView2), lần chụp từ menu sẽ tự dựng.
pub fn warm(app: &AppHandle) {
    if !cfg!(windows) || crate::store::load_settings(app).shot_hotkey.trim().is_empty() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = window(&app) {
            log(&format!("không dựng sẵn được cửa sổ chụp: {e}"));
        }
    });
}

/// Đặt một thuộc tính DWM kiểu BOOL cho cửa sổ.
#[cfg(windows)]
fn dwm_flag(w: &tauri::WebviewWindow, attr: i32, on: bool) {
    let Ok(h) = w.hwnd() else { return };
    let v: i32 = on.into();
    // SAFETY: cửa sổ của chính app; `v` là BOOL 4 byte sống qua lời gọi.
    let hr = unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h.0 as _, attr as _, (&v as *const i32).cast(), 4)
    };
    if hr < 0 {
        log(&format!("DwmSetWindowAttribute({attr}, {on}) lỗi {hr:#x}"));
    }
}

/// Bỏ hiệu ứng mờ dần / phóng to (~90 ms) Windows chạy khi hiện cửa sổ.
fn no_animation(_w: &tauri::WebviewWindow) {
    #[cfg(windows)]
    dwm_flag(_w, windows_sys::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED as i32, true);
}

/// Che / bỏ che: cửa sổ bị che vẫn "đang hiện" nên WebView2 vẽ bình thường, nhưng không ai thấy.
fn cloak(_w: &tauri::WebviewWindow, _on: bool) {
    #[cfg(windows)]
    dwm_flag(_w, windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAK as i32, _on);
}

/// Trang lấy khung hình gốc (một lần): trả file BMP rồi bỏ khỏi RAM phía Rust.
pub fn take_frame() -> Option<Vec<u8>> {
    FRAME.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Trang đã nhận lần chụp (cửa sổ đang hiện nhưng còn che, xem `open`). Lớp tối lên màn hình
/// xong thì trang gọi `reveal`.
pub fn ready(app: &AppHandle) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        READY.store(true, Ordering::SeqCst);
        let _ = w.set_focus();
        // Trang không báo đã vẽ (WebView2 coi cửa sổ che là khuất, máy nghẽn): cứ lộ ra,
        // nếu không người dùng có một lớp phủ vô hình đang giữ bàn phím.
        let run = current_run();
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(REVEAL_TIMEOUT_MS));
            if still_open(run) {
                reveal(&app);
            }
        });
    }
}

/// Đưa lớp phủ lên trên mọi cửa sổ. Cửa sổ chờ sẵn lâu nên cờ "luôn nổi" đặt lúc dựng không
/// đủ: có lần nó hiện, giữ bàn phím mà lại nằm dưới cửa sổ khác.
fn raise(_w: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let Ok(h) = _w.hwnd() else { return };
        // SAFETY: cửa sổ của chính app; chỉ đổi thứ tự trên dưới, không đổi chỗ / cỡ.
        let ok = unsafe { SetWindowPos(h.0 as _, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        let topmost = unsafe { GetWindowLongW(h.0 as _, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
        if ok == 0 || !topmost {
            log("không đưa được lớp phủ lên trên cùng");
        }
    }
}

/// Khung đầu đã vẽ xong: bỏ che, lớp phủ hiện ra trọn vẹn trong một lần.
pub fn reveal(app: &AppHandle) {
    if !READY.load(Ordering::SeqCst) || REVEALED.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        raise(&w);
        cloak(&w, false);
    }
}

/// Kết thúc lần chụp (Esc, ✕, Alt+F4, chép / lưu xong, hoặc lỗi): ẩn ngay, bỏ khung hình, nạp
/// lại trang (bỏ ảnh + nét vẽ khỏi RAM) để chờ lần sau. Trang hỏng, hoặc đã tắt phím tắt, thì
/// huỷ cửa sổ ở luồng riêng.
pub fn close(app: &AppHandle) {
    CLOSED_RUN.store(RUN.load(Ordering::SeqCst), Ordering::SeqCst);
    take_frame();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let keep = !crate::store::load_settings(&app).shot_hotkey.trim().is_empty();
        if let Some(w) = app.get_webview_window(LABEL) {
            // eval chỉ báo lỗi khi không gửi được; trang hỏng thì READY chưa bao giờ bật.
            let reset = "window.shotReset ? window.shotReset() : location.reload()";
            if !(keep && READY.load(Ordering::SeqCst) && w.eval(reset).is_ok()) {
                let _ = w.destroy();
            }
        }
        READY.store(false, Ordering::SeqCst);
        ACTIVE.store(false, Ordering::SeqCst);
    });
}

/// Đặt ảnh PNG vào clipboard dưới dạng ảnh. Lỗi là mã (`shot.err.<mã>`).
pub fn copy(png: &[u8]) -> Result<(), &'static str> {
    let img = tauri::image::Image::from_bytes(png).map_err(|_| "image")?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut cb = arboard::Clipboard::new().map_err(|_| "clipboard")?;
    cb.set_image(arboard::ImageData { width: w, height: h, bytes: std::borrow::Cow::Borrowed(img.rgba()) })
        .map_err(|_| "clipboard")?;
    // Đọc lại cho chắc ảnh đã nằm trong clipboard (app khác có thể đang giữ clipboard).
    match cb.get_image() {
        Ok(back) if back.width == w && back.height == h => Ok(()),
        _ => Err("clipboard"),
    }
}

/// Đặt chữ (kết quả đọc chữ trong ảnh) vào clipboard, đọc lại để chắc là đã vào.
pub fn copy_text(text: &str) -> Result<(), &'static str> {
    let mut cb = arboard::Clipboard::new().map_err(|_| "clipboard")?;
    cb.set_text(text.to_string()).map_err(|_| "clipboard")?;
    match cb.get_text() {
        Ok(back) if back.replace("\r\n", "\n") == text.replace("\r\n", "\n") => Ok(()),
        _ => Err("clipboard"),
    }
}

/// RGBA (canvas, PNG) → BGRA (GDI, Windows.Media.Ocr): đổi chỗ kênh đỏ và xanh dương.
pub fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    out
}

/// Đọc chữ trong ảnh PNG của vùng chọn (ocr.rs). Lỗi là mã (`shot.err.<mã>`).
pub fn read_text(png: &[u8], lang: &str) -> Result<crate::ocr::Read, &'static str> {
    let img = tauri::image::Image::from_bytes(png).map_err(|_| "image")?;
    crate::ocr::recognize(&rgba_to_bgra(img.rgba()), img.width(), img.height(), lang)
}

// ─── 📌 Ghim ảnh lên màn hình ────────────────────────────────────────────────
// Mỗi ảnh ghim là một cửa sổ nhỏ luôn nổi (`shotpin-<id>`), đặt đúng chỗ vùng vừa chụp, kéo
// đi được. Ghim giống tờ note: ảnh lưu thành file `<app_data>/shot-pins/<id>.png`, vị trí
// trong `index.json` cùng thư mục, mở app lại là hiện lại đúng chỗ; chỉ mất khi gỡ ghim
// (lúc đó file ảnh bị xoá luôn).

pub const PIN_PREFIX: &str = "shotpin-";
/// Mỗi ảnh ghim giữ một tiến trình WebView2 (~30–50 MB), nên có trần.
pub const PIN_MAX: usize = 5;

/// Một ảnh đang ghim: vị trí + cỡ cửa sổ tính bằng pixel thật trên desktop ảo.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PinMeta {
    pub id: u64,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Danh sách ghim (bản trong RAM của index.json); None = chưa đọc từ đĩa.
static PINS: Mutex<Option<Vec<PinMeta>>> = Mutex::new(None);
/// Lần dời gần nhất: kéo xong đứng yên 400 ms mới ghi đĩa (như note_pins.rs).
static PIN_MOVE_GEN: AtomicU64 = AtomicU64::new(0);

pub fn is_pin(label: &str) -> bool {
    pin_id(label).is_some()
}

/// Id của ảnh ghim từ label cửa sổ (`shotpin-7` → 7).
pub fn pin_id(label: &str) -> Option<u64> {
    label.strip_prefix(PIN_PREFIX)?.parse().ok()
}

/// Cỡ cửa sổ ghim cho ảnh w × h: không nhỏ hơn 48 px mỗi chiều (còn chỗ cho nút ✕).
pub fn pin_size(w: u32, h: u32) -> (u32, u32) {
    (w.max(48), h.max(48))
}

/// Id cho ảnh ghim mới: lớn hơn mọi id đang có (không dùng lại id cũ, kẻo trùng tên file).
pub fn next_pin_id(pins: &[PinMeta]) -> u64 {
    pins.iter().map(|p| p.id).max().unwrap_or(0) + 1
}

/// Vị trí để hiện lại ảnh ghim: giữ nguyên nếu còn thấy được ít nhất 40 px mỗi chiều trên
/// một màn hình nào đó; không thì (rút màn hình phụ, đổi độ phân giải) kéo về góc màn đầu.
pub fn pin_place(p: &PinMeta, mons: &[(i32, i32, i32, i32)]) -> (i32, i32) {
    let seen = mons.iter().any(|&(mx, my, mw, mh)| {
        let ox = (p.x + p.w as i32).min(mx + mw) - p.x.max(mx);
        let oy = (p.y + p.h as i32).min(my + mh) - p.y.max(my);
        ox >= 40 && oy >= 40
    });
    match (seen, mons.first()) {
        (false, Some(&(mx, my, _, _))) => (mx + 40, my + 40),
        _ => (p.x, p.y),
    }
}

fn pin_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?.join("shot-pins");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn pin_file(app: &AppHandle, id: u64) -> Option<std::path::PathBuf> {
    Some(pin_dir(app)?.join(format!("{id}.png")))
}

/// Chạy `f` trên danh sách ghim (đọc index.json ở lần đầu); `f` trả true thì ghi lại đĩa.
fn with_pins<R>(app: &AppHandle, f: impl FnOnce(&mut Vec<PinMeta>) -> (R, bool)) -> R {
    let mut guard = PINS.lock().unwrap_or_else(|e| e.into_inner());
    let pins = guard.get_or_insert_with(|| {
        pin_dir(app)
            .and_then(|d| std::fs::read(d.join("index.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    });
    let (out, dirty) = f(pins);
    if dirty {
        // Ghi file tạm rồi đổi tên: mất điện giữa chừng không làm hỏng danh sách.
        let saved = pin_dir(app).and_then(|d| {
            let tmp = d.join("index.json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(pins).ok()?).ok()?;
            std::fs::rename(&tmp, d.join("index.json")).ok()
        });
        if saved.is_none() {
            log("không ghi được danh sách ảnh ghim");
        }
    }
    out
}

fn monitors(app: &AppHandle) -> Vec<(i32, i32, i32, i32)> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32))
        .collect()
}

/// Dựng cửa sổ cho một ảnh ghim (ẩn; trang nạp xong ảnh thì gọi shotpin_ready để hiện).
/// Chạy ngoài main thread.
fn pin_open(app: &AppHandle, p: &PinMeta, at: (i32, i32)) -> bool {
    let label = format!("{PIN_PREFIX}{}", p.id);
    if app.get_webview_window(&label).is_some() {
        return true;
    }
    let built = tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::App("shot-pin.html".into()))
        .title("Ảnh ghim")
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build();
    match built {
        Ok(win) => {
            let _ = win.set_position(tauri::PhysicalPosition::new(at.0, at.1));
            let _ = win.set_size(tauri::PhysicalSize::new(p.w, p.h));
            true
        }
        Err(e) => {
            log(&format!("không dựng được cửa sổ ghim: {e}"));
            false
        }
    }
}

/// Ghim `png` (vùng chọn kèm nét vẽ) tại vùng (x, y, w, h) của màn hình vừa chụp, tính
/// bằng pixel ảnh. Chạy ngoài main thread. Lỗi là mã: "pins" = đã đủ số ghim, "write" =
/// không lưu được file ảnh.
pub fn pin(app: &AppHandle, png: &[u8], x: i32, y: i32, w: u32, h: u32) -> Result<(), &'static str> {
    let (ox, oy) = *ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
    pin_at(app, png, ox + x, oy + y, w, h)
}

/// Ghim một ảnh từ lịch sử clipboard (clips.rs) vào giữa màn hình có con trỏ; ảnh to hơn 80%
/// màn hình thì cửa sổ thu nhỏ theo tỉ lệ.
pub fn pin_at_cursor(app: &AppHandle, png: &[u8], w: u32, h: u32) -> Result<(), &'static str> {
    let (ax, ay, aw, ah) = crate::launcher::area_at_cursor(app);
    let (pw, ph) = crate::clip_history::thumb_size(w, h, (aw * 4 / 5).max(48) as u32, (ah * 4 / 5).max(48) as u32);
    pin_at(app, png, ax + (aw - pw as i32) / 2, ay + (ah - ph as i32) / 2, pw, ph)
}

/// Ghim tại (x, y) trên màn hình, pixel thật.
fn pin_at(app: &AppHandle, png: &[u8], x: i32, y: i32, w: u32, h: u32) -> Result<(), &'static str> {
    let (pw, ph) = pin_size(w, h);
    let meta = with_pins(app, |pins| {
        if pins.len() >= PIN_MAX {
            return (Err("pins"), false);
        }
        let meta = PinMeta { id: next_pin_id(pins), x, y, w: pw, h: ph };
        // Ảnh phải nằm trên đĩa trước khi ghi vào danh sách.
        if pin_file(app, meta.id).and_then(|f| std::fs::write(f, png).ok()).is_none() {
            return (Err("write"), false);
        }
        pins.push(meta.clone());
        (Ok(meta), true)
    })?;
    if !pin_open(app, &meta, (meta.x, meta.y)) {
        pin_close(app, &format!("{PIN_PREFIX}{}", meta.id));
        return Err("fail");
    }
    Ok(())
}

/// Mở app: hiện lại các ảnh đang ghim. Mục nào mất file ảnh thì bỏ khỏi danh sách.
pub fn restore_pins(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let pins = with_pins(&app, |pins| {
            let before = pins.len();
            pins.retain(|p| pin_file(&app, p.id).is_some_and(|f| f.is_file()));
            (pins.clone(), pins.len() != before)
        });
        let mons = monitors(&app);
        for p in &pins {
            pin_open(&app, p, pin_place(p, &mons));
        }
    });
}

/// PNG của ảnh ghim `label` (trang shot-pin.html lấy về để hiện, hoặc để chép lại).
pub fn pin_image(app: &AppHandle, label: &str) -> Option<Vec<u8>> {
    std::fs::read(pin_file(app, pin_id(label)?)?).ok()
}

/// Người dùng kéo ảnh ghim: nhớ chỗ mới, đứng yên 400 ms thì ghi đĩa.
pub fn pin_moved(app: &AppHandle, label: &str, x: i32, y: i32) {
    let Some(id) = pin_id(label) else { return };
    with_pins(app, |pins| {
        if let Some(p) = pins.iter_mut().find(|p| p.id == id) {
            p.x = x;
            p.y = y;
        }
        ((), false)
    });
    let gen = PIN_MOVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        if PIN_MOVE_GEN.load(Ordering::SeqCst) == gen {
            with_pins(&app, |_| ((), true));
        }
    });
}

/// Gỡ ghim: ẩn ngay, xoá khỏi danh sách và xoá file ảnh, huỷ cửa sổ ở luồng riêng.
pub fn pin_close(app: &AppHandle, label: &str) {
    if let Some(id) = pin_id(label) {
        with_pins(app, |pins| {
            let before = pins.len();
            pins.retain(|p| p.id != id);
            ((), pins.len() != before)
        });
        if let Some(f) = pin_file(app, id) {
            let _ = std::fs::remove_file(f);
        }
    }
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.hide();
    }
    let app = app.clone();
    let label = label.to_string();
    std::thread::spawn(move || {
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.destroy();
        }
    });
}

#[cfg(windows)]
fn cursor() -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: chỉ ghi vào biến cục bộ.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

#[cfg(not(windows))]
fn cursor() -> (i32, i32) {
    (0, 0)
}

/// Chụp vùng (x, y, w, h) của desktop ảo (pixel thật) thành file BMP 24-bit trong RAM.
#[cfg(windows)]
fn capture(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
        SelectObject, BITMAPINFO, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };

    if w <= 0 || h <= 0 || w > 16384 || h > 16384 {
        return Err(format!("cỡ màn hình lạ: {w}×{h}"));
    }
    let mut out = vec![0u8; 54 + bmp_stride(w as u32) * h as usize];
    out[..54].copy_from_slice(&bmp_header(w as u32, h as u32));

    // SAFETY: mọi handle GDI lấy ra đều được trả lại bên dưới; GetDIBits ghi đúng
    // bmp_stride(w) × h byte (pixel 24-bit) vào vùng đệm đã cấp đủ.
    let ok = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err("GetDC thất bại".into());
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let mut ok = false;
        if !mem.is_null() && !bmp.is_null() {
            let old = SelectObject(mem, bmp as _);
            // CAPTUREBLT: lấy cả cửa sổ layered (trong suốt), như pet và các widget.
            let blt = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
            // GetDIBits yêu cầu bitmap không còn được chọn vào DC nào.
            SelectObject(mem, old);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = 40;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // âm = dòng trên cùng đứng trước
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 24;
            let lines = GetDIBits(mem, bmp, 0, h as u32, out[54..].as_mut_ptr() as _, &mut info, DIB_RGB_COLORS);
            ok = blt != 0 && lines == h;
        }
        if !bmp.is_null() {
            DeleteObject(bmp as _);
        }
        if !mem.is_null() {
            DeleteDC(mem);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        ok
    };
    if !ok {
        return Err("chụp màn hình bằng GDI thất bại".into());
    }
    Ok(out)
}

#[cfg(not(windows))]
fn capture(_x: i32, _y: i32, _w: i32, _h: i32) -> Result<Vec<u8>, String> {
    Err("chỉ hỗ trợ Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_hotkey_accepts_the_usual_print_screen_spellings() {
        for s in ["Prt sc", "PrtSc", "prtscn", "Print Screen", " printscreen "] {
            assert_eq!(clean_hotkey(s), "PrintScreen", "{s}");
        }
        assert_eq!(clean_hotkey("Ctrl+Prt Sc"), "Ctrl+PrintScreen");
        assert_eq!(clean_hotkey(" Ctrl+Alt+X "), "Ctrl+Alt+X");
        assert_eq!(clean_hotkey(""), "");
    }

    #[test]
    fn default_hotkey_parses() {
        use std::str::FromStr;
        assert!(tauri_plugin_global_shortcut::Shortcut::from_str(DEFAULT_HOTKEY).is_ok());
    }

    #[test]
    fn snipping_tool_owns_print_screen_only_when_windows_says_so() {
        assert!(snipping_owns_key(Some(1), 19045));
        assert!(!snipping_owns_key(Some(0), 26100));
        assert!(snipping_owns_key(None, 22631), "Windows 11 mới: chưa chỉnh = bật");
        assert!(!snipping_owns_key(None, 19045), "Windows 10: chưa chỉnh = tắt");
    }

    #[test]
    fn bmp_header_describes_a_top_down_24_bit_image() {
        let h = bmp_header(1920, 1080);
        assert_eq!(&h[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(h[2..6].try_into().unwrap()), 54 + 1920 * 1080 * 3);
        assert_eq!(u32::from_le_bytes(h[10..14].try_into().unwrap()), 54);
        assert_eq!(u32::from_le_bytes(h[14..18].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(h[18..22].try_into().unwrap()), 1920);
        assert_eq!(i32::from_le_bytes(h[22..26].try_into().unwrap()), -1080);
        assert_eq!(u16::from_le_bytes(h[26..28].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(h[28..30].try_into().unwrap()), 24);
        // Không nén (BI_RGB = 0).
        assert_eq!(u32::from_le_bytes(h[30..34].try_into().unwrap()), 0);
    }

    #[test]
    fn bmp_rows_are_padded_to_four_bytes() {
        assert_eq!(bmp_stride(1920), 5760);
        assert_eq!(bmp_stride(1366), 4100); // 4098 → 4100
        assert_eq!(bmp_stride(1), 4);
    }

    #[test]
    fn monitor_under_the_cursor_or_the_first_one() {
        let mons = [(0, 0, 1920, 1080), (-2560, 0, 2560, 1440), (1920, 0, 1280, 1024)];
        assert_eq!(monitor_at(&mons, 100, 100), Some(mons[0]));
        assert_eq!(monitor_at(&mons, -1, 500), Some(mons[1]));
        assert_eq!(monitor_at(&mons, 1920, 0), Some(mons[2]));
        // Mép phải / đáy không thuộc màn hình đó.
        assert_eq!(monitor_at(&mons, 1919, 1079), Some(mons[0]));
        // Con trỏ ở chỗ không màn nào phủ: lấy màn đầu.
        assert_eq!(monitor_at(&mons, 9999, 9999), Some(mons[0]));
        assert_eq!(monitor_at(&[], 0, 0), None);
    }

    #[test]
    fn a_closed_or_replaced_capture_is_no_longer_open() {
        assert!(run_open(3, 3, 2));
        // Người dùng bấm Esc trong lúc AI đang đọc.
        assert!(!run_open(3, 3, 3));
        // Đã chụp lần mới.
        assert!(!run_open(3, 4, 3));
        assert!(!run_open(0, 0, 0));
    }

    #[test]
    fn the_image_kept_for_an_ai_reread_belongs_to_one_selection() {
        keep_reread(5, vec![1, 2, 3]);
        assert_eq!(reread_png(5), Some(vec![1, 2, 3]));
        assert_eq!(reread_png(6), None);
        // Quá trần gửi cho AI: không giữ, và ảnh cũ cũng bị bỏ.
        keep_reread(7, vec![0; crate::ocr::AI_IMAGE_MAX + 1]);
        assert_eq!(reread_png(7), None);
        assert_eq!(reread_png(5), None);
        keep_reread(8, vec![9]);
        clear_reread();
        assert_eq!(reread_png(8), None);
    }

    #[test]
    fn data_url_must_be_a_real_png() {
        use base64::Engine;
        let enc = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        assert_eq!(png_from_data_url(&format!("data:image/png;base64,{}", enc(&png))).unwrap(), png);
        assert_eq!(png_from_data_url(&enc(&png)), Err("image"));
        assert_eq!(png_from_data_url("data:image/png;base64,@@@"), Err("image"));
        assert_eq!(png_from_data_url(&format!("data:image/png;base64,{}", enc(b"GIF89a"))), Err("image"));
        assert_eq!(png_from_data_url(&format!("data:image/jpeg;base64,{}", enc(&png))), Err("image"));
    }

    #[test]
    fn suggested_file_names_cannot_carry_a_path() {
        assert_eq!(safe_name("Screenshot_2026-11-26_14-03-09.png"), "Screenshot_2026-11-26_14-03-09.png");
        assert_eq!(safe_name(r"..\..\evil.exe"), "evilexe.png");
        assert_eq!(safe_name("a/b:c*?.png"), "abc.png");
        assert_eq!(safe_name(""), "Screenshot.png");
        assert_eq!(safe_name(&"x".repeat(200)).len(), 84);
    }

    #[test]
    fn rgba_and_bgra_swap_red_and_blue_only() {
        assert_eq!(rgba_to_bgra(&[1, 2, 3, 4, 10, 20, 30, 40]), vec![3, 2, 1, 4, 30, 20, 10, 40]);
    }

    #[test]
    fn pinned_images_keep_room_for_the_close_button() {
        assert_eq!(pin_size(800, 600), (800, 600));
        assert_eq!(pin_size(10, 300), (48, 300));
        assert_eq!(pin_size(4, 4), (48, 48));
        assert!(is_pin("shotpin-3"));
        assert!(!is_pin("pin-3"));
        assert!(!is_pin("shot"));
        assert_eq!(pin_id("shotpin-12"), Some(12));
        assert_eq!(pin_id("shotpin-"), None);
        assert_eq!(pin_id("shotpin-x"), None);
    }

    #[test]
    fn pin_ids_are_never_reused_while_listed() {
        let p = |id| PinMeta { id, x: 0, y: 0, w: 100, h: 100 };
        assert_eq!(next_pin_id(&[]), 1);
        assert_eq!(next_pin_id(&[p(1), p(7), p(3)]), 8);
    }

    #[test]
    fn restored_pins_come_back_where_they_were_unless_off_screen() {
        let mons = [(0, 0, 1920, 1080), (1920, 0, 1280, 1024)];
        let p = |x, y| PinMeta { id: 1, x, y, w: 300, h: 200 };
        assert_eq!(pin_place(&p(500, 400), &mons), (500, 400));
        // Trên màn hình phụ.
        assert_eq!(pin_place(&p(2500, 100), &mons), (2500, 100));
        // Thò ra mép nhưng còn thấy được hơn 40 px: giữ nguyên.
        assert_eq!(pin_place(&p(-200, 500), &mons), (-200, 500));
        // Màn hình phụ đã rút: ảnh nằm ngoài mọi màn hình → về góc màn đầu.
        assert_eq!(pin_place(&p(2500, 100), &mons[..1]), (40, 40));
        // Chỉ còn thấy một mẩu dưới 40 px cũng coi là mất.
        assert_eq!(pin_place(&p(1900, 1060), &mons[..1]), (40, 40));
        // Không đọc được màn hình nào: đừng dời lung tung.
        assert_eq!(pin_place(&p(9000, 9000), &[]), (9000, 9000));
    }

    #[test]
    fn pin_list_round_trips_through_json() {
        let pins = vec![PinMeta { id: 2, x: -100, y: 50, w: 640, h: 360 }];
        let json = serde_json::to_string(&pins).unwrap();
        assert_eq!(serde_json::from_str::<Vec<PinMeta>>(&json).unwrap(), pins);
        // File hỏng thì coi như chưa ghim gì (with_pins dùng unwrap_or_default).
        assert!(serde_json::from_str::<Vec<PinMeta>>("{oops").is_err());
    }

    /// Đọc chữ thật từ một file PNG bằng OCR của Windows (cần gói OCR đúng ngôn ngữ):
    /// đặt `DC_OCR_PNG` = đường dẫn ảnh, `DC_OCR_EXPECT` = chữ phải thấy, rồi
    /// `cargo test live_ocr -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_ocr_reads_text_from_a_png() {
        let path = std::env::var("DC_OCR_PNG").expect("đặt DC_OCR_PNG");
        let expect = std::env::var("DC_OCR_EXPECT").expect("đặt DC_OCR_EXPECT");
        let read = read_text(&std::fs::read(path).unwrap(), "").unwrap();
        println!("OCR: {read:?}");
        let text = read.text;
        assert!(text.contains(&expect), "{text:?} không chứa {expect:?}");
    }

    /// Chụp thật màn hình chính (cần phiên desktop): `cargo test shot -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_capture_fills_a_bmp_of_the_right_size() {
        let bmp = capture(0, 0, 200, 100).unwrap();
        assert_eq!(bmp.len(), 54 + 200 * 100 * 3);
        // Màn hình thật hiếm khi đen tuyệt đối cả vùng 200×100.
        assert!(bmp[54..].iter().any(|&b| b != 0));
    }
}
