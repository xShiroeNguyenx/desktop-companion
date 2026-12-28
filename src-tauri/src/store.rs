// Local JSON persistence for settings and tasks, under the app config dir.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::chat::ChatMsg;

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    #[serde(default = "default_provider")]
    pub provider: String,
    /// Chỉ có trong RAM, đọc từ két hệ điều hành (secrets.rs). Đọc được từ
    /// settings.json của bản cũ để chuyển sang két, không bao giờ ghi ra.
    #[serde(default, skip_serializing)]
    pub api_key: String,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default, skip_serializing)]
    pub gemini_key: String,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
    /// Nhà cung cấp "chatgpt" (codex.rs): model của gói; rỗng = mặc định của Codex.
    #[serde(default)]
    pub chatgpt_model: String,
    /// Đã đăng nhập tài khoản ChatGPT chưa (codex.rs ghi sau mỗi lần hỏi Codex).
    /// Không có trên form Cài đặt: settings_set giữ nguyên giá trị cũ.
    #[serde(default)]
    pub chatgpt_signed_in: bool,
    #[serde(default = "default_target")]
    pub translate_target: String,
    /// Cửa sổ dịch nhanh: đoạn đã là `translate_target` thì dịch sang ngôn ngữ này
    /// (llm::alt_target).
    #[serde(default = "default_target_alt")]
    pub translate_alt: String,
    #[serde(default = "default_contexts")]
    pub contexts: Vec<String>,
    #[serde(default)]
    pub default_context: String,
    #[serde(default = "default_true")]
    pub auto_flower: bool,
    /// 🌸 Cách chép theo từng app, mỗi dòng "tên-app shift|skip|ctrl"
    /// (selection::parse_app_rules), xét trước danh sách terminal có sẵn.
    #[serde(default)]
    pub flower_apps: String,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_model_id")]
    pub pet_model: String,
    #[serde(default)]
    pub custom_models: Vec<CustomModel>,
    /// Phiên bản người dùng đã bấm "Bỏ qua bản này" ở hộp thoại cập nhật.
    /// Hộp thoại tự động lúc khởi động sẽ im lặng với đúng version này.
    #[serde(default)]
    pub skip_update_version: String,
    /// Pet tự lên tiếng sau ngần này phút không trò chuyện. 0 = tắt.
    #[serde(default = "default_proactive_minutes")]
    pub proactive_minutes: u32,
    /// Đọc thành tiếng: "off" | "windows" | "edge" | "server".
    #[serde(default = "default_tts_engine")]
    pub tts_engine: String,
    /// Id giọng WinRT; rỗng = giọng mặc định của Windows.
    #[serde(default)]
    pub tts_voice_windows: String,
    #[serde(default = "default_tts_voice_edge")]
    pub tts_voice_edge: String,
    /// Địa chỉ server giọng nói tự chạy (engine "server").
    #[serde(default = "default_tts_server_url")]
    pub tts_server_url: String,
    /// Tên/id giọng trên server đó; rỗng = giọng mặc định của server.
    #[serde(default)]
    pub tts_voice_server: String,

    // ── Bạn đồng hành (persona.rs) ──
    /// Tên người dùng đặt cho pet; rỗng = chưa đặt.
    #[serde(default)]
    pub pet_name: String,
    /// Tên của người dùng (tuỳ chọn), dùng khi nói tiếng Nhật / tiếng Anh.
    #[serde(default)]
    pub user_name: String,
    /// Xưng hô tiếng Việt: pet tự xưng / gọi người dùng.
    #[serde(default = "default_vi_self")]
    pub vi_self: String,
    #[serde(default = "default_vi_user")]
    pub vi_user: String,
    #[serde(default = "default_ja_honorific")]
    pub ja_honorific: String,
    /// "vi" | "ja" | "en": câu pet nói + ngôn ngữ trả lời chat.
    #[serde(default = "default_message_language")]
    pub message_language: String,
    /// Menu Âm thanh → 🔇 Tắt tiếng (pet_command "setMuted"): không hiệu ứng âm
    /// thanh, không nhạc nền, không đọc thành tiếng. Không có trên form Cài đặt:
    /// settings_set giữ nguyên giá trị cũ.
    #[serde(default)]
    pub muted: bool,
    /// Đã xin đặt tên mấy lần, lần cuối lúc nào (giây unix). Không có trên form
    /// Cài đặt: settings_set giữ nguyên giá trị cũ.
    #[serde(default)]
    pub name_asks: u32,
    #[serde(default)]
    pub name_asked_at: u64,
    /// Đã hỏi "nên gọi bạn là gì" sau lần đặt tên đầu chưa.
    #[serde(default)]
    pub address_asked: bool,
    /// 🧠 Trí nhớ dài hạn (memory_store.rs): ghi điều người dùng kể và gửi kèm khi chat.
    #[serde(default)]
    pub memory_on: bool,
    /// Đã hỏi "em nhớ nhé?" chưa. Không có trên form Cài đặt.
    #[serde(default)]
    pub memory_asked: bool,
    /// Click-through của pet (bật / tắt ở tray, click_through.rs). Không có trên form
    /// Cài đặt: settings_set giữ nguyên giá trị cũ.
    #[serde(default)]
    pub click_through: bool,

    // ── Nhắc nhở (reminders.rs) ── phút ngồi máy liên tục; 0 = tắt.
    #[serde(default = "default_remind_eyes")]
    pub remind_eyes_min: u32,
    #[serde(default = "default_remind_hourly")]
    pub remind_water_min: u32,
    #[serde(default = "default_remind_hourly")]
    pub remind_stand_min: u32,
    /// Hai câu pet tự nói cách nhau tối thiểu bao nhiêu phút.
    #[serde(default = "default_quiet_gap")]
    pub quiet_gap_min: u32,
    /// Hạn chót tới mà pet đang ẩn / đang trình chiếu → thông báo Windows.
    #[serde(default = "default_true")]
    pub due_toast: bool,
    /// "Bunny Lounge": nhân vật bám cạnh bảng Cài đặt / Công việc (sidegirl.rs).
    /// Mặc định tắt, người dùng tự bật.
    #[serde(default)]
    pub side_girls: bool,

    // ── Nhận biết máy tính (awareness.rs, Phase 11) ──
    /// Rời máy ngần này phút thì pet ngủ gật. 0 = tắt.
    #[serde(default = "default_sleepy_idle")]
    pub sleepy_idle_min: u32,
    /// Chào khi quay lại sau ≥ 10 phút vắng.
    #[serde(default = "default_true")]
    pub welcome_back: bool,
    /// Im lặng khi đang trình chiếu / toàn màn hình.
    #[serde(default = "default_true")]
    pub quiet_fullscreen: bool,
    /// Cảnh báo CPU / RAM cao. Mặc định TẮT; tắt thì không lấy mẫu gì cả.
    #[serde(default)]
    pub sysmon_enabled: bool,
    /// Nhắc pin yếu (chưa cắm sạc) và ổ hệ thống sắp đầy (power_warn.rs). Mặc định bật.
    #[serde(default = "default_true")]
    pub low_warn: bool,
    #[serde(default = "default_warn_pct")]
    pub cpu_warn_pct: u32,
    #[serde(default = "default_warn_pct")]
    pub ram_warn_pct: u32,

    // ── Phiên Tập trung (focus.rs) ──
    #[serde(default = "default_focus_min")]
    pub focus_min: u32,
    #[serde(default = "default_break_min")]
    pub break_min: u32,

    // ── Thân thiết (bond.rs, Phase 12) ──
    /// Ngày sinh người dùng dạng "MM-DD" (không có năm). Rỗng = không nhập.
    #[serde(default)]
    pub birthday: String,

    // ── Hiệu ứng thời tiết toàn màn hình (fx.rs, PLAN.md 13) ──
    /// "off" | "manual" (Phase 15–16 thêm "season", "live"). Mặc định TẮT.
    #[serde(default = "default_weather_mode")]
    pub weather_mode: String,
    /// Loại hiệu ứng chọn tay: "rain" | "snow" | "sakura" | "leaves".
    #[serde(default = "default_weather_manual")]
    pub weather_manual: String,
    /// "light" | "medium" | "heavy".
    #[serde(default = "default_weather_intensity")]
    pub weather_intensity: String,
    /// Dừng hiệu ứng khi máy đang chạy pin.
    #[serde(default = "default_true")]
    pub weather_pause_battery: bool,
    /// Phím tắt bật / tắt nhanh hiệu ứng (lối thoát khẩn). Rỗng = không dùng.
    #[serde(default = "default_weather_shortcut")]
    pub weather_shortcut: String,
    /// Pet nói một câu khi thời tiết đổi (và khi vừa bật hiệu ứng).
    #[serde(default = "default_true")]
    pub weather_talk: bool,
    /// Chế độ trước lần tắt gần nhất, để phím tắt / tray bật lại đúng chế độ đó.
    #[serde(default = "default_weather_last_mode")]
    pub weather_last_mode: String,
    /// Thành phố người dùng tự chọn (tên hiển thị + toạ độ). Rỗng = chưa chọn.
    /// Chỉ lưu trên máy; thứ duy nhất gửi đi là toạ độ tới Open-Meteo.
    #[serde(default)]
    pub weather_city: String,
    #[serde(default)]
    pub weather_lat: f64,
    #[serde(default)]
    pub weather_lon: f64,
    /// "c" | "f".
    #[serde(default = "default_weather_units")]
    pub weather_units: String,
    /// Chớp khi có dông (chế độ thời tiết thật). Mặc định TẮT (an toàn ánh sáng).
    #[serde(default)]
    pub weather_lightning: bool,
    /// Widget thời tiết ghim trên desktop (weather_net.rs, cửa sổ "pin-weather").
    #[serde(default)]
    pub weather_pin: bool,
    #[serde(default)]
    pub weather_pin_pos: Option<(i32, i32)>,
    #[serde(default)]
    pub weather_pin_top: bool,
    /// "small" | "large".
    #[serde(default = "default_weather_pin_size")]
    pub weather_pin_size: String,
    /// Lịch tháng ghim trên desktop (calendar_pin.rs, cửa sổ "pin-calendar").
    #[serde(default)]
    pub calendar_pin: bool,
    #[serde(default)]
    pub calendar_pin_pos: Option<(i32, i32)>,
    /// Mặc định luôn nổi: lịch để liếc nhanh, nằm dưới cửa sổ khác thì ít ai thấy.
    #[serde(default = "default_true")]
    pub calendar_pin_top: bool,
    /// Pet nói về ngày lễ, Rằm, mùng 1 (hôm nay và nhắc trước một hôm).
    #[serde(default = "default_true")]
    pub calendar_talk: bool,
    /// Đồng hồ ghim (clock_pin.rs).
    #[serde(default)]
    pub clock_pin: crate::pin_widget::PinState,
    /// Đồng hồ thêm (tên múi giờ IANA, tối đa 2), ngoài giờ máy.
    #[serde(default)]
    pub clock_zones: Vec<String>,
    /// Widget Thông số máy ghim (sysmon_pin.rs).
    #[serde(default)]
    pub sysmon_pin: crate::pin_widget::PinState,
    /// Widget 🛰 Theo dõi website ghim (monitor_pin.rs).
    #[serde(default)]
    pub monitor_pin: crate::pin_widget::PinState,
    /// Widget 🐠 Bể cá ghim (aquarium_pin.rs).
    #[serde(default)]
    pub aquarium_pin: crate::pin_widget::PinState,
    /// Bể cá cỡ lớn (300 × 280) thay vì nhỏ (300 × 170).
    #[serde(default)]
    pub aquarium_big: bool,
    /// 🐠 Bể cá full: cá bơi trên hình nền màn hình chính (aquarium_full.rs).
    #[serde(default)]
    pub aquarium_full: bool,
    /// Lúc bật full, widget bể có đang ghim không (tắt full thì ghim lại).
    #[serde(default)]
    pub aquarium_full_widget: bool,
    /// 🖼 Hình nền desktop (wallpaper.rs) và 🎬 hình nền động (wallpaper_live.rs).
    #[serde(default)]
    pub wallpaper: crate::wallpaper::WallSettings,
    /// Kiểm các site mỗi bao nhiêu phút (monitor::INTERVALS).
    #[serde(default = "default_monitor_interval")]
    pub monitor_interval_min: u32,
    /// 🔎 Ô mở nhanh (launcher.rs): phím tắt, rỗng = tắt.
    #[serde(default = "default_launcher_hotkey")]
    pub launcher_hotkey: String,
    /// 📸 Chụp màn hình (shot.rs): phím tắt, rỗng = tắt.
    #[serde(default = "default_shot_hotkey")]
    pub shot_hotkey: String,
    /// 🔎 Ngôn ngữ đọc chữ trong ảnh (ocr.rs): mã như "ja", rỗng = tự chọn trong các gói đã cài.
    #[serde(default)]
    pub shot_ocr_lang: String,
    /// 🤖 Đọc chữ trong ảnh bằng AI (ocr.rs): "ask" (mặc định: Windows đọc trước, không
    /// được thì mời) | "always" | "never". Ảnh chỉ rời máy khi mục này cho phép.
    #[serde(default = "default_shot_ocr_ai")]
    pub shot_ocr_ai: String,
    /// 📋 Lịch sử clipboard (clips.rs): mặc định tắt, người dùng tự bật.
    #[serde(default)]
    pub clips_enabled: bool,
    #[serde(default = "default_clips_hotkey")]
    pub clips_hotkey: String,
    /// Giữ bao nhiêu mục (clip_history::clean_items), bao nhiêu ngày (0 = không xoá theo ngày).
    #[serde(default = "default_clips_max")]
    pub clips_max: u32,
    #[serde(default = "default_clips_days")]
    pub clips_days: u32,
    #[serde(default = "default_true")]
    pub clips_images: bool,
    #[serde(default)]
    pub clips_clear_exit: bool,
    /// App không ghi, mỗi dòng một tên exe.
    #[serde(default)]
    pub clips_block: String,
    /// "google" | "duckduckgo" | "bing".
    #[serde(default = "default_search_engine")]
    pub search_engine: String,
    /// Bang tự thêm, mỗi dòng "!key URL-có-{q}" (launcher::parse_bangs).
    #[serde(default)]
    pub custom_bangs: String,
    /// 🧩 Widget ghim vẫn hiện khi bấm Win+D (show_desktop.rs).
    #[serde(default = "default_true")]
    pub widgets_over_desktop: bool,
    /// 🐠 Cá đói khi lâu không cho ăn: bơi chậm, Miu nhắc (aquarium::hunger).
    #[serde(default = "default_true")]
    pub fish_hunger: bool,
    /// ❓ Đã tự mở hướng dẫn nhanh (tour.rs). Thiếu trong file = true: người nâng cấp
    /// từ bản cũ không bị hiện hướng dẫn; chỉ cài mới (Settings::default) mới là false.
    #[serde(default = "default_true")]
    pub tour_done: bool,
}

fn default_monitor_interval() -> u32 {
    crate::monitor::DEFAULT_INTERVAL
}
fn default_shot_ocr_ai() -> String {
    "ask".into()
}

fn default_shot_hotkey() -> String {
    crate::shot::DEFAULT_HOTKEY.into()
}

fn default_launcher_hotkey() -> String {
    crate::launcher::DEFAULT_HOTKEY.into()
}
fn default_clips_hotkey() -> String {
    crate::clip_history::DEFAULT_HOTKEY.into()
}
fn default_clips_max() -> u32 {
    200
}
fn default_clips_days() -> u32 {
    7
}
fn default_search_engine() -> String {
    "google".into()
}

fn default_weather_units() -> String {
    "c".into()
}
fn default_weather_pin_size() -> String {
    "small".into()
}

fn default_weather_last_mode() -> String {
    "manual".into()
}

fn default_weather_mode() -> String {
    "off".into()
}
fn default_weather_manual() -> String {
    "rain".into()
}
fn default_weather_intensity() -> String {
    "medium".into()
}
fn default_weather_shortcut() -> String {
    "Ctrl+Alt+W".into()
}

fn default_sleepy_idle() -> u32 {
    10
}
fn default_warn_pct() -> u32 {
    90
}
fn default_focus_min() -> u32 {
    25
}
fn default_break_min() -> u32 {
    5
}

fn default_remind_eyes() -> u32 {
    45
}
fn default_remind_hourly() -> u32 {
    60
}
fn default_quiet_gap() -> u32 {
    10
}

fn default_vi_self() -> String {
    "em".to_string()
}
fn default_vi_user() -> String {
    "anh".to_string()
}
fn default_ja_honorific() -> String {
    "さん".to_string()
}
fn default_message_language() -> String {
    "vi".to_string()
}

fn default_tts_engine() -> String {
    "off".to_string()
}
fn default_tts_voice_edge() -> String {
    "vi-VN-HoaiMyNeural".to_string()
}
fn default_tts_server_url() -> String {
    crate::tts::DEFAULT_SERVER_URL.to_string()
}

fn default_proactive_minutes() -> u32 {
    60
}

fn default_hotkey() -> String {
    "Ctrl+Shift+Space".to_string()
}

// A Live2D model loaded from a user-chosen folder on disk.
#[derive(Serialize, Deserialize, Clone)]
pub struct CustomModel {
    pub id: String,    // unique id, e.g. "custom-<n>"
    pub name: String,  // display name (folder name)
    pub dir: String,   // absolute folder path
    pub entry: String, // model3.json filename within dir
}

fn default_contexts() -> Vec<String> {
    vec![
        "Chat công việc, dịch trang trọng và lịch sự".to_string(),
        "Tin nhắn thường ngày, dịch tự nhiên thân mật".to_string(),
        "Tài liệu kỹ thuật, giữ nguyên thuật ngữ chuyên ngành".to_string(),
    ]
}

fn default_provider() -> String {
    "anthropic".to_string()
}
fn default_model() -> String {
    "claude-haiku-4-5-20251001".to_string()
}
fn default_gemini_model() -> String {
    "gemini-2.0-flash".to_string()
}
fn default_target() -> String {
    "vi".to_string()
}
fn default_target_alt() -> String {
    "en".to_string()
}
fn default_true() -> bool {
    true
}
fn default_model_id() -> String {
    "hiyori".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: default_provider(),
            api_key: String::new(),
            model: default_model(),
            gemini_key: String::new(),
            gemini_model: default_gemini_model(),
            chatgpt_model: String::new(),
            chatgpt_signed_in: false,
            translate_target: default_target(),
            translate_alt: default_target_alt(),
            contexts: default_contexts(),
            default_context: String::new(),
            auto_flower: true,
            flower_apps: String::new(),
            hotkey: default_hotkey(),
            pet_model: default_model_id(),
            custom_models: Vec::new(),
            skip_update_version: String::new(),
            proactive_minutes: default_proactive_minutes(),
            tts_engine: default_tts_engine(),
            tts_voice_windows: String::new(),
            tts_voice_edge: default_tts_voice_edge(),
            tts_server_url: default_tts_server_url(),
            tts_voice_server: String::new(),
            pet_name: String::new(),
            user_name: String::new(),
            vi_self: default_vi_self(),
            vi_user: default_vi_user(),
            ja_honorific: default_ja_honorific(),
            message_language: default_message_language(),
            muted: false,
            name_asks: 0,
            name_asked_at: 0,
            address_asked: false,
            memory_on: false,
            memory_asked: false,
            click_through: false,
            remind_eyes_min: default_remind_eyes(),
            remind_water_min: default_remind_hourly(),
            remind_stand_min: default_remind_hourly(),
            quiet_gap_min: default_quiet_gap(),
            due_toast: true,
            side_girls: false,
            sleepy_idle_min: default_sleepy_idle(),
            welcome_back: true,
            quiet_fullscreen: true,
            sysmon_enabled: false,
            low_warn: true,
            cpu_warn_pct: default_warn_pct(),
            ram_warn_pct: default_warn_pct(),
            focus_min: default_focus_min(),
            break_min: default_break_min(),
            birthday: String::new(),
            weather_mode: default_weather_mode(),
            weather_manual: default_weather_manual(),
            weather_intensity: default_weather_intensity(),
            weather_pause_battery: true,
            weather_shortcut: default_weather_shortcut(),
            weather_talk: true,
            weather_last_mode: default_weather_last_mode(),
            weather_city: String::new(),
            weather_lat: 0.0,
            weather_lon: 0.0,
            weather_units: default_weather_units(),
            weather_lightning: false,
            weather_pin: false,
            weather_pin_pos: None,
            weather_pin_top: false,
            weather_pin_size: default_weather_pin_size(),
            calendar_pin: false,
            calendar_pin_pos: None,
            calendar_pin_top: true,
            calendar_talk: true,
            clock_pin: Default::default(),
            clock_zones: Vec::new(),
            sysmon_pin: Default::default(),
            monitor_pin: Default::default(),
            aquarium_pin: Default::default(),
            aquarium_big: false,
            aquarium_full: false,
            aquarium_full_widget: false,
            wallpaper: Default::default(),
            monitor_interval_min: default_monitor_interval(),
            launcher_hotkey: default_launcher_hotkey(),
            shot_hotkey: default_shot_hotkey(),
            shot_ocr_lang: String::new(),
            shot_ocr_ai: default_shot_ocr_ai(),
            clips_enabled: false,
            clips_hotkey: default_clips_hotkey(),
            clips_max: default_clips_max(),
            clips_days: default_clips_days(),
            clips_images: true,
            clips_clear_exit: false,
            clips_block: String::new(),
            search_engine: default_search_engine(),
            custom_bangs: String::new(),
            widgets_over_desktop: true,
            fish_hunger: true,
            tour_done: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub created_at: String,
    /// Mốc hoàn thành (millis). Rỗng khi việc chưa xong — bỏ tick thì xoá đi.
    #[serde(default)]
    pub done_at: String,
    /// Đang ghim lên màn hình desktop thành một tờ note (xem pins.rs).
    #[serde(default)]
    pub pinned: bool,
    /// Vị trí tờ note (physical px, toạ độ màn hình). None = chưa kéo lần nào.
    #[serde(default)]
    pub pin_pos: Option<(i32, i32)>,
    /// Tờ note luôn nổi trên mọi cửa sổ thay vì nằm trên desktop.
    #[serde(default)]
    pub pin_top: bool,
    /// Hạn chót (millis UTC). Rỗng = không có hạn.
    #[serde(default)]
    pub due_at: String,
    /// Mốc nhắc hạn chót đã nói gần nhất (reminders::Stage::rank). Đổi hạn thì về 0.
    #[serde(default)]
    pub reminded: u8,
    /// Nhắc trước hạn bao nhiêu ngày (7 giờ sáng ngày đó), xa trước gần sau, vd. [7, 1].
    /// Rỗng = chỉ nhắc các mốc thường. Đặt ở lịch ghim (reminders::early_due).
    #[serde(default)]
    pub remind_days: Vec<u32>,
    /// Các mốc nhắc sớm đã nói (số ngày). Đổi hạn hay đổi `remind_days` thì xoá.
    #[serde(default)]
    pub early_said: Vec<u32>,
}

fn config_dir(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("settings.json"))
}

fn chat_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("chat_history.bin"))
}

/// Chỗ cũ, chữ thường (trước v0.13.1).
fn chat_path_plain(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("chat_history.json"))
}

fn tasks_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("tasks.json"))
}

/// Dấu trong settings.json: file đã qua lần đổi phím chụp mặc định sang Print Screen.
const PRTSC_MARK: &str = "shot_hotkey_prtsc";

/// Đọc settings.json. File ghi bởi bản cũ (chưa có dấu) mà phím chụp vẫn là mặc định cũ thì
/// chuyển sang mặc định mới; phím tự chọn hoặc đã tắt thì giữ. Có dấu rồi thì ai đặt lại
/// Ctrl+Alt+X cũng được tôn trọng.
fn parse_settings(raw: &str) -> Option<Settings> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let marked = value.get(PRTSC_MARK).is_some();
    let mut s: Settings = serde_json::from_value(value).ok()?;
    if !marked && s.shot_hotkey.eq_ignore_ascii_case(crate::shot::OLD_DEFAULT_HOTKEY) {
        s.shot_hotkey = default_shot_hotkey();
    }
    Some(s)
}

pub fn load_settings(app: &AppHandle) -> Settings {
    let mut s: Settings = settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| parse_settings(&raw))
        .unwrap_or_default();
    // Trong file chỉ còn key ở bản cũ (hoặc két không nhận): secrets chuyển / giữ.
    s.api_key = crate::secrets::get("api_key", &s.api_key).value;
    s.gemini_key = crate::secrets::get("gemini_key", &s.gemini_key).value;
    s
}

pub fn save_settings(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app).ok_or("no config dir")?;
    let mut value = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    // Key két không nhận: ghi lại chỗ cũ, bỏ đi thì người dùng mất key.
    if let Some(obj) = value.as_object_mut() {
        obj.insert(PRTSC_MARK.into(), true.into());
        for (field, key) in crate::secrets::plaintext_fallback() {
            obj.insert(field.to_string(), key.into());
        }
    }
    let json = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Bản cũ để API key dạng chữ trong settings.json: chuyển sang két rồi ghi lại
/// file không còn key. Gọi một lần lúc khởi động.
pub fn migrate_secrets(app: &AppHandle) {
    let raw = settings_path(app).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let Ok(serde_json::Value::Object(obj)) = serde_json::from_str::<serde_json::Value>(&raw) else { return };
    let has_plain = crate::secrets::FIELDS
        .iter()
        .any(|(f, _)| obj.get(*f).and_then(|v| v.as_str()).is_some_and(|v| !v.trim().is_empty()));
    if !has_plain {
        return;
    }
    let settings = load_settings(app);
    match save_settings(app, &settings) {
        Ok(()) if crate::secrets::plaintext_fallback().is_empty() => {
            eprintln!("[secrets] đã chuyển API key từ settings.json vào két hệ điều hành");
        }
        Ok(()) => eprintln!("[secrets] két không nhận, API key vẫn nằm trong settings.json"),
        Err(e) => eprintln!("[secrets] chưa ghi lại được settings.json: {e}"),
    }
}

/// Lưu Cài đặt (PLAN.md 15.1 A1): form chỉ gửi các trường nó có, trường không
/// có trong `patch` giữ giá trị cũ. Nhờ vậy trường mới (đổi ở widget, menu pet…)
/// không cần ai nhớ chép lại. Key lạ hay sai kiểu thì báo lỗi, không lưu ngầm.
/// API key không đi qua đây (secrets::set).
pub fn merge_patch(old: &Settings, patch: &serde_json::Map<String, serde_json::Value>) -> Result<Settings, String> {
    let mut value = serde_json::to_value(old).map_err(|e| e.to_string())?;
    let obj = value.as_object_mut().ok_or("settings không phải object")?;
    for (k, v) in patch {
        if !obj.contains_key(k) {
            return Err(format!("Cài đặt không có trường \"{k}\"."));
        }
        obj.insert(k.clone(), v.clone());
    }
    let mut merged: Settings = serde_json::from_value(value).map_err(|e| format!("Cài đặt sai kiểu dữ liệu: {e}"))?;
    // Không serialize nên không có trong `value`: lấy lại từ bản cũ.
    merged.api_key = old.api_key.clone();
    merged.gemini_key = old.gemini_key.clone();
    Ok(merged)
}

pub fn load_tasks(app: &AppHandle) -> Vec<Task> {
    tasks_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_tasks(app: &AppHandle, tasks: &[Task]) -> Result<(), String> {
    let path = tasks_path(app).ok_or("no config dir")?;
    let json = serde_json::to_string_pretty(tasks).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    // Lịch ghim có chấm hạn chót của task: mọi lần ghi tasks.json đều báo nó.
    crate::calendar_pin::tasks_changed(app);
    Ok(())
}

// Bảng Tasks, chat, và các tờ note ghim cùng ghi tasks.json từ nhiều luồng.
// Đọc-sửa-ghi phải nằm trọn trong khoá, nếu không lần ghi sau đè mất lần trước.
static TASKS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Đọc tasks, cho `f` sửa, rồi ghi lại — trong một khoá.
pub fn update_tasks<R>(app: &AppHandle, f: impl FnOnce(&mut Vec<Task>) -> R) -> Result<R, String> {
    let _guard = TASKS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut tasks = load_tasks(app);
    let out = f(&mut tasks);
    save_tasks(app, &tasks)?;
    Ok(out)
}

// ─── notes.json (bảng Ghi chú, notes.rs) ─────────────────────────────────────

fn notes_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("notes.json"))
}

static NOTES_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Đọc một danh sách JSON (notes.json, events.json). File thiếu → rỗng. File có
/// mà không đọc được (hỏng / sửa tay sai) thì báo lỗi, KHÔNG coi là rỗng: khác
/// tasks.json, ở đây toàn dữ liệu người dùng tự gõ, ghi đè lên file hỏng là mất sạch.
fn read_list<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<Vec<T>, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| {
            let bak = backup_path(path);
            let hint = if bak.exists() {
                format!(" Có bản sao lưu lần ghi trước: {}. Tắt app, đổi tên nó thành {name} để khôi phục.", bak.display())
            } else {
                String::new()
            };
            format!("{name} bị hỏng, app không ghi đè để giữ dữ liệu ({e}). File: {}.{hint}", path.display())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Không đọc được {name}: {e}")),
    }
}

/// "notes.json" → "notes.json.bak".
fn backup_path(path: &std::path::Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// Ghi danh sách người dùng tự gõ (notes.json, events.json) cho an toàn:
/// bản đang có (đã đọc được, tức là còn tốt) chép sang .bak trước, rồi ghi vào
/// file tạm và đổi tên đè lên, để mất điện giữa chừng không để lại file cụt.
fn write_list<T: Serialize>(path: &std::path::Path, list: &[T]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    if path.exists() {
        std::fs::copy(path, backup_path(path)).map_err(|e| format!("Không sao lưu được trước khi ghi: {e}"))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn read_notes(path: &std::path::Path) -> Result<Vec<crate::notes::Note>, String> {
    read_list(path)
}

pub fn load_notes(app: &AppHandle) -> Result<Vec<crate::notes::Note>, String> {
    read_notes(&notes_path(app).ok_or("no config dir")?)
}

/// Đọc notes.json, cho `f` sửa, ghi lại — trong một khoá. File hỏng thì không
/// ghi; không đổi thì không ghi (để .bak không bị đè bằng chính bản hiện tại).
pub fn update_notes<R>(
    app: &AppHandle,
    f: impl FnOnce(&mut Vec<crate::notes::Note>) -> R,
) -> Result<R, String> {
    let _guard = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = notes_path(app).ok_or("no config dir")?;
    let mut notes = read_notes(&path)?;
    let before = notes.clone();
    let out = f(&mut notes);
    if notes == before {
        return Ok(out);
    }
    write_list(&path, &notes)?;
    Ok(out)
}

// ─── monitors.json (🛰 Theo dõi website) & bookmarks.json (🔖) ──────────────────
// Danh sách người dùng tự nhập: cùng cách đọc / ghi an toàn với notes.json.

static MONITORS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static BOOKMARKS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load_monitors(app: &AppHandle) -> Result<Vec<crate::monitor::Site>, String> {
    read_list(&config_dir(app).ok_or("no config dir")?.join("monitors.json"))
}

pub fn update_monitors<R>(app: &AppHandle, f: impl FnOnce(&mut Vec<crate::monitor::Site>) -> R) -> Result<R, String> {
    let _guard = MONITORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_dir(app).ok_or("no config dir")?.join("monitors.json");
    let mut list: Vec<crate::monitor::Site> = read_list(&path)?;
    let before = list.clone();
    let out = f(&mut list);
    if list != before {
        write_list(&path, &list)?;
    }
    Ok(out)
}

pub fn load_bookmarks(app: &AppHandle) -> Result<Vec<crate::bookmarks::Bookmark>, String> {
    read_list(&config_dir(app).ok_or("no config dir")?.join("bookmarks.json"))
}

pub fn update_bookmarks<R>(app: &AppHandle, f: impl FnOnce(&mut Vec<crate::bookmarks::Bookmark>) -> R) -> Result<R, String> {
    let _guard = BOOKMARKS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_dir(app).ok_or("no config dir")?.join("bookmarks.json");
    let mut list: Vec<crate::bookmarks::Bookmark> = read_list(&path)?;
    let before = list.clone();
    let out = f(&mut list);
    if list != before {
        write_list(&path, &list)?;
    }
    Ok(out)
}

// ─── events.json (sự kiện lịch, events.rs) ───────────────────────────────────

fn events_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("events.json"))
}

static EVENTS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load_events(app: &AppHandle) -> Result<Vec<crate::events::CalEvent>, String> {
    read_list(&events_path(app).ok_or("no config dir")?)
}

/// Đọc events.json, cho `f` sửa, ghi lại — trong một khoá (bảng lịch và luồng
/// nhắc của pet cùng ghi). File hỏng thì không ghi. Không đổi thì không ghi.
pub fn update_events<R>(
    app: &AppHandle,
    f: impl FnOnce(&mut Vec<crate::events::CalEvent>) -> R,
) -> Result<R, String> {
    let _guard = EVENTS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = events_path(app).ok_or("no config dir")?;
    let mut list: Vec<crate::events::CalEvent> = read_list(&path)?;
    let before = list.clone();
    let out = f(&mut list);
    if list == before {
        return Ok(out);
    }
    write_list(&path, &list)?;
    crate::calendar_pin::events_changed(app);
    Ok(out)
}

fn bond_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("bond.json"))
}

static BOND_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Mức thân thiết (bond.rs). File thiếu hoặc hỏng → bắt đầu lại từ đầu, không lỗi.
/// Đường dẫn file trong thư mục cấu hình của app (cache thời tiết…).
pub fn config_file(app: &AppHandle, name: &str) -> Option<PathBuf> {
    Some(config_dir(app)?.join(name))
}

pub fn load_bond(app: &AppHandle) -> crate::bond::Bond {
    bond_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Đọc bond.json, cho `f` sửa, ghi lại — trong một khoá (nhiều luồng cùng cộng điểm).
pub fn update_bond<R>(app: &AppHandle, f: impl FnOnce(&mut crate::bond::Bond) -> R) -> Result<R, String> {
    let _guard = BOND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut b = load_bond(app);
    let before = b.clone();
    let out = f(&mut b);
    // Lượt 30 giây nào cũng cộng "có mặt" (thường là 0 điểm): không đổi thì khỏi ghi file.
    if b == before {
        return Ok(out);
    }
    let path = bond_path(app).ok_or("no config dir")?;
    let json = serde_json::to_string_pretty(&b).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(out)
}

// ─── stats.json (thống kê tuần, stats.rs) ───────────────────────────────────

static STATS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// File thiếu hoặc hỏng → bắt đầu đếm lại, không lỗi.
pub fn load_stats(app: &AppHandle) -> crate::stats::Stats {
    config_file(app, "stats.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Đọc stats.json, cho f sửa, ghi lại, trong một khoá như update_bond.
pub fn update_stats(app: &AppHandle, f: impl FnOnce(&mut crate::stats::Stats)) -> Result<(), String> {
    let _guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = load_stats(app);
    f(&mut s);
    let path = config_file(app, "stats.json").ok_or("no config dir")?;
    let json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

// ─── focus.json (phiên Tập trung đang chạy, focus.rs) ────────────────────────

/// Phiên đang chạy lúc tắt app. Không có file / hỏng → không có phiên.
pub fn load_focus(app: &AppHandle) -> crate::focus::Session {
    config_file(app, "focus.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Ghi phiên mỗi lần đổi pha; hết phiên thì xoá file.
pub fn save_focus(app: &AppHandle, s: &crate::focus::Session) -> Result<(), String> {
    let path = config_file(app, "focus.json").ok_or("no config dir")?;
    if !s.active() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

// ─── collection.json (kẹo + đồ đã mở, collection.rs) ─────────────────────────
// Cố ý KHÔNG nằm trong Settings: settings_set chép lại các trường không có trên
// form từ bản cũ, thêm trường mà quên là mất đồ đã mở. Cùng khuôn với bond.json.

fn collection_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("collection.json"))
}

static COLLECTION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// File thiếu hoặc hỏng → bộ sưu tập trống, không lỗi.
pub fn load_collection(app: &AppHandle) -> crate::collection::Collection {
    let mut c = collection_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<crate::collection::Collection>(&raw).ok())
        .map(|mut c| {
            // Bảng giá cũ → nhân kẹo 10 (ghi lại ở lần update_collection kế tiếp).
            crate::collection::migrate(&mut c);
            c
        })
        .unwrap_or_default();
    // 🎁 Quà 20 lượt quay, một lần trong đời (cả người dùng cũ lẫn mới). Như migrate:
    // ghi xuống ở lần update_collection kế tiếp; tới lúc đó lần nạp nào cũng tặng y hệt.
    crate::gacha::grant_gift(&mut c);
    c
}

/// Đọc collection.json, cho `f` sửa, ghi lại — trong một khoá. Không đổi thì không ghi.
pub fn update_collection<R>(
    app: &AppHandle,
    f: impl FnOnce(&mut crate::collection::Collection) -> R,
) -> Result<R, String> {
    let _guard = COLLECTION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = load_collection(app);
    let before = c.clone();
    let out = f(&mut c);
    if c == before {
        return Ok(out);
    }
    let path = collection_path(app).ok_or("no config dir")?;
    let json = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(out)
}

// ─── aquarium.json (🐠 bể cá, aquarium.rs) ───────────────────────────────────
// File riêng như collection.json. Hỏng / thiếu → bể mới (tặng lại cá vàng).

static AQUARIUM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load_aquarium(app: &AppHandle) -> crate::aquarium::Aquarium {
    config_file(app, "aquarium.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Đọc aquarium.json, cho `f` sửa, ghi lại, trong một khoá. Không đổi thì không ghi.
pub fn update_aquarium<R>(
    app: &AppHandle,
    f: impl FnOnce(&mut crate::aquarium::Aquarium) -> R,
) -> Result<R, String> {
    let _guard = AQUARIUM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = load_aquarium(app);
    let before = a.clone();
    let out = f(&mut a);
    if a == before {
        return Ok(out);
    }
    let path = config_file(app, "aquarium.json").ok_or("no config dir")?;
    let json = serde_json::to_string_pretty(&a).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(out)
}

fn pin_avatar_path(app: &AppHandle) -> Option<PathBuf> {
    Some(config_dir(app)?.join("pin_avatar.png"))
}

/// Ảnh mặt nhân vật trên đầu cây ghim (PNG). None = chưa chụp lần nào.
pub fn load_pin_avatar(app: &AppHandle) -> Option<Vec<u8>> {
    std::fs::read(pin_avatar_path(app)?).ok()
}

/// Model Live2D của ảnh đang lưu, để đổi model thì chụp lại.
pub fn load_pin_avatar_model(app: &AppHandle) -> String {
    pin_avatar_path(app)
        .and_then(|p| std::fs::read_to_string(p.with_extension("model")).ok())
        .unwrap_or_default()
}

pub fn save_pin_avatar(app: &AppHandle, png: &[u8], model: &str) -> Result<(), String> {
    let path = pin_avatar_path(app).ok_or("no config dir")?;
    std::fs::write(&path, png).map_err(|e| e.to_string())?;
    std::fs::write(path.with_extension("model"), model).map_err(|e| e.to_string())
}

// Lịch sử Quick Chat (chỉ nằm trên máy, xoá được từ khung chat).
/// Két không mở được file lịch sử chat: phiên này chỉ giữ trong RAM, không ghi đè file.
static CHAT_LOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const CHAT_KIND: &str = "chat";

/// Lịch sử chat, mã hoá (sealed.rs). Bản trước v0.13.1 để chữ thường trong
/// chat_history.json: đọc một lần, ghi sang file mới rồi mới xoá.
pub fn load_chat(app: &AppHandle) -> Vec<ChatMsg> {
    let (Some(path), Some(old)) = (chat_path(app), chat_path_plain(app)) else { return Vec::new() };
    read_chat(&path, &old)
}

fn read_chat(path: &std::path::Path, old: &std::path::Path) -> Vec<ChatMsg> {
    use crate::sealed::Load;
    match crate::sealed::load(path, CHAT_KIND) {
        Load::Data(raw) => {
            let _ = std::fs::remove_file(old);
            serde_json::from_slice(&raw).unwrap_or_default()
        }
        Load::Missing => {
            let msgs: Vec<ChatMsg> = std::fs::read_to_string(old)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            if !msgs.is_empty() {
                if let Err(e) = write_chat(path, old, &msgs) {
                    eprintln!("[chat] chưa mã hoá được lịch sử cũ, giữ nguyên file: {e}");
                }
            }
            msgs
        }
        Load::Locked(e) => {
            eprintln!("[chat] chưa mở được lịch sử: {e}");
            CHAT_LOCKED.store(true, std::sync::atomic::Ordering::SeqCst);
            Vec::new()
        }
        Load::Broken => {
            eprintln!("[chat] lịch sử không mở được, đã cất sang bên");
            Vec::new()
        }
    }
}

pub fn save_chat(app: &AppHandle, msgs: &[ChatMsg]) -> Result<(), String> {
    if CHAT_LOCKED.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("két đang khoá, chỉ giữ trong bộ nhớ".into());
    }
    let (path, old) = (chat_path(app).ok_or("no config dir")?, chat_path_plain(app).ok_or("no config dir")?);
    write_chat(&path, &old, msgs)
}

/// Ghi bản mã hoá (sealed::save tự đọc lại cho chắc), xong mới xoá bản chữ thường.
fn write_chat(path: &std::path::Path, old: &std::path::Path, msgs: &[ChatMsg]) -> Result<(), String> {
    let json = serde_json::to_vec(msgs).map_err(|e| e.to_string())?;
    crate::sealed::save(path, CHAT_KIND, &json)?;
    remove_if_there(old)
}

/// Xoá lịch sử chat trên đĩa, cả bản mã hoá lẫn bản chữ thường cũ.
pub fn clear_chat(app: &AppHandle) -> Result<(), String> {
    crate::sealed::remove(&chat_path(app).ok_or("no config dir")?)?;
    CHAT_LOCKED.store(false, std::sync::atomic::Ordering::SeqCst);
    remove_if_there(&chat_path_plain(app).ok_or("no config dir")?)
}

fn remove_if_there(path: &std::path::Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_chat_history_moves_into_the_sealed_file() {
        let d = std::env::temp_dir().join(format!("dc-chat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (path, old) = (d.join("chat_history.bin"), d.join("chat_history.json"));
        assert!(read_chat(&path, &old).is_empty());
        assert!(!path.exists(), "chưa chat gì thì không tạo file");

        let msgs = vec![ChatMsg::user("sáng nay uống trà", ""), ChatMsg::assistant("[happy] Dạ~")];
        std::fs::write(&old, serde_json::to_string_pretty(&msgs).unwrap()).unwrap();
        assert_eq!(read_chat(&path, &old), msgs);
        assert!(!old.exists() && path.exists());
        let raw = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("sáng nay"));
        assert_eq!(read_chat(&path, &old), msgs);

        // Bản cũ hỏng thì bỏ qua, không xoá mất khi chưa có gì thay.
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&old, "{hỏng").unwrap();
        assert!(read_chat(&path, &old).is_empty());
        assert!(old.exists());
        // Không ghi được bản mới (đường dẫn là thư mục) thì bản cũ phải còn.
        std::fs::write(&old, serde_json::to_string(&msgs).unwrap()).unwrap();
        let blocked = d.join("khong-co").join("chat.bin");
        assert_eq!(read_chat(&blocked, &old), msgs);
        assert!(old.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dc-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn patch(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn old_default_screenshot_key_moves_to_print_screen_once() {
        let key = |hotkey: &str, marked: bool| {
            let mut v = serde_json::to_value(Settings::default()).unwrap();
            v["shot_hotkey"] = hotkey.into();
            if marked {
                v[PRTSC_MARK] = true.into();
            }
            parse_settings(&v.to_string()).unwrap().shot_hotkey
        };
        assert_eq!(key("Ctrl+Alt+X", false), "PrintScreen");
        assert_eq!(key("Ctrl+Alt+X", true), "Ctrl+Alt+X", "người dùng tự đặt lại thì giữ");
        assert_eq!(key("Ctrl+Shift+4", false), "Ctrl+Shift+4");
        assert_eq!(key("", false), "", "đã tắt thì vẫn tắt");
        assert_eq!(Settings::default().shot_hotkey, "PrintScreen");
    }

    #[test]
    fn merge_patch_keeps_fields_the_form_does_not_send() {
        let mut old = Settings::default();
        old.pet_model = "gothic-aristocrat".into();
        old.muted = true;
        old.weather_city = "Đà Lạt".into();
        old.calendar_pin = true;
        old.api_key = "sk-ant-x".into();
        old.gemini_key = "AIza".into();
        let m = merge_patch(&old, &patch(serde_json::json!({ "pet_name": "Miu", "focus_min": 50 }))).unwrap();
        assert_eq!((m.pet_name.as_str(), m.focus_min), ("Miu", 50));
        assert_eq!(m.pet_model, "gothic-aristocrat");
        assert!(m.muted && m.calendar_pin);
        assert_eq!(m.weather_city, "Đà Lạt");
        assert_eq!((m.api_key.as_str(), m.gemini_key.as_str()), ("sk-ant-x", "AIza"));
    }

    #[test]
    fn merge_patch_rejects_unknown_and_wrong_types() {
        let old = Settings::default();
        let e = merge_patch(&old, &patch(serde_json::json!({ "pet_nmae": "Miu" }))).err().unwrap();
        assert!(e.contains("pet_nmae"), "{e}");
        assert!(merge_patch(&old, &patch(serde_json::json!({ "focus_min": "nhiều" }))).is_err());
        // Key AI không có trong file nên không đi qua merge (settings_set tách ra trước).
        assert!(merge_patch(&old, &patch(serde_json::json!({ "api_key": "x" }))).is_err());
    }

    #[test]
    fn api_keys_are_never_written_to_settings_json() {
        let mut s = Settings::default();
        s.api_key = "sk-ant-x".into();
        s.gemini_key = "AIza".into();
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("sk-ant-x") && !json.contains("AIza") && !json.contains("api_key"), "{json}");
        // File của bản cũ vẫn đọc được key để chuyển sang két.
        let old: Settings = serde_json::from_str(r#"{"api_key":"sk-ant-x","gemini_key":"AIza"}"#).unwrap();
        assert_eq!((old.api_key.as_str(), old.gemini_key.as_str()), ("sk-ant-x", "AIza"));
    }

    #[test]
    fn write_list_keeps_previous_copy() {
        let dir = tmp_dir("bak");
        let path = dir.join("notes.json");
        write_list(&path, &[1, 2]).unwrap();
        assert!(!backup_path(&path).exists(), "lần ghi đầu chưa có gì để sao lưu");
        write_list(&path, &[3]).unwrap();
        let cur: Vec<i32> = read_list(&path).unwrap();
        let bak: Vec<i32> = read_list(&backup_path(&path)).unwrap();
        assert_eq!((cur, bak), (vec![3], vec![1, 2]));
        assert!(!dir.join("notes.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_file_is_reported_with_backup_hint() {
        let dir = tmp_dir("broken");
        let path = dir.join("events.json");
        assert_eq!(read_list::<i32>(&path).unwrap(), Vec::<i32>::new(), "chưa có file = rỗng");
        std::fs::write(&path, "[1, 2").unwrap();
        let err = read_list::<i32>(&path).unwrap_err();
        assert!(err.contains("bị hỏng") && !err.contains(".bak"), "{err}");
        std::fs::write(backup_path(&path), "[1]").unwrap();
        let err = read_list::<i32>(&path).unwrap_err();
        assert!(err.contains("events.json.bak"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
