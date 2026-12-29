// Tauri commands invoked from the popup / tasks / settings / flower webviews.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;

use crate::{events, links, llm, naming, note_pins, notes, notify, persona, pins, reply, rewards, selection, store, tts, windows};

fn lang_name(code: &str) -> &'static str {
    match code {
        "vi" => "tiếng Việt",
        "ja" => "tiếng Nhật",
        "en" => "tiếng Anh",
        "ko" => "tiếng Hàn",
        "zh" => "tiếng Trung",
        _ => "tiếng Anh",
    }
}

pub(crate) fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

// ── Selection / flower ──────────────────────────────────────────────────────

#[tauri::command]
pub fn dc_log(msg: String) {
    eprintln!("[frontend] {msg}");
}

#[tauri::command]
pub fn get_selection(app: AppHandle) -> Option<Value> {
    let mut value = selection::last_selection_json()?;
    // `reread`: chữ này do OCR của Windows đọc từ ảnh chụp và app còn giữ ảnh đó, nên cửa sổ
    // dịch hiện được nút "đọc lại bằng AI" (shot_reread_ai).
    let seq = value.get("seq").and_then(|s| s.as_u64()).unwrap_or(0);
    let can = value.get("source").and_then(|s| s.as_str()) == Some("ocr")
        && crate::shot::reread_png(seq).is_some()
        && shot_ai_mode(app) != "never";
    value["reread"] = Value::Bool(can);
    Some(value)
}

#[tauri::command]
pub fn flower_clicked(app: AppHandle) {
    windows::flower_action(&app, "menu");
}

// mode = "translate" (click ngắn → dịch ngay) | "radial" (giữ → ring)
#[tauri::command]
pub fn flower_action(app: AppHandle, mode: String) {
    windows::flower_action(&app, &mode);
}

#[tauri::command]
pub fn close_flower(app: AppHandle) {
    windows::hide_flower(&app);
}

// Một mục trên ring: "translate" | "reply" | "ask" | "task" | "note" | "full".
#[tauri::command]
pub fn flower_menu_action(app: AppHandle, action: String) {
    windows::flower_menu_action(&app, &action);
}

#[tauri::command]
pub fn close_flower_menu(app: AppHandle) {
    windows::hide_flower_menu(&app);
}

// Quick-copy the captured selection back onto the clipboard (flower 📋 icon).
#[tauri::command]
pub fn copy_selection() -> Result<(), String> {
    if selection::copy_last_selection() {
        Ok(())
    } else {
        Err("Chưa có văn bản để sao chép.".to_string())
    }
}

/// Dán `text` (bản dịch) đè lên đoạn đang tô khối của lần bắt `seq`. Lỗi là mã
/// (selection::replace_selection). Cửa sổ dịch nhanh xong việc thì tự ẩn.
#[tauri::command]
pub async fn replace_selection(window: tauri::WebviewWindow, seq: u64, text: String) -> Result<(), String> {
    // Có chờ đổi focus (sleep) nên chạy ở luồng riêng, không chặn main thread.
    tauri::async_runtime::spawn_blocking(move || selection::replace_selection(seq, &text))
        .await
        .map_err(|_| "fail".to_string())?
        .map_err(str::to_string)?;
    if window.label() == "quick" {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn open_tasks(app: AppHandle) {
    windows::open_tasks(&app);
}

/// Ngôn ngữ giao diện, cũng là ngôn ngữ chữ của pet: "vi" / "ja" / "en" (app/js/i18n.js).
#[tauri::command]
pub fn ui_lang(app: AppHandle) -> &'static str {
    persona::Lang::from_code(&store::load_settings(&app).message_language).code()
}

/// Task mà thông báo vừa bấm muốn cuộn tới (windows::open_tasks_at), lấy một lần.
#[tauri::command]
pub fn tasks_take_focus() -> Option<String> {
    windows::take_focus_task()
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    windows::open_settings(&app);
}

#[tauri::command]
pub fn detect_lang(text: String) -> String {
    llm::detect_lang(&text).to_string()
}

// ── LLM features ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn llm_translate(
    app: AppHandle,
    text: String,
    context: String,
    target: String,
) -> Result<String, String> {
    let settings = store::load_settings(&app);
    let target = if target.trim().is_empty() {
        settings.translate_target.clone()
    } else {
        target
    };

    // Empty context (e.g. quick translate) falls back to the user's default
    // context configured in Settings.
    let context = if context.trim().is_empty() {
        settings.default_context.clone()
    } else {
        context
    };

    let (system, user) = translate_prompt(&text, &context, &target, None);
    llm::complete(&settings, &system, &user, 1500).await
}

/// Lời nhắc dịch. `alt` = ngôn ngữ thứ hai: đoạn đã là `target` thì mô hình dịch sang `alt`
/// và mở đầu bằng `llm::ALREADY_MARK` (cửa sổ dịch nhanh). None = luôn dịch sang `target`
/// (bảng dịch đầy đủ, người dùng tự chọn đích).
fn translate_prompt(text: &str, context: &str, target: &str, alt: Option<&str>) -> (String, String) {
    let mut system = format!(
        "Bạn là trình dịch thuật chuyên nghiệp. Dịch đoạn văn bản người dùng đưa sang {}. \
         Chỉ trả về đúng bản dịch, không giải thích, không thêm ngoặc kép bao quanh. \
         Giữ nguyên tên riêng/thuật ngữ kỹ thuật khi phù hợp. \
         Nếu người dùng cung cấp ngữ cảnh, hãy dùng nó để dịch sát nghĩa và đúng giọng điệu hơn.",
        lang_name(target)
    );
    if let Some(alt) = alt {
        system.push_str(&format!(
            "\n\nNgoại lệ: nếu đoạn văn bản ĐÃ viết bằng {t} (toàn bộ hoặc gần như toàn bộ, kể cả \
             {t} không dấu), đừng dịch sang {t} mà dịch sang {a}, và mở đầu câu trả lời bằng đúng \
             một dòng {m} rồi xuống dòng viết bản dịch. Đoạn chủ yếu là ngôn ngữ khác, chỉ lẫn vài \
             từ {t}, thì dịch sang {t} như bình thường. Ngoài trường hợp ngoại lệ, tuyệt đối không \
             viết {m}.",
            t = lang_name(target),
            a = lang_name(alt),
            m = llm::ALREADY_MARK
        ));
    }
    let user = if context.trim().is_empty() {
        format!("Văn bản cần dịch:\n{text}")
    } else {
        format!("Ngữ cảnh: {context}\n\nVăn bản cần dịch:\n{text}")
    };
    (system, user)
}

#[cfg(test)]
mod translate_prompt_tests {
    use super::*;

    #[test]
    fn only_the_quick_window_asks_for_the_already_mark() {
        let (sys, user) = translate_prompt("Xin chào", "", "vi", None);
        assert!(sys.contains("tiếng Việt") && !sys.contains(llm::ALREADY_MARK));
        assert_eq!(user, "Văn bản cần dịch:\nXin chào");
        let (sys, user) = translate_prompt("Xin chào", "email công việc", "vi", Some("ja"));
        assert!(sys.contains(llm::ALREADY_MARK) && sys.contains("tiếng Nhật"));
        assert!(user.starts_with("Ngữ cảnh: email công việc"));
    }
}

/// Dịch cho cửa sổ dịch nhanh: đích và ngữ cảnh lấy từ Cài đặt. Đoạn đã là ngôn ngữ đích
/// thì mô hình tự dịch sang ngôn ngữ thứ hai (`translate_alt`) trong cùng lượt gọi, không
/// tốn thêm lượt nào. Trả `{ text, already, lang }`: `lang` = ngôn ngữ của bản dịch;
/// `already` = đoạn gốc đã là ngôn ngữ đích.
#[tauri::command]
pub async fn llm_translate_quick(app: AppHandle, text: String) -> Result<Value, String> {
    let settings = store::load_settings(&app);
    let target = settings.translate_target.clone();
    let alt = llm::alt_target(&target, &settings.translate_alt);
    let (system, user) = translate_prompt(&text, &settings.default_context, &target, Some(alt));
    let raw = llm::complete(&settings, &system, &user, 1500).await?;
    let (already, out) = llm::split_already(&raw);
    if out.is_empty() {
        return Err("Phản hồi rỗng từ model.".to_string());
    }
    Ok(serde_json::json!({
        "text": out,
        "already": already,
        "from": target,
        "lang": if already { alt } else { target.as_str() },
    }))
}

/// 💬 Gợi ý 1–3 câu trả lời cho tin nhắn `source`, hoặc viết lại ý `idea` người dùng tự gõ thành
/// một câu trả lời (reply.rs). `image_seq` khác 0: tin nhắn nằm trong ảnh vừa chụp (`shot_reply`),
/// chữ đọc được trả về trong `message`. Lỗi là mã `popup.rpErr.<mã>`, hoặc lý do thật của nhà
/// cung cấp AI.
#[tauri::command]
pub async fn reply_suggest(
    app: AppHandle,
    source: String,
    idea: String,
    target: String,
    image_seq: u64,
) -> Result<reply::Suggestion, String> {
    let settings = store::load_settings(&app);
    let image = image_seq != 0;
    let (system, user) = reply::prompt(&reply::Ask {
        source: &source,
        image,
        idea: &idea,
        target: &target,
        explain: persona::Lang::from_code(&settings.message_language),
        context: &settings.default_context,
    });
    let raw = if image {
        // Trang không tự quyết được việc gửi ảnh đi: kiểm lại theo Cài đặt.
        if crate::ocr::ai_mode(&settings.shot_ocr_ai, crate::chat::has_key(&settings)) == "never" {
            return Err("nokey".into());
        }
        let png = crate::shot::reread_png(image_seq).ok_or_else(|| "stale".to_string())?;
        llm::complete_image(&settings, &system, &user, &png, reply::MAX_TOKENS).await?
    } else {
        if source.trim().is_empty() {
            return Err("nosource".into());
        }
        llm::complete(&settings, &system, &user, reply::MAX_TOKENS).await?
    };
    let limit = if idea.trim().is_empty() { reply::MAX_OPTIONS } else { 1 };
    let out = reply::parse(&raw, limit)?;
    if image && !out.message.is_empty() {
        // Chữ trong ảnh thành "đoạn đã chọn": tab Dịch và Lưu task dùng được, và lần gợi ý sau
        // không phải gửi lại ảnh. Người dùng đã bôi đen thứ khác thì để nguyên thứ đó.
        selection::replace_ocr_text(image_seq, out.message.clone());
        crate::shot::clear_reread();
    }
    Ok(out)
}

// ── Tasks ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn tasks_list(app: AppHandle) -> Vec<store::Task> {
    store::load_tasks(&app)
}

#[tauri::command]
pub fn tasks_add(app: AppHandle, text: String, note: String, source: String) -> Result<store::Task, String> {
    store::update_tasks(&app, |tasks| {
        // Id theo mili-giây; chat có thể thêm vài task cùng lúc nên nhích lên tới khi không trùng.
        let mut id = now_millis();
        while tasks.iter().any(|t| t.id == id.to_string()) {
            id += 1;
        }
        let task = store::Task {
            id: id.to_string(),
            text,
            note,
            source,
            done: false,
            created_at: format!("{}", now_millis()),
            done_at: String::new(),
            pinned: false,
            pin_pos: None,
            pin_top: false,
            due_at: String::new(),
            reminded: 0,
            remind_days: Vec::new(),
            early_said: Vec::new(),
        };
        tasks.insert(0, task.clone());
        task
    })
}

#[tauri::command]
pub fn tasks_set_done(app: AppHandle, id: String, done: bool) -> Result<(), String> {
    if done {
        // Lưu + gỡ tờ note ghim + pet khen (rewards.rs).
        return rewards::complete(&app, &id, rewards::Source::Panel).map(|_| ());
    }
    // Bỏ tick: xoá mốc hoàn thành để việc trở lại "chưa làm".
    store::update_tasks(&app, |tasks| {
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            t.done = false;
            t.done_at = String::new();
        }
    })
}

/// Đặt / xoá hạn chót (`due_at` millis UTC dạng chuỗi, rỗng = bỏ hạn). Đổi hạn
/// thì nhắc lại từ đầu.
#[tauri::command]
pub fn tasks_set_due(app: AppHandle, id: String, due_at: String) -> Result<(), String> {
    let due_at = due_at.trim().to_string();
    if !due_at.is_empty() && due_at.parse::<i64>().map_or(true, |v| v <= 0) {
        return Err("Hạn chót không hợp lệ.".into());
    }
    store::update_tasks(&app, |tasks| {
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            if t.due_at != due_at {
                t.due_at = due_at.clone();
                t.reminded = 0;
                t.early_said.clear();
            }
        }
    })?;
    pins::refresh(&app, &id);
    Ok(())
}

/// Đặt các mốc "nhắc trước N ngày" (lịch ghim). Đổi thì nhắc sớm lại từ đầu.
#[tauri::command]
pub fn tasks_set_remind(app: AppHandle, id: String, days: Vec<u32>) -> Result<(), String> {
    let days = crate::reminders::clean_remind_days(&days);
    store::update_tasks(&app, |tasks| {
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            if t.remind_days != days {
                t.remind_days = days.clone();
                t.early_said.clear();
            }
        }
    })
}

/// Mở link (trong nội dung / ghi chú task) bằng trình duyệt mặc định.
/// Chỉ http(s) — xem links.rs.
#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = links::safe_web_url(&url)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("Không mở được link: {e}"))
}

/// Cửa sổ Oẳn tù tì: ngôn ngữ, tên pet, điểm thân thiết hôm nay từ game.
#[tauri::command]
pub fn game_info(app: AppHandle) -> Value {
    crate::companion::game_info(&app)
}

/// Trang Mini Games: bấm "Chơi ngay" → ẩn trang, mở cửa sổ game đó.
#[tauri::command]
pub fn open_mini_game(app: AppHandle, kind: String) -> Result<(), String> {
    let open: fn(&AppHandle) = match kind.as_str() {
        "rps" => crate::windows::open_game,
        "guess" => crate::windows::open_guess,
        "mines" => crate::windows::open_mines,
        "merge" => crate::windows::open_merge,
        _ => return Err(format!("không có game '{kind}'")),
    };
    crate::windows::close_panel(&app, "arcade");
    open(&app);
    Ok(())
}

/// Cửa sổ game: hết một ván. `game` = id trò (quests::GAMES) cho nhiệm vụ.
#[tauri::command]
pub fn game_result(app: AppHandle, won: bool, game: Option<String>) {
    crate::companion::game_result(&app, won, game.as_deref());
}

/// 📋 Đổi nhiệm vụ ở ô `slot` (mỗi ngày một lần). Trả view mới của Bộ sưu tập.
#[tauri::command]
pub async fn quests_reroll(app: AppHandle, slot: usize) -> Result<Value, String> {
    let (today, _) = crate::companion::today_and_hour(now_millis() as u64 / 1000);
    let out = store::update_collection(&app, |c| {
        let out = crate::quests::reroll(&mut c.quests, today, slot)?;
        crate::collection::apply_quest_reward(c, &out);
        Ok::<_, crate::quests::RerollError>(out)
    })?
    .map_err(|e| e.code().to_string())?;
    crate::collection::quests_changed(&app, &out);
    Ok(crate::collection::view(&app))
}

/// Thẻ "Tuần này" trong bảng Công việc (stats.rs).
#[tauri::command]
pub fn stats_week(app: AppHandle) -> Value {
    let (today, _) = crate::companion::today_and_hour(now_millis() as u64 / 1000);
    let b = store::load_bond(&app);
    let streak = crate::stats::live_streak(b.streak, b.last_active_day, today);
    let full_days = store::load_collection(&app).quests.full_days;
    crate::stats::week_json(&store::load_stats(&app), today, &full_days, streak)
}

/// Nút "Gửi thử" thông báo Windows trong Cài đặt.
#[tauri::command]
pub fn notify_test(app: AppHandle) -> Result<(), String> {
    let a = persona::address(&store::load_settings(&app));
    notify::toast(&app, &crate::lines::line(crate::lines::Key::ToastTest, &a, &[]))
}

/// Đổi nội dung việc (sửa sự kiện trên lịch ghim). Rỗng thì từ chối, dài quá thì cắt.
#[tauri::command]
pub fn tasks_set_text(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let text: String = text.trim().chars().take(200).collect();
    if text.is_empty() {
        return Err("Nội dung việc không được để trống.".into());
    }
    store::update_tasks(&app, |tasks| {
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            t.text = text;
        }
    })?;
    pins::refresh(&app, &id);
    Ok(())
}

/// Sửa ghi chú của một công việc.
#[tauri::command]
pub fn tasks_set_note(app: AppHandle, id: String, note: String) -> Result<(), String> {
    store::update_tasks(&app, |tasks| {
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            t.note = note;
        }
    })?;
    pins::refresh(&app, &id);
    Ok(())
}

#[tauri::command]
pub fn tasks_delete(app: AppHandle, id: String) -> Result<(), String> {
    store::update_tasks(&app, |tasks| tasks.retain(|t| t.id != id))?;
    pins::close(&app, &id);
    Ok(())
}

// ── Ghi chú thường (notes.rs, bảng 🗒️ Ghi chú) ──────────────────────────────

#[tauri::command]
pub fn notes_list(app: AppHandle) -> Result<Vec<notes::Note>, String> {
    store::load_notes(&app)
}

#[tauri::command]
pub fn notes_add(app: AppHandle, title: String, body: String) -> Result<notes::Note, String> {
    let (title, body) = notes::clean(&title, &body)?;
    store::update_notes(&app, |list| {
        let now = now_millis();
        let note = notes::Note {
            id: notes::next_id(list, now),
            title,
            body,
            pinned: false,
            created_at: now.to_string(),
            updated_at: now.to_string(),
            ..Default::default()
        };
        list.insert(0, note.clone());
        note
    })
}

/// Sửa tiêu đề + nội dung. Không còn ghi chú đó (đã xoá ở nơi khác) thì báo lỗi.
#[tauri::command]
pub fn notes_update(app: AppHandle, id: String, title: String, body: String) -> Result<(), String> {
    let (title, body) = notes::clean(&title, &body)?;
    let found = store::update_notes(&app, |list| {
        let Some(n) = list.iter_mut().find(|n| n.id == id) else { return false };
        if n.title != title || n.body != body {
            n.title = title;
            n.body = body;
            n.updated_at = now_millis().to_string();
        }
        true
    })?;
    if !found {
        return Err("Ghi chú này không còn nữa.".into());
    }
    note_pins::refresh(&app, &id);
    Ok(())
}

#[tauri::command]
pub fn notes_set_pinned(app: AppHandle, id: String, pinned: bool) -> Result<(), String> {
    store::update_notes(&app, |list| {
        if let Some(n) = list.iter_mut().find(|n| n.id == id) {
            n.pinned = pinned;
        }
    })
}

#[tauri::command]
pub fn notes_delete(app: AppHandle, id: String) -> Result<(), String> {
    store::update_notes(&app, |list| list.retain(|n| n.id != id))?;
    note_pins::close(&app, &id);
    Ok(())
}

// Tờ giấy ghi chú trên desktop (note_pins.rs). async: ghim dựng cửa sổ mới.
#[tauri::command]
pub async fn notes_set_desk(app: AppHandle, id: String, on: bool) -> Result<(), String> {
    note_pins::set_desk(&app, &id, on)
}

/// Ghi chú của tờ giấy `id` (pin.js ở chế độ ghi chú gọi mỗi lần vẽ lại).
#[tauri::command]
pub fn note_pin_get(app: AppHandle, id: String) -> Option<notes::Note> {
    store::load_notes(&app).ok()?.into_iter().find(|n| n.id == id)
}

#[tauri::command]
pub fn note_pin_set_top(app: AppHandle, id: String, top: bool) -> Result<(), String> {
    note_pins::set_top(&app, &id, top)
}

#[tauri::command]
pub fn note_pin_resize(app: AppHandle, id: String, w: f64, h: f64) {
    note_pins::resize(&app, &id, w, h);
}

#[tauri::command]
pub fn open_notes(app: AppHandle) {
    windows::open_notes(&app);
}

// ── Sự kiện lịch (events.rs, lịch ghim) ─────────────────────────────────────

#[tauri::command]
pub fn events_list(app: AppHandle) -> Result<Vec<events::CalEvent>, String> {
    store::load_events(&app)
}

#[tauri::command]
pub fn events_add(
    app: AppHandle,
    title: String,
    date: String,
    time: String,
    repeat: String,
    remind_days: Vec<u32>,
) -> Result<events::CalEvent, String> {
    let input = events::clean(&title, &date, &time, &repeat, &remind_days)?;
    store::update_events(&app, |list| {
        let now = now_millis();
        let ev = events::CalEvent {
            id: events::next_id(list, now),
            title: input.title,
            date: input.date,
            time: input.time,
            repeat: input.repeat,
            remind_days: input.remind_days,
            created_at: now.to_string(),
            ..Default::default()
        };
        list.push(ev.clone());
        ev
    })
}

/// Sửa sự kiện. Đổi ngày / giờ / kiểu lặp / mốc nhắc thì nhắc lại từ đầu.
#[tauri::command]
pub fn events_update(
    app: AppHandle,
    id: String,
    title: String,
    date: String,
    time: String,
    repeat: String,
    remind_days: Vec<u32>,
) -> Result<(), String> {
    let input = events::clean(&title, &date, &time, &repeat, &remind_days)?;
    let found = store::update_events(&app, |list| {
        let Some(e) = list.iter_mut().find(|e| e.id == id) else { return false };
        let reset = e.date != input.date
            || e.time != input.time
            || e.repeat != input.repeat
            || e.remind_days != input.remind_days;
        e.title = input.title;
        if reset {
            e.date = input.date;
            e.time = input.time;
            e.repeat = input.repeat;
            e.remind_days = input.remind_days;
            e.occ_day = 0;
            e.reminded = 0;
            e.early_said.clear();
        }
        true
    })?;
    if found { Ok(()) } else { Err("Sự kiện này không còn nữa.".into()) }
}

/// Bảng Ghi chú → tab Sự kiện: mở lịch ghim tại ngày của sự kiện.
#[tauri::command]
pub async fn calendar_open_day(app: AppHandle, date: String) -> Result<(), String> {
    crate::calendar_pin::open_day(&app, &date)
}

#[tauri::command]
pub fn calendar_take_goto() -> Option<String> {
    crate::calendar_pin::take_goto()
}

#[tauri::command]
pub fn events_delete(app: AppHandle, id: String) -> Result<(), String> {
    store::update_events(&app, |list| list.retain(|e| e.id != id))
}

// ── Tờ note ghim trên desktop (pins.rs) ─────────────────────────────────────
// async: ghim mở cửa sổ mới, mà dựng cửa sổ trong command đồng bộ có thể treo
// WebView2 trên Windows. pins.rs tự chuyển việc dựng sang main thread.

#[tauri::command]
pub async fn tasks_set_pinned(app: AppHandle, id: String, pinned: bool) -> Result<(), String> {
    pins::set_pinned(&app, &id, pinned)
}

/// Task của tờ note `id` (pin.js gọi mỗi lần vẽ lại).
#[tauri::command]
pub fn pin_get(app: AppHandle, id: String) -> Option<store::Task> {
    store::load_tasks(&app).into_iter().find(|t| t.id == id)
}

#[tauri::command]
pub async fn pin_done(app: AppHandle, id: String) -> Result<(), String> {
    pins::mark_done(&app, &id)
}

#[tauri::command]
pub fn pin_set_top(app: AppHandle, id: String, top: bool) -> Result<(), String> {
    pins::set_top(&app, &id, top)
}

#[tauri::command]
pub fn pin_resize(app: AppHandle, id: String, w: f64, h: f64) {
    pins::resize(&app, &id, w, h);
}

/// Ảnh mặt nhân vật cho đầu cây ghim, dạng data URL. Rỗng = chưa chụp, tờ note
/// dùng ảnh mặc định.
#[tauri::command]
pub fn pin_avatar(app: AppHandle) -> String {
    use base64::Engine;
    store::load_pin_avatar(&app)
        .map(|png| {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            )
        })
        .unwrap_or_default()
}

// ── Settings / autostart ────────────────────────────────────────────────────

// Nút ↻ tải danh sách model: ô key để trống thì dùng key đã lưu (UI không có nó).
#[tauri::command]
pub async fn gemini_models(app: AppHandle, api_key: String) -> Result<Vec<(String, String)>, String> {
    let key = if api_key.trim().is_empty() { store::load_settings(&app).gemini_key } else { api_key };
    llm::gemini_list_models(&key).await
}

#[tauri::command]
pub async fn anthropic_models(app: AppHandle, api_key: String) -> Result<Vec<(String, String)>, String> {
    let key = if api_key.trim().is_empty() { store::load_settings(&app).api_key } else { api_key };
    llm::anthropic_list_models(&key).await
}

// Scan a user-chosen folder for a *.model3.json and register it as a custom
// Live2D model. Looks in the folder itself and one level of subfolders.
#[tauri::command]
pub fn add_model_folder(app: AppHandle, dir: String) -> Result<store::CustomModel, String> {
    use std::path::Path;

    fn find_entry(d: &Path) -> Option<(String, String)> {
        // (dir, entry filename) of the first *.model3.json found
        let rd = std::fs::read_dir(d).ok()?;
        let mut subdirs = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name.to_ascii_lowercase().ends_with(".model3.json") {
                        return Some((d.to_string_lossy().to_string(), name.to_string()));
                    }
                }
            } else if p.is_dir() {
                subdirs.push(p);
            }
        }
        for sd in subdirs {
            if let Ok(rd) = std::fs::read_dir(&sd) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_file() {
                        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                            if name.to_ascii_lowercase().ends_with(".model3.json") {
                                return Some((sd.to_string_lossy().to_string(), name.to_string()));
                            }
                        }
                    }
                }
            }
        }
        None
    }

    let base = Path::new(&dir);
    if !base.is_dir() {
        return Err("Thư mục không hợp lệ.".to_string());
    }
    let (model_dir, entry) =
        find_entry(base).ok_or("Không tìm thấy file *.model3.json trong thư mục này.")?;

    let name = Path::new(&model_dir)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Model")
        .to_string();

    let mut settings = store::load_settings(&app);
    // Avoid duplicates by directory.
    if let Some(existing) = settings.custom_models.iter().find(|m| m.dir == model_dir) {
        return Ok(existing.clone());
    }
    let id = crate::models::next_custom_id(&settings.custom_models);
    let model = store::CustomModel {
        id,
        name,
        dir: model_dir,
        entry,
    };
    settings.custom_models.push(model.clone());
    store::save_settings(&app, &settings)?;
    // Tell the pet window to reload so the new model appears in the Appearance menu.
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.emit("models-changed", ());
    }
    Ok(model)
}

#[tauri::command]
pub fn remove_custom_model(app: AppHandle, id: String) -> Result<(), String> {
    let mut settings = store::load_settings(&app);
    settings.custom_models.retain(|m| m.id != id);
    store::save_settings(&app, &settings)?;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.emit("models-changed", ());
    }
    Ok(())
}

/// Settings cho UI: không có API key (secrets.rs), chỉ cờ đã lưu hay chưa.
#[tauri::command]
pub fn settings_get(app: AppHandle) -> Result<serde_json::Value, String> {
    let s = store::load_settings(&app);
    let mut v = serde_json::to_value(&s).map_err(|e| e.to_string())?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert("has_api_key".into(), (!s.api_key.trim().is_empty()).into());
        obj.insert("has_gemini_key".into(), (!s.gemini_key.trim().is_empty()).into());
    }
    Ok(v)
}

/// Lưu form Cài đặt. `settings` là bản vá: chỉ các trường form có, trường khác
/// giữ nguyên (store::merge_patch). `api_key` / `gemini_key`: không gửi = giữ
/// key đã lưu, chuỗi rỗng = xoá, còn lại = lưu vào két (secrets.rs).
#[tauri::command]
pub fn settings_set(app: AppHandle, settings: serde_json::Value) -> Result<(), String> {
    let serde_json::Value::Object(mut patch) = settings else {
        return Err("Cài đặt gửi lên không đúng dạng.".into());
    };
    let mut keys = Vec::new();
    for (field, _) in crate::secrets::FIELDS {
        match patch.remove(field) {
            None => {}
            Some(serde_json::Value::String(k)) => keys.push((field, k)),
            Some(_) => return Err(format!("Cài đặt sai kiểu dữ liệu: {field}")),
        }
    }
    let old = store::load_settings(&app);
    let mut settings = store::merge_patch(&old, &patch)?;
    settings.monitor_interval_min = crate::monitor::clean_interval(settings.monitor_interval_min);
    settings.search_engine = crate::launcher::clean_engine(&settings.search_engine);
    settings.launcher_hotkey = settings.launcher_hotkey.trim().to_string();
    settings.shot_hotkey = crate::shot::clean_hotkey(&settings.shot_hotkey);
    settings.clips_hotkey = settings.clips_hotkey.trim().to_string();
    // Đã tự bật / tắt ở đây thì khỏi hỏi trên pet nữa.
    settings.memory_asked |= settings.memory_on != old.memory_on;
    settings.clips_max = crate::clip_history::clean_items(settings.clips_max);
    settings.clips_days = crate::clip_history::clean_days(settings.clips_days);
    settings.clips_block = crate::clip_history::clean_block(&settings.clips_block);
    settings.shot_ocr_lang = settings.shot_ocr_lang.trim().chars().take(35).collect();
    settings.shot_ocr_ai = crate::ocr::clean_ai_setting(&settings.shot_ocr_ai).to_string();
    settings.translate_alt = llm::alt_target(&settings.translate_target, &settings.translate_alt).to_string();
    // Bang tự thêm sai thì báo đúng dòng, không lưu ngầm giá trị hỏng.
    crate::launcher::parse_bangs(&settings.custom_bangs).map_err(|e| format!("Bang tự thêm: {e}"))?;
    crate::selection::parse_app_rules(&settings.flower_apps).map_err(|e| format!("Cách chép theo từng app: {e}"))?;
    // Đồng hồ thêm thì chỉnh ở form (nhóm 🧩 Widget): chỉ làm sạch.
    settings.clock_zones = crate::clock_pin::clean_zones(&settings.clock_zones);

    // Tên + xưng hô: cùng luật làm sạch với thẻ trên pet và thẻ [name:] trong chat.
    // Tên pet / tên người dùng được để trống; từ xưng hô trống thì về mặc định.
    let clean = |v: &str, max: usize| -> Result<String, String> {
        if v.trim().is_empty() { Ok(String::new()) } else { persona::sanitize_name(v, max) }
    };
    settings.pet_name = clean(&settings.pet_name, persona::NAME_MAX).map_err(|e| format!("Tên của em: {e}"))?;
    settings.user_name = clean(&settings.user_name, persona::NAME_MAX).map_err(|e| format!("Tên của bạn: {e}"))?;
    settings.vi_self = clean(&settings.vi_self, persona::PRONOUN_MAX).map_err(|e| format!("Xưng hô: {e}"))?;
    settings.vi_user = clean(&settings.vi_user, persona::PRONOUN_MAX).map_err(|e| format!("Xưng hô: {e}"))?;
    settings.message_language = persona::Lang::from_code(&settings.message_language).code().to_string();
    // Ngày sinh "MM-DD": rỗng = không nhập; sai thì báo, không lưu ngầm giá trị hỏng.
    settings.birthday = settings.birthday.trim().to_string();
    if !settings.birthday.is_empty() {
        let (m, d) = crate::bond::parse_birthday(&settings.birthday).ok_or("Ngày sinh không hợp lệ.")?;
        settings.birthday = format!("{m:02}-{d:02}");
    }
    if !persona::JA_HONORIFICS.contains(&settings.ja_honorific.as_str()) {
        settings.ja_honorific = old.ja_honorific.clone();
    }

    // Sau khi mọi trường đã hợp lệ: két lỗi thì báo, không lưu gì thêm.
    for (field, key) in keys {
        crate::secrets::set(field, &key)?;
        let key = key.trim().to_string();
        if field == "api_key" { settings.api_key = key } else { settings.gemini_key = key }
    }

    selection::set_auto_enabled(settings.auto_flower);
    store::save_settings(&app, &settings)?;
    if settings.side_girls != old.side_girls {
        crate::sidegirl::set_enabled(&app, settings.side_girls);
    }
    crate::fx::configure(&app, &settings);
    if settings.weather_shortcut.trim() != old.weather_shortcut.trim() {
        crate::fx::register_shortcut(&app);
    }
    // Áp trước các mục có thể trả lỗi giữa chừng: đã lưu là bật thì phải bật thật.
    let clips_changed = settings.clips_enabled != old.clips_enabled || settings.clips_hotkey != old.clips_hotkey;
    if clips_changed {
        crate::clips::configure(&app, &settings);
        crate::clips::register(&app);
    }
    if settings.launcher_hotkey != old.launcher_hotkey {
        crate::launcher::register(&app);
        let st = crate::launcher::status();
        if !st.is_empty() {
            return Err(format!("Đã lưu, nhưng ô mở nhanh: {st}"));
        }
    }
    if settings.shot_hotkey != old.shot_hotkey {
        crate::shot::register(&app);
        crate::shot::warm(&app); // vừa bật lại phím tắt: dựng sẵn cửa sổ chụp
        let st = crate::shot::status();
        if !st.is_empty() {
            return Err(format!("Đã lưu, nhưng chụp màn hình: {st}"));
        }
    }
    if clips_changed {
        let st = crate::clips::hotkey_error();
        if !st.is_empty() {
            return Err(format!("Đã lưu, nhưng lịch sử clipboard: {st}"));
        }
    }
    if settings.monitor_interval_min != old.monitor_interval_min {
        crate::monitor_net::kick(&app);
    }

    // Lịch ghim theo ngôn ngữ, ngày sinh, cách gọi người dùng: gửi lại cho chắc.
    crate::calendar_pin::broadcast(&app);
    if settings.clock_zones != old.clock_zones {
        crate::pin_widget::resize(&app, &crate::clock_pin::SPEC);
    }
    crate::clock_pin::broadcast(&app);
    crate::sysmon_pin::broadcast(&app);
    crate::monitor_pin::broadcast(&app);
    crate::aquarium_pin::broadcast(&app);
    if settings.message_language != old.message_language {
        let _ = app.emit_to(
            "main",
            "pet-message",
            serde_json::json!({ "command": "messageLanguage", "value": settings.message_language }),
        );
        crate::ui_lang_changed(&app, &settings.message_language);
    }
    // Đổi tên từ Cài đặt: pet cảm ơn / nhận tên mới như khi đặt từ thẻ hỏi tên.
    if !settings.pet_name.is_empty() {
        naming::react(&app, naming::classify_change(&old.pet_name, &settings.pet_name));
    }
    Ok(())
}

/// Nhóm "Thời tiết" trong Cài đặt: lưu và áp dụng ngay để xem trước (không chờ Lưu).
#[tauri::command]
pub fn weather_fx_set(
    app: AppHandle,
    mode: String,
    kind: String,
    intensity: String,
    pause_battery: bool,
    talk: bool,
    lightning: bool,
) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    let mode = crate::fx::Mode::from_code(&mode);
    if mode != crate::fx::Mode::Off {
        s.weather_last_mode = mode.code().to_string();
    }
    s.weather_mode = mode.code().to_string();
    s.weather_talk = talk;
    s.weather_lightning = lightning;
    s.weather_manual = crate::fx::clean_kind(&kind).to_string();
    s.weather_intensity = crate::fx::clean_intensity(&intensity).to_string();
    s.weather_pause_battery = pause_battery;
    store::save_settings(&app, &s)?;
    crate::fx::configure(&app, &s);
    crate::weather_net::broadcast(&app);
    Ok(())
}

/// Thẻ dự báo / widget ghim: toàn bộ dữ liệu đang có (weather_net::view).
#[tauri::command]
pub fn weather_get(app: AppHandle) -> Value {
    crate::weather_net::view(&app)
}

/// Tìm thành phố theo tên (Open-Meteo geocoding). Async: gọi mạng.
#[tauri::command]
pub async fn weather_search(app: AppHandle, query: String) -> Result<Vec<crate::weather::Place>, String> {
    let lang = persona::address(&store::load_settings(&app)).lang.code();
    crate::weather_net::search(&query, lang).await
}

#[tauri::command]
pub async fn weather_set_city(app: AppHandle, name: String, lat: f64, lon: f64) -> Result<(), String> {
    crate::weather_net::set_city(&app, &name, lat, lon)
}

#[tauri::command]
pub async fn weather_set_units(app: AppHandle, units: String) -> Result<(), String> {
    crate::weather_net::set_units(&app, &units)
}

/// Nút làm mới: hỏi lại Open-Meteo ngay ở nhịp kế tiếp.
#[tauri::command]
pub fn weather_refresh() {
    crate::weather_net::wake();
}

/// Nút "Bật hiệu ứng như ngoài trời" trên thẻ dự báo.
#[tauri::command]
pub async fn weather_use_live(app: AppHandle) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    s.weather_mode = "live".into();
    s.weather_last_mode = "live".into();
    store::save_settings(&app, &s)?;
    crate::fx::configure(&app, &s);
    crate::weather_net::broadcast(&app);
    Ok(())
}

// Các lệnh thời tiết đụng tới cửa sổ (dựng / gỡ widget ghim, luôn nổi, đổi cỡ,
// ẩn thẻ) là async, giống tasks_set_pinned: làm việc đó trong command đồng bộ
// (chạy trên main thread) có thể treo WebView2 — bấm được một lần rồi cả thẻ đơ.
#[tauri::command]
pub async fn weather_pin_set(app: AppHandle, pinned: bool) -> Result<(), String> {
    crate::weather_net::set_pinned(&app, pinned)
}

#[tauri::command]
pub async fn weather_pin_top(app: AppHandle, top: bool) -> Result<(), String> {
    crate::weather_net::set_top(&app, top)
}

#[tauri::command]
pub async fn weather_pin_size(app: AppHandle, size: String) -> Result<(), String> {
    crate::weather_net::set_size(&app, &size)
}

/// Lịch ghim: luôn nổi / ngôn ngữ (calendar_pin::view).
#[tauri::command]
pub fn calendar_get(app: AppHandle) -> Value {
    crate::calendar_pin::view(&app)
}

// ── 🛰 Theo dõi website (monitor.rs, monitor_net.rs, monitor_pin.rs) ─────────

#[tauri::command]
pub fn monitor_get(app: AppHandle) -> Value {
    crate::monitor_pin::view(&app)
}

/// Danh sách site kèm trạng thái mới nhất (widget, Cài đặt).
#[tauri::command]
pub fn monitor_stats(app: AppHandle) -> Value {
    crate::monitor_net::stats(&app)
}

/// `login` = site cần đăng nhập (401 / 403 tính là chạy); không gửi = không.
#[tauri::command]
pub fn monitor_add(app: AppHandle, name: String, url: String, login: Option<bool>) -> Result<(), String> {
    let (name, url) = crate::monitor::clean(&name, &url)?;
    store::update_monitors(&app, |list| {
        if list.len() >= crate::monitor::MAX_SITES {
            return Err(format!("Tối đa {} site.", crate::monitor::MAX_SITES));
        }
        if list.iter().any(|s| s.url == url) {
            return Err("Site này đã có trong danh sách.".to_string());
        }
        let id = crate::monitor::next_id(list, now_millis());
        list.push(crate::monitor::Site { id, name, url, notify: true, login: login.unwrap_or(false) });
        Ok(())
    })??;
    monitor_changed(&app);
    Ok(())
}

/// `login`: không gửi = giữ như cũ.
#[tauri::command]
pub fn monitor_update(
    app: AppHandle,
    id: String,
    name: String,
    url: String,
    notify: bool,
    login: Option<bool>,
) -> Result<(), String> {
    let (name, url) = crate::monitor::clean(&name, &url)?;
    let found = store::update_monitors(&app, |list| {
        let Some(s) = list.iter_mut().find(|s| s.id == id) else { return false };
        s.name = name;
        s.url = url;
        s.notify = notify;
        if let Some(login) = login {
            s.login = login;
        }
        true
    })?;
    if !found {
        return Err("Site này không còn nữa.".into());
    }
    monitor_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn monitor_delete(app: AppHandle, id: String) -> Result<(), String> {
    store::update_monitors(&app, |list| list.retain(|s| s.id != id))?;
    monitor_changed(&app);
    Ok(())
}

/// Nút "Thử ngay": kiểm một URL ngay, không lưu gì.
#[tauri::command]
pub async fn monitor_test(url: String, login: Option<bool>) -> Result<crate::monitor::Outcome, String> {
    let url = crate::links::safe_web_url(&url)?;
    let client = crate::monitor_net::client()?;
    Ok(crate::monitor_net::check(&client, &url, login.unwrap_or(false)).await)
}

/// Danh sách đổi: kiểm lại ngay, widget đổi chiều cao theo số site.
fn monitor_changed(app: &AppHandle) {
    crate::monitor_net::kick(app);
    crate::pin_widget::resize(app, &crate::monitor_pin::SPEC);
}

// ── 📸 Chụp màn hình (shot.rs) ──────────────────────────────────────────────

/// Bấm nút "Chụp ngay" (Cài đặt): chờ một nhịp cho bảng kịp nhả chuột rồi chụp.
#[tauri::command]
pub fn shot_start(app: AppHandle) {
    crate::shot::start(&app, 250);
}

/// Khung hình gốc (file BMP) cho trang shot.html, gửi dạng byte thô. Chỉ lấy được một lần.
#[tauri::command]
pub fn shot_frame() -> Result<tauri::ipc::Response, String> {
    crate::shot::take_frame().map(tauri::ipc::Response::new).ok_or_else(|| "image".to_string())
}

/// Trang đã nhận lần chụp: đưa bàn phím vào lớp phủ (cửa sổ còn che tới `shot_reveal`).
#[tauri::command]
pub fn shot_ready(app: AppHandle) {
    crate::shot::ready(&app);
}

/// Trang đã vẽ xong khung đầu: lộ lớp phủ ra.
#[tauri::command]
pub fn shot_reveal(app: AppHandle) {
    crate::shot::reveal(&app);
}

#[tauri::command]
pub fn shot_close(app: AppHandle) {
    crate::shot::close(&app);
}

/// Chép vùng đã cắt (`png` = data URL từ canvas) vào clipboard rồi đóng. Lỗi là mã
/// (`shot.err.<mã>`), lớp phủ ở lại để người dùng thử cách khác.
#[tauri::command]
pub async fn shot_copy(app: AppHandle, png: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = crate::shot::png_from_data_url(&png)?;
        crate::shot::copy(&bytes)
    })
    .await
    .map_err(|_| "clipboard".to_string())?
    .map_err(str::to_string)?;
    crate::shot::close(&app);
    Ok(())
}

/// Lưu vùng đã cắt thành file PNG qua hộp Lưu file. Trả `false` nếu người dùng bấm Huỷ
/// (lớp phủ ở lại), `true` khi đã ghi xong (lớp phủ đóng).
#[tauri::command]
pub async fn shot_save(app: AppHandle, window: tauri::WebviewWindow, png: String, name: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let bytes = crate::shot::png_from_data_url(&png).map_err(str::to_string)?;
    // Hộp thoại là cửa sổ con của lớp phủ nên nổi trên nó (lớp phủ luôn-nổi, phủ kín màn hình).
    let picked = app
        .dialog()
        .file()
        .add_filter("PNG", &["png"])
        .set_file_name(crate::shot::safe_name(&name))
        .set_parent(&window)
        .blocking_save_file();
    let Some(mut path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(false);
    };
    if path.extension().is_none() {
        path.set_extension("png");
    }
    std::fs::write(&path, &bytes).map_err(|_| "write".to_string())?;
    crate::shot::close(&app);
    Ok(true)
}

/// 🔎 Đọc chữ trong vùng đã cắt (`png` = ảnh gốc không kèm nét vẽ, vùng đã làm mờ vẫn mờ).
/// `engine` = "windows": OCR của Windows, ngay trên máy; "ai": gửi vùng ảnh cho mô hình AI
/// đang dùng (chỉ khi Cài đặt cho phép, xem `shot_ai_mode`).
/// `action` = "copy": chép chữ vào clipboard; "translate": mở cửa sổ dịch nhanh với chữ đó;
/// "reply": mở bảng gợi ý câu trả lời với chữ đó (khi không được gửi ảnh cho AI, xem `shot_reply`).
/// Xong thì lớp phủ đóng; lỗi là mã (`shot.err.<mã>`, riêng AI là `ai:<lý do>`) và lớp phủ
/// ở lại. Mã "lang": Windows có đọc ra chữ nhưng bỏ sót phần lớn (ngôn ngữ trong ảnh chưa
/// cài gói OCR): không mở bảng dịch với chữ rác, để lớp phủ hướng dẫn cài ngôn ngữ; `force`
/// = người dùng bấm "vẫn dùng kết quả này".
#[tauri::command]
pub async fn shot_ocr(app: AppHandle, png: String, action: String, engine: String, force: bool) -> Result<(), String> {
    let settings = store::load_settings(&app);
    let translate = action == "translate";
    let reply = action == "reply";
    let run = crate::shot::current_run();
    let ai_mode = crate::ocr::ai_mode(&settings.shot_ocr_ai, crate::chat::has_key(&settings));
    // Ảnh Windows vừa đọc: giữ lại để cửa sổ dịch còn đọc lại bằng AI được (shot.rs REREAD).
    let mut kept: Option<Vec<u8>> = None;
    let text = if engine == "ai" {
        // Trang không tự quyết được việc gửi ảnh đi: kiểm lại theo Cài đặt.
        if ai_mode == "never" {
            return Err("nokey".into());
        }
        let bytes = crate::shot::png_from_data_url(&png).map_err(str::to_string)?;
        if bytes.len() > crate::ocr::AI_IMAGE_MAX {
            return Err("big".into());
        }
        let raw = crate::llm::complete_image(&settings, crate::ocr::AI_SYSTEM, crate::ocr::AI_USER, &bytes, crate::ocr::AI_MAX_TOKENS)
            .await
            .map_err(|e| format!("ai:{e}"))?;
        crate::ocr::clean_ai_text(&raw).ok_or_else(|| "notext".to_string())?
    } else {
        let lang = settings.shot_ocr_lang.clone();
        let (text, bytes) = tauri::async_runtime::spawn_blocking(move || {
            let bytes = crate::shot::png_from_data_url(&png)?;
            let read = crate::shot::read_text(&bytes, &lang)?;
            if !force && crate::ocr::looks_unreadable(read.coverage) {
                return Err("lang");
            }
            Ok::<_, &'static str>((read.text, bytes))
        })
        .await
        .map_err(|_| "ocr".to_string())?
        .map_err(str::to_string)?;
        if translate && ai_mode != "never" {
            kept = Some(bytes);
        }
        text
    };
    // AI đọc mất vài giây: người dùng đã bấm Esc (hoặc chụp lần khác) thì bỏ kết quả, không
    // tự dưng chép đè clipboard hay bật cửa sổ dịch.
    if !crate::shot::still_open(run) {
        return Ok(());
    }
    if !translate && !reply {
        let copy = text.clone();
        tauri::async_runtime::spawn_blocking(move || crate::shot::copy_text(&copy))
            .await
            .map_err(|_| "clipboard".to_string())?
            .map_err(str::to_string)?;
    }
    crate::shot::close(&app);
    if translate {
        // Cửa sổ dịch nhanh hiện ở chỗ con trỏ, đọc chữ qua get_selection như khi bôi đen.
        let app2 = app.clone();
        let _ = app.run_on_main_thread(move || {
            let (x, y) = app2.cursor_position().map(|p| (p.x as i32, p.y as i32)).unwrap_or((100, 100));
            let seq = selection::set_ocr_selection(text, x, y);
            if let Some(png) = kept {
                crate::shot::keep_reread(seq, png);
            }
            windows::open_quick(&app2, x, y);
        });
    } else if reply {
        open_reply_at_cursor(&app, move |x, y| {
            selection::set_ocr_selection(text, x, y);
        });
    }
    Ok(())
}

/// Mở bảng Trả lời ở chỗ con trỏ; `prepare` đặt đoạn đã chọn trước khi bảng hỏi tới nó.
fn open_reply_at_cursor(app: &AppHandle, prepare: impl FnOnce(i32, i32) + Send + 'static) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (x, y) = app2.cursor_position().map(|p| (p.x as i32, p.y as i32)).unwrap_or((100, 100));
        prepare(x, y);
        windows::open_reply(&app2, x, y);
    });
}

/// Cửa sổ dịch nhanh vừa tự kéo dài: đừng để phần mới thò ra ngoài màn hình.
#[tauri::command]
pub fn keep_on_screen(window: tauri::WebviewWindow) {
    windows::keep_on_screen(&window);
}

/// 💬 Gợi ý câu trả lời cho tin nhắn trong vùng đã cắt. Gửi thẳng ảnh cho AI (người dùng vừa bấm
/// nút nói rõ điều đó) thay vì đọc chữ trước: ảnh cho biết ai nói câu nào. Lớp phủ đóng ngay, bảng
/// Trả lời hiện ra rồi tự gọi `reply_suggest` với ảnh đang giữ.
#[tauri::command]
pub async fn shot_reply(app: AppHandle, png: String) -> Result<(), String> {
    let settings = store::load_settings(&app);
    if crate::ocr::ai_mode(&settings.shot_ocr_ai, crate::chat::has_key(&settings)) == "never" {
        return Err("nokey".into());
    }
    let bytes = crate::shot::png_from_data_url(&png).map_err(str::to_string)?;
    if bytes.len() > crate::ocr::AI_IMAGE_MAX {
        return Err("big".into());
    }
    crate::shot::close(&app);
    open_reply_at_cursor(&app, move |x, y| {
        let seq = selection::set_ocr_selection(String::new(), x, y);
        crate::shot::keep_reread(seq, bytes);
    });
    Ok(())
}

/// 🤖 Cửa sổ dịch: chữ OCR của Windows ra sai (thường do máy không có gói OCR của ngôn ngữ
/// trong ảnh) → đọc lại chính vùng ảnh đó bằng AI rồi thay chữ của đoạn `seq`. Trang gọi
/// lại get_selection để dịch chữ mới. Lỗi là mã: "stale" (ảnh không còn / đã chọn thứ khác),
/// "nokey", "notext", `ai:<lý do>`.
#[tauri::command]
pub async fn shot_reread_ai(app: AppHandle, seq: u64) -> Result<(), String> {
    let settings = store::load_settings(&app);
    if crate::ocr::ai_mode(&settings.shot_ocr_ai, crate::chat::has_key(&settings)) == "never" {
        return Err("nokey".into());
    }
    let png = crate::shot::reread_png(seq).ok_or_else(|| "stale".to_string())?;
    let raw = crate::llm::complete_image(&settings, crate::ocr::AI_SYSTEM, crate::ocr::AI_USER, &png, crate::ocr::AI_MAX_TOKENS)
        .await
        .map_err(|e| format!("ai:{e}"))?;
    let text = crate::ocr::clean_ai_text(&raw).ok_or_else(|| "notext".to_string())?;
    if !selection::replace_ocr_text(seq, text) {
        return Err("stale".into());
    }
    crate::shot::clear_reread();
    Ok(())
}

/// Mở trang "Ngôn ngữ & khu vực" của Cài đặt Windows (nơi thêm ngôn ngữ kèm gói OCR) rồi
/// đóng lớp phủ, vì lớp phủ luôn-nổi sẽ che mất cửa sổ Cài đặt. Địa chỉ cố định, trang không
/// truyền gì vào.
#[tauri::command]
pub fn shot_open_lang_settings(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    crate::shot::close(&app);
    app.opener().open_url("ms-settings:regionlanguage", None::<&str>).map_err(|_| "fail".to_string())
}

/// Lớp phủ hỏi lúc mở: "always" (đọc thẳng bằng AI) | "ask" (Windows không đọc được thì
/// hiện nút "Đọc bằng AI") | "never" (đã tắt, hoặc chưa có key / chưa đăng nhập).
#[tauri::command]
pub fn shot_ai_mode(app: AppHandle) -> &'static str {
    let s = store::load_settings(&app);
    crate::ocr::ai_mode(&s.shot_ocr_ai, crate::chat::has_key(&s))
}

/// Các ngôn ngữ OCR Windows đã cài, `[mã, tên]`, cho ô chọn trong Cài đặt.
#[tauri::command]
pub fn shot_ocr_langs() -> Vec<(String, String)> {
    crate::ocr::languages()
}

/// 📌 Ghim vùng đã cắt (kèm nét vẽ) lên màn hình, đúng chỗ vừa chụp; (x, y, w, h) là vùng
/// chọn tính bằng pixel ảnh. Xong thì lớp phủ đóng.
#[tauri::command]
pub async fn shot_pin(app: AppHandle, png: String, x: i32, y: i32, w: u32, h: u32) -> Result<(), String> {
    let bytes = crate::shot::png_from_data_url(&png).map_err(str::to_string)?;
    crate::shot::pin(&app, &bytes, x, y, w, h).map_err(str::to_string)?;
    crate::shot::close(&app);
    Ok(())
}

/// Trang ảnh ghim lấy PNG của chính nó (theo label cửa sổ), dạng byte thô.
#[tauri::command]
pub fn shotpin_image(app: AppHandle, window: tauri::WebviewWindow) -> Result<tauri::ipc::Response, String> {
    crate::shot::pin_image(&app, window.label())
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| "image".to_string())
}

/// Trang ảnh ghim đã vẽ xong: hiện cửa sổ (không lấy focus của app đang dùng).
#[tauri::command]
pub fn shotpin_ready(window: tauri::WebviewWindow) {
    let _ = window.show();
}

/// Chép lại ảnh ghim vào clipboard.
#[tauri::command]
pub async fn shotpin_copy(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    let png = crate::shot::pin_image(&app, window.label()).ok_or_else(|| "image".to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::shot::copy(&png))
        .await
        .map_err(|_| "clipboard".to_string())?
        .map_err(str::to_string)
}

#[tauri::command]
pub fn shotpin_close(app: AppHandle, window: tauri::WebviewWindow) {
    crate::shot::pin_close(&app, window.label());
}

// ── 🧠 Trí nhớ (memory_store.rs) ────────────────────────────────────────────

/// Điều người dùng kể chỉ dành cho bảng Cài đặt, không cho trang khác của app.
fn only_settings(w: &tauri::WebviewWindow) -> Result<(), String> {
    if w.label() == "settings" { Ok(()) } else { Err("window".into()) }
}

#[tauri::command]
pub async fn memory_list(app: AppHandle, window: tauri::WebviewWindow) -> Result<Value, String> {
    only_settings(&window)?;
    let (items, error) = crate::memory_store::list(&app);
    let on = store::load_settings(&app).memory_on;
    Ok(serde_json::json!({ "on": on, "items": items, "max": crate::memory::MAX_ITEMS, "error": error }))
}

#[tauri::command]
pub async fn memory_edit(
    app: AppHandle,
    window: tauri::WebviewWindow,
    id: u64,
    text: Option<String>,
    pinned: Option<bool>,
) -> Result<(), String> {
    only_settings(&window)?;
    crate::memory_store::edit(&app, id, text, pinned)
}

#[tauri::command]
pub async fn memory_delete(app: AppHandle, window: tauri::WebviewWindow, id: u64) -> Result<(), String> {
    only_settings(&window)?;
    crate::memory_store::delete(&app, id)
}

#[tauri::command]
pub async fn memory_clear(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    only_settings(&window)?;
    crate::memory_store::clear(&app)
}

/// Lỗi đăng ký phím chụp gần nhất, rỗng = ổn.
#[tauri::command]
pub fn shot_status() -> String {
    crate::shot::status()
}

// ── 📋 Lịch sử clipboard (clips.rs) ─────────────────────────────────────────

/// Nội dung clipboard chỉ dành cho cửa sổ lịch sử, không cho trang khác của app.
fn only_clips(w: &tauri::WebviewWindow) -> Result<(), String> {
    if w.label() == crate::clips::LABEL { Ok(()) } else { Err("window".into()) }
}

#[tauri::command]
pub async fn clips_data(app: AppHandle, window: tauri::WebviewWindow, query: String, filter: String) -> Result<Value, String> {
    only_clips(&window)?;
    let s = store::load_settings(&app);
    let (items, total, error) = crate::clips::rows(&app, &query, &filter);
    Ok(serde_json::json!({
        "enabled": s.clips_enabled,
        "hotkey": s.clips_hotkey,
        "paused_ms": crate::clips::paused_ms(),
        "items": items,
        "total": total,
        "error": error,
        "deaf": crate::clips::deaf(&app),
    }))
}

/// Ảnh thu nhỏ của một mục, dạng byte thô (PNG).
#[tauri::command]
pub async fn clips_thumb(app: AppHandle, window: tauri::WebviewWindow, id: u64) -> Result<tauri::ipc::Response, String> {
    only_clips(&window)?;
    crate::clips::image(&app, id, true).map(tauri::ipc::Response::new).ok_or_else(|| "missing".to_string())
}

/// Chép mục `id`; `paste` = dán luôn vào app đang dùng. Trả mã `clips.done.<mã>`.
#[tauri::command]
pub async fn clips_use(app: AppHandle, window: tauri::WebviewWindow, id: u64, paste: bool) -> Result<String, String> {
    only_clips(&window)?;
    tauri::async_runtime::spawn_blocking(move || crate::clips::use_clip(&app, id, paste))
        .await
        .map_err(|_| "clipboard".to_string())?
        .map(str::to_string)
        .map_err(str::to_string)
}

#[tauri::command]
pub async fn clips_keep(app: AppHandle, window: tauri::WebviewWindow, id: u64, on: bool) -> Result<(), String> {
    only_clips(&window)?;
    crate::clips::set_pinned(&app, id, on).map_err(str::to_string)
}

#[tauri::command]
pub async fn clips_delete(app: AppHandle, window: tauri::WebviewWindow, id: u64) -> Result<(), String> {
    only_clips(&window)?;
    crate::clips::delete(&app, id);
    Ok(())
}

/// Xoá hết (trang lịch sử và nút trong Cài đặt); `all` = cả mục 📍.
#[tauri::command]
pub async fn clips_clear(app: AppHandle, all: bool) {
    crate::clips::clear(&app, all);
}

#[tauri::command]
pub fn clips_pause(on: bool) {
    crate::clips::pause(on);
}

/// Nút "Bật" ở phần giới thiệu trong cửa sổ lịch sử.
#[tauri::command]
pub async fn clips_enable(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    only_clips(&window)?;
    let mut s = store::load_settings(&app);
    s.clips_enabled = true;
    store::save_settings(&app, &s)?;
    crate::clips::configure(&app, &s);
    crate::clips::register(&app);
    // Cài đặt đang mở thì tick theo, kẻo bấm Lưu lại tắt mất.
    let _ = app.emit_to("settings", "clips-enabled", ());
    Ok(())
}

#[tauri::command]
pub fn clips_hide(app: AppHandle) {
    crate::clips::hide(&app);
}

/// Cài đặt: (lỗi phím tắt, mã lỗi lưu đĩa, bật mà không nghe được clipboard).
#[tauri::command]
pub fn clips_status(app: AppHandle) -> (String, &'static str, bool) {
    (crate::clips::hotkey_error(), crate::clips::store_error(), crate::clips::deaf(&app))
}

/// Nút trên từng mục: "translate" (cửa sổ dịch nhanh), "task", "pin" (ghim ảnh lên màn hình),
/// "link". Lỗi là mã `clips.err.<mã>`.
#[tauri::command]
pub async fn clips_action(app: AppHandle, window: tauri::WebviewWindow, id: u64, action: String) -> Result<(), String> {
    only_clips(&window)?;
    let clip = crate::clips::get(&app, id).ok_or_else(|| "missing".to_string())?;
    let is_text = clip.kind == crate::clip_history::Kind::Text;
    match action.as_str() {
        "translate" if is_text => {
            crate::clips::hide(&app);
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || {
                let (x, y) = app2.cursor_position().map(|p| (p.x as i32, p.y as i32)).unwrap_or((100, 100));
                selection::set_ocr_selection(clip.text, x, y);
                windows::open_quick(&app2, x, y);
            });
        }
        "task" if is_text => {
            let (title, note) = crate::clip_history::as_task(&clip.text);
            tasks_add(app, title, note, "clipboard".into())?;
        }
        "link" if is_text => {
            open_url(app.clone(), clip.text.trim().to_string()).map_err(|_| "link".to_string())?;
            crate::clips::hide(&app);
        }
        "pin" if !is_text => {
            let png = crate::clips::image(&app, id, false).ok_or_else(|| "missing".to_string())?;
            crate::shot::pin_at_cursor(&app, &png, clip.w, clip.h).map_err(str::to_string)?;
            crate::clips::hide(&app);
        }
        _ => return Err("missing".into()),
    }
    Ok(())
}

// ── 🔖 Bookmark (bookmarks.rs) & 🔎 Ô mở nhanh (launcher.rs) ────────────────

#[tauri::command]
pub fn bookmarks_list(app: AppHandle) -> Result<Vec<crate::bookmarks::Bookmark>, String> {
    store::load_bookmarks(&app)
}

#[tauri::command]
pub fn bookmarks_add(app: AppHandle, title: String, url: String, group: String) -> Result<(), String> {
    let (title, url, group) = crate::bookmarks::clean(&title, &url, &group)?;
    store::update_bookmarks(&app, |list| {
        if list.len() >= crate::bookmarks::MAX_BOOKMARKS {
            return Err(format!("Tối đa {} bookmark.", crate::bookmarks::MAX_BOOKMARKS));
        }
        let id = crate::bookmarks::next_id(list, now_millis());
        list.push(crate::bookmarks::Bookmark { id, title, url, group });
        Ok(())
    })?
}

#[tauri::command]
pub fn bookmarks_update(app: AppHandle, id: String, title: String, url: String, group: String) -> Result<(), String> {
    let (title, url, group) = crate::bookmarks::clean(&title, &url, &group)?;
    let found = store::update_bookmarks(&app, |list| {
        let Some(b) = list.iter_mut().find(|b| b.id == id) else { return false };
        b.title = title;
        b.url = url;
        b.group = group;
        true
    })?;
    if found { Ok(()) } else { Err("Bookmark này không còn nữa.".into()) }
}

#[tauri::command]
pub fn bookmarks_delete(app: AppHandle, id: String) -> Result<(), String> {
    store::update_bookmarks(&app, |list| list.retain(|b| b.id != id))
}

/// Dữ liệu cho ô mở nhanh: bookmark, công cụ tìm, bang tự thêm.
#[tauri::command]
pub fn launcher_data(app: AppHandle) -> Value {
    let s = store::load_settings(&app);
    let (bookmarks, err) = match store::load_bookmarks(&app) {
        Ok(b) => (b, String::new()),
        Err(e) => (Vec::new(), e),
    };
    serde_json::json!({
        "bookmarks": bookmarks,
        "engine": crate::launcher::clean_engine(&s.search_engine),
        "bangs": crate::launcher::parse_bangs(&s.custom_bangs).unwrap_or_default(),
        "error": err,
    })
}

#[tauri::command]
pub fn launcher_hide(app: AppHandle) {
    crate::launcher::hide(&app);
}

/// Trang ô mở nhanh tự giãn cao theo số kết quả.
#[tauri::command]
pub fn launcher_resize(app: AppHandle, h: f64) {
    if let Some(w) = app.get_webview_window(crate::launcher::LABEL) {
        let h = if h.is_finite() { h.clamp(crate::launcher::HEIGHT, 480.0) } else { crate::launcher::HEIGHT };
        let _ = w.set_size(tauri::LogicalSize::new(crate::launcher::WIDTH, h));
    }
}

/// Cài đặt: lỗi đăng ký phím ô mở nhanh (rỗng = ổn).
#[tauri::command]
pub fn launcher_status() -> String {
    crate::launcher::status()
}

/// Widget Thông số máy: ngôn ngữ, luôn nổi, skin (số đo gửi riêng qua "sysmon-stats").
#[tauri::command]
pub fn sysmon_get(app: AppHandle) -> Value {
    crate::sysmon_pin::view(&app)
}

/// Widget Thông số máy → bảng "ngốn máy nhất" (by = "cpu" | "ram"). Chỉ đọc khi
/// trang đang mở bảng và hỏi; xem cam kết quyền riêng tư ở đầu top_procs.rs.
#[tauri::command]
pub fn sysmon_top(by: String) -> Vec<crate::top_procs::Row> {
    crate::top_procs::top(&by)
}

#[tauri::command]
pub fn open_task_manager() -> Result<(), String> {
    crate::top_procs::open_task_manager()
}

/// Đồng hồ ghim: múi giờ, luôn nổi, pha Tập trung (clock_pin::view).
#[tauri::command]
pub fn clock_get(app: AppHandle) -> Value {
    crate::clock_pin::view(&app)
}

/// 🐠 Bể cá ghim: cá, đã cho ăn chưa, cỡ, skin (aquarium_pin::view).
#[tauri::command]
pub fn aquarium_get(app: AppHandle) -> Value {
    crate::aquarium_pin::view(&app)
}

/// Cho ăn (mỗi ngày tính một lần). Không ra kẹo.
#[tauri::command]
pub fn aquarium_feed(app: AppHandle) -> Result<Value, String> {
    crate::aquarium_pin::feed(&app)
}

/// Đổi cỡ nhỏ / lớn: async vì đổi cỡ cửa sổ (như weather_pin_size).
#[tauri::command]
pub async fn aquarium_size(app: AppHandle, big: bool) -> Result<(), String> {
    crate::aquarium_pin::set_big(&app, big)
}

/// Thả thêm một con loài `species` (đã mua ở Bộ sưu tập). Lỗi: mã aq_* (aquarium::AqError).
#[tauri::command]
pub fn aquarium_add(app: AppHandle, species: String) -> Result<Value, String> {
    crate::aquarium_pin::edit(&app, |aq, c, day| {
        let owned = crate::collection::owned_aquarium_item(c, crate::collection::Category::Fish, &species).is_some();
        crate::aquarium::add(aq, &species, owned, day).map(|_| ())
    })
}

/// Vớt một con ra bể chờ.
#[tauri::command]
pub fn aquarium_store(app: AppHandle, uid: u32) -> Result<Value, String> {
    crate::aquarium_pin::edit(&app, |aq, _, _| crate::aquarium::to_storage(aq, uid))
}

/// Thả lại một con từ bể chờ.
#[tauri::command]
pub fn aquarium_return(app: AppHandle, uid: u32) -> Result<Value, String> {
    crate::aquarium_pin::edit(&app, |aq, _, _| crate::aquarium::to_tank(aq, uid))
}

/// Đặt tên cá (rỗng = gọi theo tên loài).
#[tauri::command]
pub fn aquarium_rename(app: AppHandle, uid: u32, name: String) -> Result<Value, String> {
    crate::aquarium_pin::edit(&app, |aq, _, _| crate::aquarium::rename(aq, uid, &name))
}

/// Đặt vật trang trí `id` vào ô `slot` (id rỗng = dọn ô).
#[tauri::command]
pub fn aquarium_set_decor(app: AppHandle, slot: usize, id: String) -> Result<Value, String> {
    crate::aquarium_pin::edit(&app, |aq, c, _| {
        if id.is_empty() {
            return crate::aquarium::set_decor(aq, slot, None, false);
        }
        let item = crate::collection::item(&id)
            .filter(|it| it.cat == crate::collection::Category::TankDeco)
            .ok_or(crate::aquarium::AqError::NotFound)?;
        let owned = crate::collection::owns(c, item);
        crate::aquarium::set_decor(aq, slot, Some(item.id), owned)
    })
}

/// 🐠 Bể cá full (cá bơi trên hình nền): bật / tắt. Lỗi = câu đọc được, không lưu gì.
/// async: dựng / huỷ cửa sổ (như widget_pin_set).
#[tauri::command]
pub async fn aquarium_full_set(app: AppHandle, on: bool) -> Result<(), String> {
    crate::aquarium_full::set(&app, on)
}

// ─── 🖼 Hình nền desktop (wallpaper.rs, wallpaper_live.rs) ───────────────────
// Mọi lệnh đổi hình nền chạy ngay (không chờ nút Lưu), lỗi là câu đọc được.
// async: gọi COM / dựng cửa sổ không được chặn luồng chính.

#[tauri::command]
pub fn wallpaper_status(app: AppHandle) -> Value {
    crate::wallpaper::status(&app)
}

#[tauri::command]
pub async fn wallpaper_set_image(app: AppHandle, path: String) -> Result<(), String> {
    crate::wallpaper::apply_image(&app, std::path::Path::new(&path), false)
}

#[tauri::command]
pub async fn wallpaper_set_fit(app: AppHandle, fit: String) -> Result<(), String> {
    crate::wallpaper::set_fit(&app, &fit)
}

/// Trả số ảnh trong thư mục.
#[tauri::command]
pub async fn wallpaper_set_folder(app: AppHandle, folder: String, interval_min: u32, shuffle: bool) -> Result<usize, String> {
    crate::wallpaper::set_folder(&app, &folder, interval_min, shuffle)
}

#[tauri::command]
pub async fn wallpaper_set_rotation(app: AppHandle, interval_min: u32, shuffle: bool) -> Result<(), String> {
    crate::wallpaper::set_rotation(&app, interval_min, shuffle)
}

#[tauri::command]
pub async fn wallpaper_stop_rotation(app: AppHandle) -> Result<(), String> {
    crate::wallpaper::stop_rotation(&app)
}

#[tauri::command]
pub async fn wallpaper_next(app: AppHandle) -> Result<(), String> {
    crate::wallpaper::next(&app)
}

/// Ảnh vẽ sẵn (js/wallpaper-art.js) gửi lên dạng PNG base64.
#[tauri::command]
pub async fn wallpaper_save_generated(app: AppHandle, name: String, png: String) -> Result<(), String> {
    crate::wallpaper::save_generated(&app, &name, &png)
}

/// "image" | "video" | "folder:<số ảnh>".
#[tauri::command]
pub async fn wallpaper_from_drive(app: AppHandle, url: String) -> Result<String, String> {
    crate::wallpaper::from_drive(app, url).await
}

#[tauri::command]
pub async fn wallpaper_live_video(app: AppHandle, path: String) -> Result<(), String> {
    crate::wallpaper_live::set_video(&app, Some(path))
}

#[tauri::command]
pub async fn wallpaper_live_set(app: AppHandle, on: bool) -> Result<(), String> {
    crate::wallpaper_live::set_on(&app, on)
}

/// Mở Bộ sưu tập ở một nhóm (cửa sổ Bể cá → "Đổi nền", "🍬 Bộ sưu tập"). Chỉ nhận
/// mã nhóm có thật (Category::from_code).
#[tauri::command]
pub async fn open_collection_tab(app: AppHandle, tab: String) -> Result<(), String> {
    let cat = crate::collection::Category::from_code(&tab).ok_or("wrong_category")?;
    windows::open_collection_at(&app, serde_json::json!({ "tab": cat.code() }));
    Ok(())
}

/// Mở cửa sổ quản lý 🐠 Bể cá (bấm đúp widget, nút trong Bộ sưu tập).
#[tauri::command]
pub async fn open_aquarium(app: AppHandle) {
    crate::windows::open_aquarium(&app);
}

#[tauri::command]
pub async fn aquarium_close(app: AppHandle) -> Result<(), String> {
    crate::windows::close_panel(&app, crate::aquarium_pin::MANAGE_LABEL);
    Ok(())
}

fn widget_spec(id: &str) -> Result<&'static crate::pin_widget::Spec, String> {
    match id {
        "calendar" => Ok(&crate::calendar_pin::SPEC),
        "clock" => Ok(&crate::clock_pin::SPEC),
        "sysmon" => Ok(&crate::sysmon_pin::SPEC),
        "monitor" => Ok(&crate::monitor_pin::SPEC),
        "aquarium" => Ok(&crate::aquarium_pin::SPEC),
        _ => Err(format!("Không có widget \"{id}\".")),
    }
}

// Dựng / gỡ cửa sổ: async như weather_pin_set, tránh treo WebView2.
#[tauri::command]
pub async fn widget_pin_set(app: AppHandle, id: String, pinned: bool) -> Result<(), String> {
    crate::pin_widget::set_pinned(&app, widget_spec(&id)?, pinned)
}

#[tauri::command]
pub async fn widget_pin_top(app: AppHandle, id: String, top: bool) -> Result<(), String> {
    crate::pin_widget::set_top(&app, widget_spec(&id)?, top)
}

/// Nhóm 🧩 Widget trong Cài đặt: widget nào đang ghim.
#[tauri::command]
pub fn widgets_status(app: AppHandle) -> Value {
    let s = store::load_settings(&app);
    serde_json::json!({
        "calendar": s.calendar_pin,
        "clock": s.clock_pin.pinned,
        "sysmon": s.sysmon_pin.pinned,
        "monitor": s.monitor_pin.pinned,
        "aquarium": s.aquarium_pin.pinned,
        "aquariumFull": s.aquarium_full,
        "weather": s.weather_pin,
    })
}

/// Nút "Xếp gọn": dồn mọi widget đang ghim về một cột ở góc phải.
#[tauri::command]
pub async fn widgets_tidy(app: AppHandle) -> Result<(), String> {
    let app2 = app.clone();
    app.run_on_main_thread(move || crate::pin_widget::tidy(&app2)).map_err(|e| e.to_string())
}

/// Hàng 🍅 trên đồng hồ ghim: bắt đầu / dừng phiên Tập trung (như menu tròn).
#[tauri::command]
pub async fn focus_toggle(app: AppHandle) {
    crate::companion::toggle_focus(&app);
}

/// Nút × / Esc trên trang Mini Games: đóng trang và nhân vật bám mép của nó.
#[tauri::command]
pub async fn arcade_close(app: AppHandle) -> Result<(), String> {
    crate::windows::close_panel(&app, "arcade");
    Ok(())
}

// ─── 🍬 Bộ sưu tập (collection.rs) ──────────────────────────────────────────
// Lỗi trả về là MÃ (not_found | already_owned | not_enough:<n> | wrong_category |
// not_owned) để collection-core.js dịch ra 3 thứ tiếng.

#[tauri::command]
pub fn collection_get(app: AppHandle) -> Value {
    // Thẻ model hiện dung lượng tải và nút Cập nhật: đọc lại manifest nếu đã cũ.
    tauri::async_runtime::spawn(crate::model_dl::refresh_manifest(app.clone()));
    crate::collection::view(&app)
}

#[tauri::command]
pub async fn collection_buy(app: AppHandle, id: String) -> Result<Value, String> {
    let item = store::update_collection(&app, |c| crate::collection::buy(c, &id))?.map_err(|e| e.code())?;
    // Pet khoe món mới: hành động do người dùng bấm, nói ngay không qua trọng tài.
    let a = persona::address(&store::load_settings(&app));
    let idx = crate::collection::lang_index(a.lang);
    let line = crate::lines::line(crate::lines::Key::ItemUnlocked, &a, &[("item", item.name[idx])]);
    let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "setExpression", "expression": "love", "duration": 8000 }));
    let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "showMessage", "text": line }));
    tts::say(&app, &line);
    // 🐠 Mua cá: thả luôn một con vào bể nếu còn chỗ (đầy thì nằm ở "Loài đã có" trong
    // cửa sổ Bể cá, thả sau). Lỗi ở đây không làm hỏng lần mua.
    let fish_added = item.cat == crate::collection::Category::Fish
        && crate::aquarium_pin::edit(&app, |aq, _, day| crate::aquarium::add(aq, item.asset, true, day).map(|_| ())).is_ok();
    crate::collection::changed(&app);
    install_if_model(&app, item);
    let mut v = crate::collection::view(&app);
    // Trang báo đúng: "đã thả 1 con" hay "bể đầy, thả sau".
    if item.cat == crate::collection::Category::Fish {
        v["fishAdded"] = serde_json::json!(fish_added);
    }
    Ok(v)
}

#[tauri::command]
pub async fn collection_select(app: AppHandle, category: String, id: String) -> Result<Value, String> {
    let cat = crate::collection::Category::from_code(&category).ok_or("wrong_category")?;
    store::update_collection(&app, |c| crate::collection::select(c, cat, &id))?.map_err(|e| e.code().to_string())?;
    crate::collection::changed(&app);
    Ok(crate::collection::view(&app))
}

#[tauri::command]
pub async fn collection_toggle_effect(app: AppHandle, id: String, on: bool) -> Result<Value, String> {
    store::update_collection(&app, |c| crate::collection::set_effect(c, &id, on))?.map_err(|e| e.code().to_string())?;
    let _ = app.emit("collection-changed", crate::collection::view(&app));
    Ok(crate::collection::view(&app))
}

/// Nút "Xem thử" một hiệu ứng (không cần sở hữu). Chỉ loại có trong catalog.
#[tauri::command]
pub async fn collection_preview_fx(app: AppHandle, kind: String) -> Result<(), String> {
    let known = crate::collection::items()
        .any(|i| i.cat == crate::collection::Category::Effect && i.asset == kind);
    if !known {
        return Err("not_found".into());
    }
    crate::collection::preview_fx(&app, &kind);
    Ok(())
}

/// Chỉ bản dev (npm run dev): "candy" = +10000 kẹo, "unlock" = mở hết, "free" = trả
/// lại lượt quay miễn phí hôm nay và hiện lại khung 🎁 trên pet. Bản phát hành từ chối.
#[tauri::command]
pub async fn collection_debug(app: AppHandle, action: String) -> Result<Value, String> {
    if !cfg!(debug_assertions) {
        return Err("Chỉ dùng được ở bản dev.".into());
    }
    store::update_collection(&app, |c| match action.as_str() {
        "candy" => {
            crate::collection::grant(c, 10_000);
            Ok(())
        }
        "unlock" => {
            crate::collection::unlock_all(c);
            Ok(())
        }
        "free" => {
            c.free_day = 0;
            Ok(())
        }
        _ => Err(format!("Lệnh lạ: {action}")),
    })??;
    if action == "free" {
        crate::companion::reoffer_free_spin(&app);
    }
    crate::collection::changed(&app);
    Ok(crate::collection::view(&app))
}

/// 🎰 Candy Capsule: quay `count` lượt (1 hoặc 10). Trả kết quả từng lượt + view mới.
#[tauri::command]
pub async fn collection_pull(app: AppHandle, count: u32) -> Result<Value, String> {
    let now = now_millis() as u64;
    let mut rand = crate::gacha::rng();
    let pulls = store::update_collection(&app, |c| crate::gacha::pull_many(c, count, now, &mut rand))?
        .map_err(|e| e.code())?;
    Ok(pull_response(&app, &pulls))
}

/// 🎁 Quay `count` lượt quà (gacha::pull_gift): không tốn kẹo, chắc chắn có một
/// model mới trong 20 lượt. Trả cùng dạng với `collection_pull`.
#[tauri::command]
pub async fn collection_pull_gift(app: AppHandle, count: u32) -> Result<Value, String> {
    let now = now_millis() as u64;
    let mut rand = crate::gacha::rng();
    let pulls = store::update_collection(&app, |c| crate::gacha::pull_gift(c, count, now, &mut rand))?
        .map_err(|e| e.code())?;
    // Khung nhắc trên đầu pet đổi số lượt còn lại, hết thì tự ẩn.
    let left = store::load_collection(&app).gift_spins;
    let a = persona::address(&store::load_settings(&app));
    let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "gacha:gift", "lang": a.lang.code(), "gift": left }));
    Ok(pull_response(&app, &pulls))
}

/// Kết quả từng lượt + view mới; pet khoe món mới hiếm nhất; model mới thì tải về.
fn pull_response(app: &AppHandle, pulls: &[crate::gacha::Pull]) -> Value {
    let app = app.clone();
    let a = persona::address(&store::load_settings(&app));
    let idx = crate::collection::lang_index(a.lang);
    let results: Vec<Value> = pulls
        .iter()
        .map(|p| {
            serde_json::json!({
                "id": p.item.id,
                "dup": p.dup,
                "refund": p.refund,
                "pity": p.pity_hit,
                "rarity": p.item.rarity.code(),
            })
        })
        .collect();
    // Pet khoe món mới hiếm nhất (nếu có), như khi đổi thẳng.
    if let Some(best) = pulls.iter().filter(|p| !p.dup).max_by_key(|p| p.item.rarity) {
        let line = crate::lines::line(crate::lines::Key::ItemUnlocked, &a, &[("item", best.item.name[idx])]);
        let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "setExpression", "expression": "love", "duration": 8000 }));
        let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "showMessage", "text": line }));
        tts::say(&app, &line);
    }
    crate::collection::changed(&app);
    for p in pulls.iter().filter(|p| !p.dup) {
        install_if_model(&app, p.item);
    }
    serde_json::json!({ "results": results, "view": crate::collection::view(&app) })
}

/// Mở Bộ sưu tập ở cửa hàng, đúng nhóm của món `id`, và chỉ vào thẻ của món đó
/// (collection.js nghe "collection-focus"). Id lạ thì chỉ mở Bộ sưu tập.
pub fn show_item(app: &AppHandle, id: &str) {
    match crate::collection::item(id) {
        Some(it) => windows::open_collection_at(app, serde_json::json!({ "tab": it.cat.code(), "item": it.id })),
        None => {
            windows::open_collection(app);
        }
    }
}

/// Trang pet vừa nạp (lại) hỏi: hôm nay còn lượt quay miễn phí không, và ngôn ngữ
/// cho chữ trên khung 🎁 (daily-gacha.js).
#[tauri::command]
pub fn gacha_free_status(app: AppHandle) -> Value {
    let ready = crate::companion::free_spin_pending(&app);
    let a = persona::address(&store::load_settings(&app));
    announce_gift(&app, &a);
    // 🎁 Lượt quay quà còn lại: còn thì khung trên đầu pet nhắc quay (daily-gacha.js).
    let gift = if crate::gacha::enabled() { store::load_collection(&app).gift_spins } else { 0 };
    serde_json::json!({ "ready": ready, "lang": a.lang.code(), "gift": gift })
}

/// 🎁 Báo quà 20 lượt quay đúng một lần: lúc trang pet nạp (đã có người nghe
/// "pet-message"), còn lượt quà mà chưa báo thì pet nói rồi đánh dấu đã báo.
fn announce_gift(app: &AppHandle, a: &persona::Address) {
    let told = store::update_collection(app, |c| {
        if c.gift_told || c.gift_spins == 0 || !crate::gacha::enabled() {
            return None;
        }
        c.gift_told = true;
        Some(c.gift_spins)
    });
    if let Ok(Some(n)) = told {
        let line = crate::lines::line(crate::lines::Key::GiftSpins, a, &[("n", &n.to_string())]);
        let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "setExpression", "expression": "love", "duration": 8000 }));
        let _ = app.emit_to("main", "pet-message", serde_json::json!({ "command": "showMessage", "text": line }));
        tts::say(app, &line);
    }
}

/// 🎁 Khung quay miễn phí cạnh pet (pet_command "gacha:free", app/media/webview/daily-gacha.js):
/// một lượt không tốn kẹo, mỗi ngày một lần. Kết quả (hay lỗi) trả về khung bằng
/// "gacha:result"; món mới thì pet khoe như khi quay trong Bộ sưu tập.
pub fn free_spin(app: &AppHandle) {
    let now = now_millis() as u64;
    let (today, _) = crate::companion::today_and_hour(now / 1000);
    let a = persona::address(&store::load_settings(app));
    let idx = crate::collection::lang_index(a.lang);
    let mut rand = crate::gacha::rng();
    let emit = |v: Value| {
        let _ = app.emit_to("main", "pet-message", v);
    };
    let pull = match store::update_collection(app, |c| crate::gacha::pull_free(c, today, now, &mut rand)) {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => {
            emit(serde_json::json!({ "command": "gacha:result", "lang": a.lang.code(), "error": e.code() }));
            return;
        }
        Err(e) => {
            eprintln!("[gacha] lưu lượt miễn phí lỗi: {e}");
            emit(serde_json::json!({ "command": "gacha:result", "lang": a.lang.code(), "error": "save_failed" }));
            return;
        }
    };
    emit(serde_json::json!({
        "command": "gacha:result",
        "lang": a.lang.code(),
        "id": pull.item.id,
        "name": pull.item.name[idx],
        "cat": pull.item.cat.code(),
        "rarity": pull.item.rarity.code(),
        "dup": pull.dup,
        "refund": pull.refund,
        "candy": store::load_collection(app).candy,
    }));
    if pull.dup {
        emit(serde_json::json!({ "command": "setExpression", "expression": "happy", "duration": 6000 }));
    } else {
        let line = crate::lines::line(crate::lines::Key::ItemUnlocked, &a, &[("item", pull.item.name[idx])]);
        emit(serde_json::json!({ "command": "setExpression", "expression": "love", "duration": 8000 }));
        emit(serde_json::json!({ "command": "showMessage", "text": line }));
        tts::say(app, &line);
        install_if_model(app, pull.item);
    }
    crate::collection::changed(app);
}

/// Đổi model Live2D của pet (menu Diện mạo, nút "Dùng" ở tab 🎭 Model). Chưa dùng
/// được thì không đổi: mở Bộ sưu tập ở tab Model; đã mua mà chưa tải thì bắt đầu
/// tải (xong sẽ tự đổi, model_dl::install) và trả "downloading", chưa mua thì
/// "locked". Đổi được thì lưu `pet_model` và báo cửa sổ pet nạp lại
/// (bridge.js nghe "model-chosen").
#[tauri::command]
pub async fn pet_set_model(app: AppHandle, id: String) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    let c = store::load_collection(&app);
    let installed = crate::model_dl::installed_ids(&app);
    if !crate::models::usable(&id, &c, &s.custom_models, &installed) {
        windows::open_collection_at(&app, serde_json::json!({ "tab": "model" }));
        let owned_not_installed = crate::models::builtin(&id).is_some_and(|m| m.downloadable() && crate::models::owned(m, &c));
        if !owned_not_installed {
            return Err("locked".into());
        }
        // Nhớ lựa chọn: tải xong model_dl::install thấy pet_model trùng thì đổi luôn.
        s.pet_model = id.clone();
        store::save_settings(&app, &s)?;
        tauri::async_runtime::spawn(crate::model_dl::install(app.clone(), id));
        return Err("downloading".into());
    }
    s.pet_model = id.clone();
    store::save_settings(&app, &s)?;
    let _ = app.emit_to("main", "model-chosen", id);
    Ok(())
}

/// Id model đóng gói còn khoá (menu Diện mạo hiện 🔒).
#[tauri::command]
pub fn models_locked(app: AppHandle) -> Vec<&'static str> {
    crate::models::locked(&store::load_collection(&app), &crate::model_dl::installed_ids(&app))
}

/// Nút "Tải về" / "Cập nhật" / "Thử lại" trên thẻ model. Tiến độ qua sự kiện
/// `model-install`; trả phiên bản đã cài hoặc mã lỗi (model_dl.rs).
#[tauri::command]
pub async fn model_install(app: AppHandle, id: String) -> Result<u32, String> {
    crate::model_dl::install(app, id).await
}

/// Món vừa có là model tải riêng → tải luôn, không bắt người dùng bấm thêm.
fn install_if_model(app: &AppHandle, item: &crate::collection::Item) {
    if item.cat == crate::collection::Category::Model {
        tauri::async_runtime::spawn(crate::model_dl::install(app.clone(), item.asset.to_string()));
    }
}

#[tauri::command]
pub async fn open_collection(app: AppHandle) {
    let _ = windows::open_collection(&app);
}

/// Nút × / Esc trên Bộ sưu tập: đóng hẳn (windows::LAZY, mở lại thì dựng mới).
#[tauri::command]
pub async fn collection_close(app: AppHandle) -> Result<(), String> {
    crate::windows::close_panel(&app, "collection");
    Ok(())
}

/// Bộ sưu tập vừa nạp xong: chỗ cần chỉ tới nếu nó được mở bằng
/// `windows::open_collection_at` lúc chưa có cửa sổ (sự kiện khi đó bị lỡ).
#[tauri::command]
pub fn collection_take_focus() -> Option<Value> {
    crate::windows::take_collection_focus()
}

/// Nút × / Esc trên thẻ dự báo.
#[tauri::command]
pub async fn weather_close(app: AppHandle) -> Result<(), String> {
    crate::windows::close_panel(&app, "weather");
    Ok(())
}

#[tauri::command]
pub async fn open_weather(app: AppHandle) {
    crate::windows::open_weather(&app);
}

/// Lý do hiệu ứng thời tiết không chạy được (rỗng = ổn), cho Cài đặt hiện ra.
#[tauri::command]
pub fn weather_fx_status() -> String {
    crate::fx::status()
}

/// Công tắc "nhân vật bám cạnh bảng": lưu và áp dụng ngay (không chờ Lưu).
#[tauri::command]
pub fn set_side_girls(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    s.side_girls = enabled;
    store::save_settings(&app, &s)?;
    crate::sidegirl::set_enabled(&app, enabled);
    // Giao diện Cài đặt theo bộ nhân vật (theme-snow.css) chỉ bật khi Bunny Lounge bật.
    let _ = app.emit("collection-changed", crate::collection::view(&app));
    Ok(())
}

#[tauri::command]
pub fn set_auto_flower(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    s.auto_flower = enabled;
    selection::set_auto_enabled(enabled);
    store::save_settings(&app, &s)
}

/// 🧩 Widget vẫn hiện khi bấm Win+D: áp dụng và lưu ngay (như các công tắc widget khác).
#[tauri::command]
pub fn show_desktop_set(app: AppHandle, on: bool) -> Result<(), String> {
    let mut s = store::load_settings(&app);
    s.widgets_over_desktop = on;
    store::save_settings(&app, &s)?;
    crate::show_desktop::set_enabled(on);
    Ok(())
}

/// Tên exe của app vừa bôi đen gần nhất (chỉ trong RAM), để Cài đặt gợi ý thêm vào
/// "Cách chép theo từng app". None = chưa bôi đen lần nào từ lúc mở app.
#[tauri::command]
pub fn flower_last_app() -> Option<String> {
    selection::last_app()
}

#[tauri::command]
pub fn autostart_status(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    if enabled {
        // Registry ghi đường dẫn exe đang chạy: bật từ bản dev thì Windows sẽ
        // mở target\debug (kèm cửa sổ console) thay vì bản đã cài.
        if cfg!(debug_assertions) {
            return Err("Bản dev (debug) không bật khởi động cùng Windows, hãy bật trong bản đã cài.".into());
        }
        manager.enable().map_err(|e| e.to_string())
    } else {
        // disable() xoá value trong registry. Máy mới cài chưa từng bật
        // autostart nên value không tồn tại → winreg trả về
        // "The system cannot find the file specified. (os error 2)".
        // Chỉ disable khi đang thực sự bật, và coi lỗi "không tìm thấy" là OK.
        if manager.is_enabled().unwrap_or(false) {
            match manager.disable() {
                Ok(()) => Ok(()),
                Err(e) => {
                    let msg = e.to_string();
                    if msg.contains("os error 2") || msg.contains("cannot find") {
                        Ok(())
                    } else {
                        Err(msg)
                    }
                }
            }
        } else {
            Ok(())
        }
    }
}

// Danh sách giọng cho ô chọn trong Cài đặt: [(id, nhãn)].
#[tauri::command]
pub async fn tts_voices(engine: String) -> Result<Vec<(String, String)>, String> {
    tauri::async_runtime::spawn_blocking(move || tts::list_voices(&engine))
        .await
        .map_err(|e| e.to_string())?
}

// Nút "Nghe thử": tổng hợp một câu mẫu, trả { mime, data(base64) }.
#[tauri::command]
pub async fn tts_preview(engine: String, voice: String, server: Option<String>, text: String) -> Result<Value, String> {
    let server = server.unwrap_or_default();
    let (audio, mime) =
        tauri::async_runtime::spawn_blocking(move || tts::synthesize(&engine, &voice, &server, &text))
            .await
            .map_err(|e| e.to_string())??;
    Ok(serde_json::json!({ "mime": mime, "data": tts::encode_audio(&audio) }))
}
