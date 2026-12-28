// Clipboard ở mức hệ điều hành: giữ / trả nội dung cũ quanh các thao tác chép tạm của app,
// đánh dấu các lần chép tạm đó để lịch sử clipboard (clips.rs) bỏ qua, và mã hoá DPAPI.
//
// Bông hoa 🌸 và nút "thay đoạn đang chọn" mượn clipboard rồi trả lại. Mỗi lần mượn nằm
// trong một `Borrow`: khoảng số thứ tự clipboard (GetClipboardSequenceNumber) từ lúc mượn
// tới lúc trả được ghi lại, bộ nghe thấy số trong khoảng đó thì biết là của app. Không so
// theo nội dung, vì người dùng có thể tự chép đúng đoạn vừa bôi đen.

use std::collections::VecDeque;
use std::sync::Mutex;

// ─── Mượn clipboard ──────────────────────────────────────────────────────────

struct Borrows {
    active: u32,
    start: u32,
    ranges: VecDeque<(u32, u32)>,
}

static BORROWS: Mutex<Borrows> = Mutex::new(Borrows { active: 0, start: 0, ranges: VecDeque::new() });

impl Borrows {
    fn begin(&mut self, seq: u32) {
        if self.active == 0 {
            self.start = seq;
        }
        self.active += 1;
    }
    fn end(&mut self, seq: u32) {
        self.active = self.active.saturating_sub(1);
        if self.active == 0 && seq != self.start {
            self.ranges.push_back((self.start.wrapping_add(1), seq));
            if self.ranges.len() > 32 {
                self.ranges.pop_front();
            }
        }
    }
    fn covers(&self, seq: u32) -> bool {
        // Hiệu có quấn vòng: số thứ tự là u32 tăng mãi.
        self.ranges.iter().any(|&(a, b)| seq.wrapping_sub(a) <= b.wrapping_sub(a))
    }
}

/// App đang mượn clipboard; thả biến này ra là trả xong.
pub struct Borrow(());

pub fn borrow() -> Borrow {
    let mut b = BORROWS.lock().unwrap_or_else(|e| e.into_inner());
    b.begin(seq());
    Borrow(())
}

impl Drop for Borrow {
    fn drop(&mut self) {
        let mut b = BORROWS.lock().unwrap_or_else(|e| e.into_inner());
        b.end(seq());
    }
}

/// App đang mượn dở.
pub fn borrowed() -> bool {
    BORROWS.lock().map(|b| b.active > 0).unwrap_or(false)
}

/// Nội dung số `seq` là do app chép tạm, không phải người dùng.
pub fn is_ours(seq: u32) -> bool {
    BORROWS.lock().map(|b| b.covers(seq)).unwrap_or(false)
}

// ─── Giữ lại và trả nội dung cũ ──────────────────────────────────────────────

/// Nội dung clipboard trước khi mượn.
pub enum Saved {
    /// Trống.
    Nothing,
    /// Chữ; `private` = có dấu "không lưu" (trình quản lý mật khẩu), trả lại phải giữ dấu.
    Text { text: String, private: bool },
    /// Ảnh, file từ Explorer…: các định dạng thô.
    #[cfg_attr(not(windows), allow(dead_code))]
    Raw(Vec<(u32, Vec<u8>)>),
    /// Có nội dung nhưng app không giữ lại được: mượn là làm mất.
    #[cfg_attr(not(windows), allow(dead_code))]
    Unsavable,
}

impl Saved {
    pub fn text(&self) -> Option<&str> {
        match self {
            Saved::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Trả lại clipboard. Trống / không giữ được thì để nguyên.
    pub fn restore(&self) {
        match self {
            Saved::Text { text, private } => write_text(text, *private),
            #[cfg(windows)]
            Saved::Raw(items) => win::write_raw(items),
            _ => {}
        }
    }
}

fn write_text(text: &str, private: bool) {
    let Ok(mut cb) = arboard::Clipboard::new() else { return };
    let set = cb.set();
    #[cfg(windows)]
    let set = {
        use arboard::SetExtWindows;
        if private { set.exclude_from_monitoring().exclude_from_cloud().exclude_from_history() } else { set }
    };
    #[cfg(not(windows))]
    let _ = private;
    let _ = set.text(text.to_string());
}

#[cfg(not(windows))]
pub fn save() -> Saved {
    match arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) {
        Some(text) => Saved::Text { text, private: false },
        None => Saved::Nothing,
    }
}

/// Số thứ tự clipboard: tăng mỗi lần nội dung đổi. Ngoài Windows luôn 0.
#[cfg(not(windows))]
pub fn seq() -> u32 {
    0
}

#[cfg(windows)]
pub use win::{protect, read, save, seq, unprotect, Content};

#[cfg(windows)]
mod win {
    use super::Saved;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{GlobalFree, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

    const CF_DIB: u32 = 8;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const CF_DIBV5: u32 = 17;
    /// Nặng hơn mức này thì không chép ra chép vào mỗi lần bôi đen.
    const RAW_MAX: usize = 128 * 1024 * 1024;

    pub fn seq() -> u32 {
        // SAFETY: không có đối số.
        unsafe { GetClipboardSequenceNumber() }
    }

    /// Clipboard đang mở; tự đóng khi ra khỏi phạm vi.
    struct Open;

    impl Open {
        /// App khác có thể đang giữ: thử lại trong khoảng 200 ms.
        fn new() -> Option<Open> {
            for _ in 0..20 {
                // SAFETY: mở không gắn cửa sổ; đóng ở Drop.
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Some(Open);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            None
        }

        fn has(&self, fmt: u32) -> bool {
            // SAFETY: chỉ hỏi.
            unsafe { IsClipboardFormatAvailable(fmt) != 0 }
        }

        /// Chép dữ liệu một định dạng ra. Chỉ dùng cho định dạng nằm trong vùng nhớ HGLOBAL.
        fn bytes(&self, fmt: u32, max: usize) -> Option<Vec<u8>> {
            // SAFETY: handle thuộc về clipboard và còn sống khi clipboard đang mở; chỉ đọc
            // đúng GlobalSize byte giữa Lock và Unlock.
            unsafe {
                let h = GetClipboardData(fmt);
                if h.is_null() {
                    return None;
                }
                let n = GlobalSize(h);
                if n == 0 || n > max {
                    return None;
                }
                let p = GlobalLock(h) as *const u8;
                if p.is_null() {
                    return None;
                }
                let v = std::slice::from_raw_parts(p, n).to_vec();
                GlobalUnlock(h);
                Some(v)
            }
        }

        fn text(&self) -> Option<String> {
            let raw = self.bytes(CF_UNICODETEXT, usize::MAX)?;
            let wide: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&c| c != 0).collect();
            Some(String::from_utf16_lossy(&wide))
        }

        /// Có dấu "đừng lưu" của trình quản lý mật khẩu không.
        fn private(&self) -> bool {
            if marks().iter().any(|&f| self.has(f)) {
                return true;
            }
            // Có mặt mà không đọc được thì coi như "không lưu".
            let hist = format("CanIncludeInClipboardHistory");
            self.has(hist) && !self.bytes(hist, 64).is_some_and(|b| b.iter().take(4).any(|&x| x != 0))
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: chỉ dựng được khi OpenClipboard thành công.
            unsafe { CloseClipboard() };
        }
    }

    fn format(name: &str) -> u32 {
        let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: chuỗi kết thúc bằng 0. Đăng ký lại cùng tên trả về cùng số.
        unsafe { RegisterClipboardFormatW(w.as_ptr()) }
    }

    fn marks() -> [u32; 2] {
        [format("ExcludeClipboardContentFromMonitorProcessing"), format("Clipboard Viewer Ignore")]
    }

    pub fn save() -> Saved {
        let Some(cb) = Open::new() else { return Saved::Unsavable };
        if cb.has(CF_UNICODETEXT) {
            return match cb.text() {
                Some(text) => Saved::Text { text, private: cb.private() },
                None => Saved::Unsavable,
            };
        }
        // SAFETY: clipboard đang mở.
        let all: Vec<u32> = std::iter::successors(Some(unsafe { EnumClipboardFormats(0) }), |&f| Some(unsafe { EnumClipboardFormats(f) }))
            .take_while(|&f| f != 0)
            .collect();
        if all.is_empty() {
            return Saved::Nothing;
        }
        let mut keep = vec![CF_HDROP, format("Preferred DropEffect"), format("PNG"), format("HTML Format"), format("CanIncludeInClipboardHistory")];
        keep.extend(marks());
        // DIB và DIBV5 tự sinh lẫn nhau: chỉ giữ cái app nguồn thật sự đặt (đứng trước).
        keep.extend(all.iter().find(|f| [CF_DIB, CF_DIBV5].contains(f)));
        let mut left = RAW_MAX;
        let mut items = Vec::new();
        for f in all.into_iter().filter(|f| keep.contains(f)) {
            match cb.bytes(f, left) {
                Some(b) => {
                    left -= b.len();
                    items.push((f, b));
                }
                // Một phần lớn không giữ được thì coi như không giữ được cả.
                None if [CF_HDROP, CF_DIB, CF_DIBV5].contains(&f) => return Saved::Unsavable,
                None => {}
            }
        }
        // Chỉ còn phần phụ (không ảnh, không file): trả lại cũng vô ích.
        let png = format("PNG");
        if items.iter().any(|(f, _)| [CF_HDROP, CF_DIB, CF_DIBV5, png].contains(f)) { Saved::Raw(items) } else { Saved::Unsavable }
    }

    pub fn write_raw(items: &[(u32, Vec<u8>)]) {
        let Some(_cb) = Open::new() else { return };
        // SAFETY: clipboard đang mở. SetClipboardData nhận quyền sở hữu vùng nhớ khi thành
        // công; thất bại thì tự giải phóng.
        unsafe {
            EmptyClipboard();
            for (f, b) in items {
                let h = GlobalAlloc(GMEM_MOVEABLE, b.len());
                if h.is_null() {
                    continue;
                }
                let p = GlobalLock(h) as *mut u8;
                if p.is_null() {
                    GlobalFree(h);
                    continue;
                }
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                GlobalUnlock(h);
                if SetClipboardData(*f, h).is_null() {
                    GlobalFree(h);
                }
            }
        }
    }

    /// Thứ người dùng vừa chép, theo cách lịch sử nhìn.
    pub enum Content {
        /// Có dấu "không lưu".
        Private,
        Text(String),
        /// Ảnh: đọc bằng arboard sau khi đóng clipboard.
        Image,
        /// File, trống, định dạng lạ, hoặc clipboard đang bị giữ.
        Other,
    }

    pub fn read() -> Content {
        let Some(cb) = Open::new() else { return Content::Other };
        if cb.private() {
            return Content::Private;
        }
        if cb.has(CF_UNICODETEXT) {
            return cb.text().map_or(Content::Other, Content::Text);
        }
        if cb.has(CF_HDROP) {
            return Content::Other;
        }
        if cb.has(CF_DIB) || cb.has(format("PNG")) { Content::Image } else { Content::Other }
    }

    // ─── DPAPI ───────────────────────────────────────────────────────────────

    /// Mã hoá bằng khoá của tài khoản Windows đang đăng nhập.
    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        dpapi(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        dpapi(data, false)
    }

    fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: đầu vào chỉ được đọc; đầu ra do hệ thống cấp, chép ra rồi LocalFree.
        unsafe {
            let ok = if encrypt {
                CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.pbData.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as _);
            Some(v)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn dpapi_round_trip_hides_the_text() {
            let secret = "đoạn chữ cần giấu".as_bytes();
            let enc = protect(secret).unwrap();
            assert!(!enc.windows(secret.len()).any(|w| w == secret));
            assert_eq!(unprotect(&enc).unwrap(), secret);
            assert!(unprotect(b"khong phai ban ma hoa").is_none());
        }

        /// Đụng clipboard thật (giữ rồi trả lại): `cargo test live_clipboard -- --ignored`.
        #[test]
        #[ignore]
        fn live_clipboard_keeps_images_and_private_marks() {
            use arboard::SetExtWindows;
            let before = save();
            assert!(!matches!(before, Saved::Unsavable), "clipboard đang có thứ không giữ được, bỏ qua test");
            let mut cb = arboard::Clipboard::new().unwrap();
            let px: Vec<u8> = (0..4 * 3 * 4).map(|i| if i % 4 == 3 { 255 } else { i as u8 * 5 }).collect();
            cb.set_image(arboard::ImageData { width: 4, height: 3, bytes: px.clone().into() }).unwrap();
            assert!(matches!(read(), Content::Image));

            let img = save();
            let n0 = seq();
            {
                let _b = super::super::borrow();
                cb.set_text("chép tạm").unwrap();
                img.restore();
            }
            let back = cb.get_image();
            let ours = super::super::is_ours(seq()) && !super::super::is_ours(n0);

            cb.set().exclude_from_monitoring().text("bi mat").unwrap();
            let p1 = matches!(read(), Content::Private);
            let kept = save();
            cb.set_text("khac").unwrap();
            let user = !super::super::is_ours(seq()) && matches!(read(), Content::Text(t) if t == "khac");
            kept.restore();
            let p2 = matches!(read(), Content::Private) && cb.get_text().unwrap() == "bi mat";

            before.restore();
            let back = back.expect("ảnh không còn sau khi trả lại");
            assert_eq!((back.width, back.height), (4, 3));
            assert_eq!(back.bytes.as_ref(), px.as_slice());
            assert!(ours && p1 && p2 && user, "{ours} {p1} {p2} {user}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_made_while_borrowing_are_ours() {
        let mut b = Borrows { active: 0, start: 0, ranges: VecDeque::new() };
        // Người dùng chép (10); app mượn, đổi tới 14; người dùng chép tiếp (15).
        b.begin(10);
        b.begin(12); // mượn lồng nhau: tính từ lần đầu
        b.end(13);
        assert!(b.ranges.is_empty());
        b.end(14);
        assert!(!b.covers(10) && b.covers(11) && b.covers(14) && !b.covers(15));
        // Mượn mà không đổi gì thì không có khoảng nào.
        b.begin(20);
        b.end(20);
        assert!(!b.covers(20) && b.ranges.len() == 1);
        // Quấn vòng.
        b.begin(u32::MAX - 1);
        b.end(2);
        assert!(b.covers(u32::MAX) && b.covers(0) && b.covers(2) && !b.covers(3) && !b.covers(u32::MAX - 1));
    }
}
