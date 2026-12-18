// Đọc đoạn đang tô khối trong Windows Terminal và cửa sổ console (conhost: PowerShell,
// cmd… mở kiểu cũ) qua UI Automation, không gửi phím nào.
//
// Vì sao không gửi phím chép như app thường: cả hai terminal này bỏ vùng tô khối ngay khi
// nhận phím chép, còn bông hoa thì trả lại clipboard cũ sau khi đọc, nên người dùng mất
// luôn cả vùng tô lẫn chữ vừa chép, không còn cách nào chép đoạn đó. Thêm nữa, Ctrl+C lúc
// không có vùng tô (kéo thanh cuộn, kéo cửa sổ) là ngắt lệnh đang chạy. UI Automation chỉ
// đọc (trình đọc màn hình cũng đọc đúng chỗ này): vùng tô vẫn còn, clipboard không bị đụng.

/// Lớp cửa sổ đọc được vùng chọn qua UI Automation: Windows Terminal, console (conhost).
/// Cửa sổ console báo tên exe là chương trình đang chạy trong nó (cmd.exe, powershell.exe,
/// python.exe…), nên nhận theo lớp cửa sổ chứ không theo tên exe.
pub fn is_uia_terminal_class(class: &str) -> bool {
    matches!(class, "CASCADIA_HOSTING_WINDOW_CLASS" | "ConsoleWindowClass")
}

/// Chữ đọc từ vùng chọn của terminal, dọn như phím chép của chính terminal: mỗi dòng bỏ
/// khoảng trắng cuối (bộ đệm console đệm dấu cách tới hết bề ngang), bỏ dòng trống ở
/// cuối, xuống dòng kiểu "\n". Vùng chọn nhiều đoạn (tô khối chữ nhật) nối bằng "\n".
#[cfg_attr(not(windows), allow(dead_code))]
pub fn tidy_terminal_text(parts: &[String]) -> String {
    let joined = parts.join("\n");
    let lines: Vec<&str> = joined.split('\n').map(|l| l.trim_end_matches([' ', '\t', '\r'])).collect();
    lines.join("\n").trim_end_matches('\n').to_string()
}

/// Đoạn đang tô khối trong cửa sổ terminal `hwnd` (đang focus). None khi không có vùng tô
/// hoặc không hỏi được (vd terminal chạy quyền admin: Windows có thể chặn app thường đọc vào).
/// Gọi trên luồng đã khởi tạo COM (worker của selection.rs).
#[cfg(windows)]
pub fn selected_text(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{TreeScope_Descendants, UIA_IsTextPatternAvailablePropertyId};

    /// Số ô chữ tối đa xét trong một cửa sổ (Windows Terminal: tên tab + mỗi khung một ô).
    const MAX_ELEMENTS: i32 = 50;

    let uia = client()?;
    // SAFETY: COM đã khởi tạo trên luồng này; interface windows-rs tự Release khi hết phạm vi.
    unsafe {
        // Windows Terminal: ô đang focus là khung vừa bôi đen (đúng khung khi chia đôi).
        if let Some(text) = focused_in(&uia, hwnd).and_then(|el| element_selection(&el)) {
            return Some(text);
        }
        // Console (ô "Text Area"), hoặc focus không nằm trên ô chữ: ô đầu tiên có vùng tô.
        let cond = uia
            .CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &VARIANT::from(true))
            .ok()?;
        let root = uia.ElementFromHandle(HWND(hwnd as *mut core::ffi::c_void)).ok()?;
        let all = root.FindAll(TreeScope_Descendants, &cond).ok()?;
        let n = all.Length().ok()?.min(MAX_ELEMENTS);
        (0..n).find_map(|i| all.GetElement(i).ok().and_then(|el| element_selection(&el)))
    }
}

/// Ô đang focus, nếu nó thuộc tiến trình của cửa sổ `hwnd` (focus có thể vừa chuyển đi).
#[cfg(windows)]
unsafe fn focused_in(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    hwnd: isize,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd as windows_sys::Win32::Foundation::HWND, &mut pid);
    let el = uia.GetFocusedElement().ok()?;
    (pid != 0 && el.CurrentProcessId().ok() == Some(pid as i32)).then_some(el)
}

/// Vùng tô của một ô chữ, đã dọn (tidy_terminal_text). None khi ô không có vùng tô.
#[cfg(windows)]
unsafe fn element_selection(el: &windows::Win32::UI::Accessibility::IUIAutomationElement) -> Option<String> {
    use windows::Win32::UI::Accessibility::{IUIAutomationTextPattern, UIA_TextPatternId};

    /// Giới hạn chữ đọc về (cả bộ đệm terminal có thể rất dài) và số đoạn của vùng tô.
    const MAX_CHARS: i32 = 200_000;
    const MAX_RANGES: i32 = 500;

    let pattern: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
    let ranges = pattern.GetSelection().ok()?;
    let n = ranges.Length().ok()?.min(MAX_RANGES);
    let mut parts = Vec::new();
    for i in 0..n {
        parts.push(ranges.GetElement(i).ok()?.GetText(MAX_CHARS).ok()?.to_string());
    }
    let text = tidy_terminal_text(&parts);
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(windows)]
thread_local! {
    /// Một client UI Automation cho mỗi luồng gọi (chỉ worker của selection.rs), tạo lần
    /// đầu cần đến; tạo hỏng thì lần sau thử lại.
    static CLIENT: std::cell::RefCell<Option<windows::Win32::UI::Accessibility::IUIAutomation>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
fn client() -> Option<windows::Win32::UI::Accessibility::IUIAutomation> {
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomation2};

    CLIENT.with(|c| {
        if let Some(uia) = c.borrow().as_ref() {
            return Some(uia.clone());
        }
        // SAFETY: COM đã khởi tạo trên luồng này.
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        // Terminal treo thì bỏ sau 1 giây thay vì giữ worker 20 giây (mặc định).
        if let Ok(u2) = uia.cast::<IUIAutomation2>() {
            // SAFETY: chỉ đặt thời gian chờ của client này.
            let _ = unsafe { u2.SetTransactionTimeout(1000) };
        }
        *c.borrow_mut() = Some(uia.clone());
        Some(uia)
    })
}

#[cfg(not(windows))]
pub fn selected_text(_hwnd: isize) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_terminal_and_console_windows_are_read_this_way() {
        assert!(is_uia_terminal_class("CASCADIA_HOSTING_WINDOW_CLASS"));
        assert!(is_uia_terminal_class("ConsoleWindowClass"));
        // Trình duyệt / VS Code / Electron: hỏi UI Automation làm Chromium bật chế độ trợ năng.
        assert!(!is_uia_terminal_class("Chrome_WidgetWin_1"));
        assert!(!is_uia_terminal_class("PuTTY"));
        assert!(!is_uia_terminal_class(""));
    }

    #[test]
    fn terminal_text_is_tidied_like_the_terminal_copy_key() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // Console đệm dấu cách tới hết bề ngang, xuống dòng CRLF.
        assert_eq!(tidy_terminal_text(&s(&["PS C:\\> git status      \r\nOn branch main    \r\n"])), "PS C:\\> git status\nOn branch main");
        // Tô khối chữ nhật: mỗi dòng một đoạn.
        assert_eq!(tidy_terminal_text(&s(&["abc  ", "def\t"])), "abc\ndef");
        // Dòng trống ở giữa giữ nguyên, khoảng trắng đầu dòng (thụt lề) giữ nguyên.
        assert_eq!(tidy_terminal_text(&s(&["  a\r\n\r\n  b"])), "  a\n\n  b");
        assert_eq!(tidy_terminal_text(&s(&["xin chào"])), "xin chào");
        assert_eq!(tidy_terminal_text(&s(&["   \r\n  "])), "");
        assert_eq!(tidy_terminal_text(&[]), "");
    }
}
