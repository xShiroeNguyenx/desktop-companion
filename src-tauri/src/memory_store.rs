// Trí nhớ dài hạn, phần chạm vào app: file mã hoá, prompt, câu báo dưới câu trả lời, thẻ
// hỏi một lần, danh sách trong Cài đặt. Luật nhận / gộp / chọn ở memory.rs (PLAN.md 22).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::lines::{self, Key};
use crate::memory::{self, Memory, Refuse, Saved};
use crate::persona::{self, Lang};
use crate::sealed::{self, Load};
use crate::{reminders, store, taskref};

const FILE: &str = "memory.bin";
const KIND: &str = "memory";
/// Két từ chối thì bao lâu mới hỏi lại: macOS có thể bật hộp xin phép mỗi lần hỏi.
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Hỏi "em nhớ nhé?" sau câu trả lời đầu bao lâu, để người dùng đọc xong đã.
const OFFER_DELAY: Duration = Duration::from_secs(4);
const DAY_MS: i64 = reminders::DAY_MS;

struct Inner {
    /// None = chưa đọc được file.
    list: Option<Vec<Memory>>,
    failed_at: Option<Instant>,
    /// Bản cũ không mở được, đã cất sang bên trong phiên này.
    broken: bool,
}

static STATE: Mutex<Inner> = Mutex::new(Inner { list: None, failed_at: None, broken: false });

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn pet(app: &AppHandle, payload: Value) {
    let _ = app.emit_to("main", "pet-message", payload);
}

/// Báo trang Cài đặt vẽ lại danh sách + nút bật.
fn changed(app: &AppHandle) {
    let _ = app.emit_to("settings", "memory-changed", ());
}

/// Đọc file nếu chưa đọc. Err = chưa đọc được, và không được phép ghi đè.
fn ensure(app: &AppHandle, st: &mut Inner, force: bool) -> Result<(), String> {
    if st.list.is_some() {
        return Ok(());
    }
    if !force && st.failed_at.is_some_and(|t| t.elapsed() < RETRY) {
        return Err("locked".into());
    }
    let path = store::config_file(app, FILE).ok_or("no config dir")?;
    st.list = match sealed::load(&path, KIND) {
        Load::Missing => Some(Vec::new()),
        Load::Data(raw) => match serde_json::from_slice(&raw) {
            Ok(list) => Some(list),
            // Mở khoá được mà nội dung lạ: bản app mới hơn ghi. Đừng ghi đè.
            Err(e) => {
                eprintln!("[memory] nội dung lạ: {e}");
                None
            }
        },
        Load::Locked(e) => {
            eprintln!("[memory] chưa mở được: {e}");
            None
        }
        Load::Broken => {
            eprintln!("[memory] file cũ không mở được, đã cất sang bên");
            st.broken = true;
            Some(Vec::new())
        }
    };
    st.failed_at = if st.list.is_none() { Some(Instant::now()) } else { None };
    st.list.as_ref().map(|_| ()).ok_or_else(|| "locked".into())
}

/// Sửa danh sách rồi ghi đĩa. Ghi lỗi thì danh sách trong RAM giữ như cũ, để không bao giờ
/// nói "em nhớ rồi" về điều sẽ mất khi tắt app.
fn update<R>(app: &AppHandle, f: impl FnOnce(&mut Vec<Memory>) -> R) -> Result<R, String> {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    ensure(app, &mut st, false)?;
    let Some(old) = st.list.as_ref() else { return Err("locked".into()) };
    let mut next = old.clone();
    let out = f(&mut next);
    if next != *old {
        let path = store::config_file(app, FILE).ok_or("no config dir")?;
        let raw = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        sealed::save(&path, KIND, &raw)?;
        st.list = Some(next);
    }
    Ok(out)
}

// ─── Chat ────────────────────────────────────────────────────────────────────

/// Phần nối vào system prompt của một lượt chat. `may_write` = lượt này được ghi nhớ
/// (không kèm đoạn bôi đen).
pub fn context(app: &AppHandle, query: &str, may_write: bool) -> String {
    if !store::load_settings(app).memory_on {
        return String::new();
    }
    let now = now_ms();
    let block = update(app, |list| {
        let picked = memory::pick(list, query);
        let text = memory::block(list, &picked);
        for (i, hit) in picked {
            // Ghi theo ngày là đủ để biết điều nào còn dùng, khỏi ghi đĩa mỗi lượt.
            if hit && now / DAY_MS != list[i].last_used / DAY_MS {
                list[i].last_used = now;
            }
        }
        text
    });
    let block = block.unwrap_or_else(|e| {
        eprintln!("[memory] lượt này không kèm trí nhớ: {e}");
        String::new()
    });
    if may_write { format!("{}{block}", memory::rules()) } else { block }
}

fn show_date(on: &str, lang: Lang) -> String {
    match (lang, &on.split('-').collect::<Vec<_>>()[..]) {
        (Lang::Vi, [y, m, d]) => format!("{d}/{m}/{y}"),
        _ => on.to_string(),
    }
}

/// Thẻ model chèn trong câu trả lời → sửa trí nhớ, trả các dòng báo kết quả thật.
/// Quên trước, nhớ sau: model hay đổi một điều bằng cặp forget + remember.
pub fn from_chat(app: &AppHandle, remember: Vec<String>, forget: Vec<String>, may_write: bool) -> String {
    let s = store::load_settings(app);
    if !s.memory_on || !may_write || (remember.is_empty() && forget.is_empty()) {
        return String::new();
    }
    let a = persona::address(&s);
    let mut notes = Vec::new();
    for q in forget.iter().take(memory::MAX_PER_REPLY) {
        let done = update(app, |list| match memory::find(list, q) {
            taskref::Match::One(i) => Some(list.remove(i).text),
            _ => None,
        });
        notes.push(match done {
            Ok(Some(text)) => lines::line(Key::MemoryForgot, &a, &[("what", text.as_str())]),
            Ok(None) => lines::line(Key::MemoryNotFound, &a, &[]),
            Err(_) => lines::line(Key::MemoryFailed, &a, &[]),
        });
    }
    for body in remember.iter().take(memory::MAX_PER_REPLY) {
        let (text, on) = memory::parse_tag(body);
        match update(app, |list| memory::add(list, &text, &on, now_ms())) {
            Ok(Ok(Saved::Same)) | Ok(Err(Refuse::Empty)) => {}
            Ok(Ok(Saved::Added(_) | Saved::Replaced(_))) if on.is_empty() => {
                notes.push(lines::line(Key::MemorySaved, &a, &[("what", text.as_str())]));
            }
            Ok(Ok(Saved::Added(_) | Saved::Replaced(_))) => {
                let date = show_date(&on, a.lang);
                notes.push(lines::line(Key::MemorySavedOn, &a, &[("what", text.as_str()), ("date", date.as_str())]));
            }
            Ok(Err(Refuse::Secret)) => notes.push(lines::line(Key::MemorySecret, &a, &[])),
            Err(e) => {
                eprintln!("[memory] chưa lưu được: {e}");
                notes.push(lines::line(Key::MemoryFailed, &a, &[]));
            }
        }
    }
    // Ba điều cùng hỏng vì một lý do thì nói một lần.
    notes.dedup();
    changed(app);
    notes.join("\n")
}

// ─── Hỏi một lần ─────────────────────────────────────────────────────────────

/// Sau một câu trả lời: chưa từng hỏi thì xin phép nhớ. Thẻ hiện được rồi trang pet mới
/// báo `memory:asked`; đang có thẻ khác che thì lượt chat sau hỏi lại.
pub fn offer(app: &AppHandle) {
    let s = store::load_settings(app);
    if s.memory_on || s.memory_asked {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(OFFER_DELAY);
        // Thẻ phải bấm được, và đừng chen vào lượt đang trả lời.
        if crate::user_click_through(&app) || crate::windows::pet_is_docked() || crate::chat::is_replying(&app) {
            return;
        }
        let s = store::load_settings(&app);
        if s.memory_on || s.memory_asked {
            return;
        }
        let a = persona::address(&s);
        pet(
            &app,
            json!({ "command": "memory:ask", "lang": a.lang.code(), "text": lines::line(Key::MemoryAsk, &a, &[]) }),
        );
    });
}

/// Lệnh từ thẻ trên pet: `memory:asked` (đã hiện), `memory:yes`, `memory:no`.
pub fn handle(app: &AppHandle, cmd: &str) {
    let mut s = store::load_settings(app);
    s.memory_asked = true;
    if cmd == "memory:yes" {
        s.memory_on = true;
    }
    if let Err(e) = store::save_settings(app, &s) {
        eprintln!("[memory] lưu lựa chọn lỗi: {e}");
        return;
    }
    let key = match cmd {
        "memory:yes" => Key::MemoryOn,
        "memory:no" => Key::MemoryOff,
        _ => return,
    };
    changed(app);
    let text = lines::line(key, &persona::address(&s), &[]);
    pet(app, json!({ "command": "showMessage", "text": text }));
    crate::tts::say(app, &text);
}

// ─── Cài đặt ─────────────────────────────────────────────────────────────────

/// (danh sách mới nhất trước, mã lỗi: "" | "locked" | "broken"). Mở Cài đặt là hỏi lại két.
pub fn list(app: &AppHandle) -> (Vec<Memory>, &'static str) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if ensure(app, &mut st, true).is_err() {
        return (Vec::new(), "locked");
    }
    let mut out = st.list.clone().unwrap_or_default();
    out.sort_by_key(|m| (std::cmp::Reverse(m.pinned), std::cmp::Reverse(m.created)));
    (out, if st.broken { "broken" } else { "" })
}

/// Lỗi trả về là mã `settings.mem.err.<mã>`.
pub fn edit(app: &AppHandle, id: u64, text: Option<String>, pinned: Option<bool>) -> Result<(), String> {
    update(app, |list| {
        let pins = list.iter().filter(|m| m.pinned && m.id != id).count();
        let m = list.iter_mut().find(|m| m.id == id).ok_or("gone")?;
        if let Some(raw) = text {
            let clean = memory::clean_text(&raw);
            if clean.is_empty() {
                return Err(Refuse::Empty.code());
            }
            if memory::looks_secret(&clean) {
                return Err(Refuse::Secret.code());
            }
            m.text = clean;
        }
        if let Some(on) = pinned {
            if on && pins >= memory::MAX_PINNED {
                return Err("pins");
            }
            m.pinned = on;
        }
        Ok(())
    })
    .map_err(|_| "save".to_string())?
    .map_err(str::to_string)
}

pub fn delete(app: &AppHandle, id: u64) -> Result<(), String> {
    update(app, |list| list.retain(|m| m.id != id)).map_err(|_| "save".to_string())
}

/// Xoá hết, kể cả khi không mở được file (két khoá, bản hỏng đã cất).
pub fn clear(app: &AppHandle) -> Result<(), String> {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let path = store::config_file(app, FILE).ok_or("save")?;
    sealed::remove(&path).map_err(|e| {
        eprintln!("[memory] xoá lỗi: {e}");
        "save".to_string()
    })?;
    *st = Inner { list: Some(Vec::new()), failed_at: None, broken: false };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_the_local_way() {
        assert_eq!(show_date("2027-01-08", Lang::Vi), "08/01/2027");
        assert_eq!(show_date("2027-01-08", Lang::Ja), "2027-01-08");
        assert_eq!(show_date("", Lang::Vi), "");
    }
}
