// Kho câu mẫu pet nói không cần gọi AI: vi / ja / en, có biến {me} {you}
// {Me} {You} {name} và biến riêng ({task}, {err}). Dựng câu bằng persona::render.
//
// Thêm loại câu mới: thêm vào Key, vào Key::ALL, và đủ CẢ BA ngôn ngữ trong
// `templates` — test `every_key_has_all_languages` đỏ nếu thiếu.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::persona::{self, Address, Lang};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Xin người dùng đặt tên (chưa có tên).
    AskName,
    /// Được đặt tên lần đầu.
    ThanksName,
    /// Đổi sang tên khác.
    Renamed,
    /// "Đặt sau" khi được xin tên.
    NameLater,
    /// Hỏi nên gọi người dùng thế nào (ngay sau khi được đặt tên).
    AskAddress,
    /// Vừa đổi cách xưng hô.
    AddressSet,
    DndOn,
    DndOff,
    /// Bật / tắt click-through ở tray (click_through.rs).
    ClickThroughOn,
    ClickThroughOff,
    /// Xong việc ngay trên tờ note ghim. Biến: {task}.
    PinDone,
    /// Ghi chú dưới câu trả lời chat. Biến: {task} / {name} / {err}.
    TaskSaved,
    TaskFailed,
    NameSaved,
    NameFailed,
    // ── Trí nhớ (memory_store.rs). Biến: {what}, {date}.
    /// 📦 Thả file vào pet (file_drop.rs): câu pet nói và chữ trên thẻ.
    FileHover,
    FileBusy,
    FilePacking,
    FileChecking,
    FileUnpacking,
    FilePacked,
    FilePackedSame,
    FileUnpacked,
    FileLooking,
    FileAskPack,
    FileAskUnpack,
    FileForeign,
    FileCount,
    FileInside,
    FileKept,
    FileOut,
    FileSkipped,
    FileCancelled,
    FilePassword,
    FileUnsupported,
    FileBroken,
    FileUnsafe,
    FileDiskFull,
    FileNoSpace,
    FileTooMany,
    FileWholeDrive,
    FileNothing,
    FileDenied,
    FileFailed,
    MemoryAsk,
    MemoryOn,
    MemoryOff,
    MemorySaved,
    MemorySavedOn,
    MemoryForgot,
    MemoryNotFound,
    MemorySecret,
    MemoryFailed,

    // ── Hạn chót (reminders::Stage). Biến: {task}, {time}, {days}.
    DueToday,
    DueSoon,
    DueNow,
    Overdue,
    /// Nhắc trước N ngày (lịch ghim). Biến: {task}, {days}, {date}.
    DueEarly,
    // ── Sự kiện lịch (events.rs): không có "hạn" hay "quá hạn". Biến: {task}, {time}.
    EventToday,
    EventSoon,
    EventNow,
    // ── Nhắc sức khoẻ; Multi = gộp nhiều loại vào một câu.
    HealthEyes,
    HealthWater,
    HealthStand,
    HealthMulti,
    // ── Khen khi xong việc (reminders::Reward). Biến: {task}, {count}.
    TaskDone,
    TaskDoneEarly,
    AllDone,
    DoneMilestone,
    // ── Ghi chú dưới câu trả lời chat. Biến: {task}, {time}, {query}.
    TaskSavedDue,
    DueUnparsed,
    DoneNote,
    DeletedNote,
    TaskNotFound,
    TaskAmbiguous,
    /// Thông báo Windows gửi thử từ Cài đặt.
    ToastTest,
    // ── Nhận biết máy tính (Phase 11).
    /// Quay lại sau 10–60 phút vắng.
    WelcomeShort,
    /// Quay lại sau hơn 1 giờ.
    WelcomeLong,
    /// Quay lại sau một đêm / buổi sáng.
    WelcomeMorning,
    /// Phiên Tập trung. Biến: {min} (phút tập trung), {brk} (phút nghỉ).
    FocusStart,
    FocusDone,
    BreakDone,
    FocusStopped,
    /// CPU / RAM cao kéo dài. Biến: {pct}.
    CpuHigh,
    RamHigh,
    // ── Pin yếu / ổ đầy (power_warn.rs). Biến: {pct} / {drive}, {free}.
    BatteryLow,
    BatteryCritical,
    DiskLow,
    // ── Website theo dõi (monitor_net.rs). Biến: {site}, {why} / {mins}.
    SiteDown,
    SiteUp,
    NetDown,
    // ── Thân thiết (bond.rs, Phase 12).
    /// Câu chào đầu ngày khi có việc tới hạn hôm nay. Biến: {due}.
    DailyGreeting,
    /// Câu chào đầu ngày khi không có việc nào tới hạn.
    DailyGreetingFree,
    /// Nối sau câu chào đầu ngày khi hôm nay có sự kiện lịch (events.rs). Biến: {events}.
    GreetingEvents,
    /// Quen nhau được N ngày. Biến: {days}.
    MilestoneDays,
    /// Kỷ niệm N năm. Biến: {years}.
    Anniversary,
    /// Lên cấp thân thiết. Biến: {level} (tên cấp).
    LevelUp,
    /// Chuỗi N ngày liên tiếp. Biến: {days}.
    StreakMilestone,
    Birthday,
    // ── Thời tiết (weather.rs, Phase 15): khi đổi loại / vừa bật hiệu ứng.
    WeatherRain,
    WeatherSnow,
    WeatherSakura,
    WeatherLeaves,
    WeatherFog,
    WeatherSun,
    WeatherStars,
    /// Dông (thời tiết thật, Phase 16).
    WeatherStorm,
    /// Bản tin buổi sáng. Biến: {min}, {max} (độ, theo đơn vị đã chọn), {rain} (%).
    WeatherBrief,
    /// Như trên nhưng hôm nay có mưa: dặn mang ô.
    WeatherBriefRain,
    // ── Lịch (lunar.rs): hôm nay / nhắc trước ngày mai.
    /// Hôm nay là ngày lễ. Biến: {holiday} (tên ngày lễ).
    CalHoliday,
    /// Mùng 1 Tết.
    CalTet,
    /// Giao thừa.
    CalNewYearEve,
    /// Rằm (15 âm), không trùng ngày lễ.
    CalFullMoon,
    /// Mùng 1 âm, không trùng ngày lễ.
    CalNewMoon,
    /// Mai là ngày lễ (nghỉ / Trung thu). Biến: {holiday}.
    CalTomorrowHoliday,
    /// Mai Rằm / mai mùng 1.
    CalTomorrowFull,
    CalTomorrowNew,
    // ── Bộ sưu tập (collection.rs): vừa đổi kẹo lấy một món. Biến: {item}.
    ItemUnlocked,
    // ── 🐠 Bể cá (aquarium_pin.rs): lần cho ăn đầu tiên trong ngày; cá vừa lên cỡ. Biến: {fish}.
    FishFed,
    FishGrown,
    /// Cá đói lâu rồi (aquarium::should_nag), tối đa một lần mỗi ngày.
    FishHungry,
    // ── 🎁 Quà 20 lượt quay (gacha::grant_gift), báo một lần. Biến: {n}.
    GiftSpins,
    // ── Khung "mở khoá thành tựu" trên pet khi xong việc lớn (rewards.rs):
    // dòng nhỏ phía trên, tiêu đề xong hết việc / xong việc thứ {count}.
    AchKicker,
    AchAllDone,
    AchMilestone,
    // ── macOS: bắt chữ bôi đen cần quyền Trợ năng (selection.rs).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MacAccessibility,
    // ── Câu thêm, không bao giờ gọi thẳng: `bonus_keys` gộp vào câu gốc cùng biến.
    // Mở theo cấp thân thiết (bond::level ≥ 2 "Close", ≥ 3 "Soul", PLAN.md 12.5c)…
    TaskDoneClose,
    TaskDoneSoul,
    FocusDoneClose,
    FocusDoneSoul,
    GreetingFreeClose,
    GreetingFreeSoul,
    // …và theo gói 📜 `lines.praise` trong Bộ sưu tập (PLAN.md 14.3).
    PraiseTaskDone,
    PraiseFocusDone,
    PraiseGreeting,
    PraiseGreetingFree,
}

/// Những gì đã mở khoá thêm câu: cấp thân thiết + gói câu đã sở hữu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unlocks {
    pub level: usize,
    pub praise: bool,
}

/// Cấp thân thiết mở bộ câu "Close" (Thân thiết) và "Soul" (Tri kỷ).
pub const CLOSE_LEVEL: usize = 2;
pub const SOUL_LEVEL: usize = 3;

/// Các bộ câu thêm được gộp vào `key` (cùng biến với `key`).
pub fn bonus_keys(key: Key, u: Unlocks) -> Vec<Key> {
    let (close, soul, praise) = match key {
        Key::TaskDone => (Key::TaskDoneClose, Key::TaskDoneSoul, Some(Key::PraiseTaskDone)),
        Key::FocusDone => (Key::FocusDoneClose, Key::FocusDoneSoul, Some(Key::PraiseFocusDone)),
        Key::DailyGreetingFree => (Key::GreetingFreeClose, Key::GreetingFreeSoul, Some(Key::PraiseGreetingFree)),
        Key::DailyGreeting => return if u.praise { vec![Key::PraiseGreeting] } else { vec![] },
        _ => return vec![],
    };
    let mut out = Vec::new();
    if u.level >= CLOSE_LEVEL {
        out.push(close);
    }
    if u.level >= SOUL_LEVEL {
        out.push(soul);
    }
    if u.praise {
        out.extend(praise);
    }
    out
}

// Chỉ test dùng: danh sách đủ các loại + luật số biến thể / biến được phép.
#[cfg(test)]
impl Key {
    pub const ALL: &'static [Key] = &[
        Key::AskName,
        Key::ThanksName,
        Key::Renamed,
        Key::NameLater,
        Key::AskAddress,
        Key::AddressSet,
        Key::DndOn,
        Key::DndOff,
        Key::ClickThroughOn,
        Key::ClickThroughOff,
        Key::PinDone,
        Key::TaskSaved,
        Key::TaskFailed,
        Key::NameSaved,
        Key::NameFailed,
        Key::FileHover,
        Key::FileBusy,
        Key::FilePacking,
        Key::FileChecking,
        Key::FileUnpacking,
        Key::FilePacked,
        Key::FilePackedSame,
        Key::FileUnpacked,
        Key::FileLooking,
        Key::FileAskPack,
        Key::FileAskUnpack,
        Key::FileForeign,
        Key::FileCount,
        Key::FileInside,
        Key::FileKept,
        Key::FileOut,
        Key::FileSkipped,
        Key::FileCancelled,
        Key::FilePassword,
        Key::FileUnsupported,
        Key::FileBroken,
        Key::FileUnsafe,
        Key::FileDiskFull,
        Key::FileNoSpace,
        Key::FileTooMany,
        Key::FileWholeDrive,
        Key::FileNothing,
        Key::FileDenied,
        Key::FileFailed,
        Key::MemoryAsk,
        Key::MemoryOn,
        Key::MemoryOff,
        Key::MemorySaved,
        Key::MemorySavedOn,
        Key::MemoryForgot,
        Key::MemoryNotFound,
        Key::MemorySecret,
        Key::MemoryFailed,
        Key::DueToday,
        Key::DueSoon,
        Key::DueNow,
        Key::Overdue,
        Key::DueEarly,
        Key::EventToday,
        Key::EventSoon,
        Key::EventNow,
        Key::HealthEyes,
        Key::HealthWater,
        Key::HealthStand,
        Key::HealthMulti,
        Key::TaskDone,
        Key::TaskDoneEarly,
        Key::AllDone,
        Key::DoneMilestone,
        Key::TaskSavedDue,
        Key::DueUnparsed,
        Key::DoneNote,
        Key::DeletedNote,
        Key::TaskNotFound,
        Key::TaskAmbiguous,
        Key::ToastTest,
        Key::WelcomeShort,
        Key::WelcomeLong,
        Key::WelcomeMorning,
        Key::FocusStart,
        Key::FocusDone,
        Key::BreakDone,
        Key::FocusStopped,
        Key::CpuHigh,
        Key::RamHigh,
        Key::BatteryLow,
        Key::BatteryCritical,
        Key::DiskLow,
        Key::SiteDown,
        Key::SiteUp,
        Key::NetDown,
        Key::DailyGreeting,
        Key::DailyGreetingFree,
        Key::GreetingEvents,
        Key::MilestoneDays,
        Key::Anniversary,
        Key::LevelUp,
        Key::StreakMilestone,
        Key::Birthday,
        Key::WeatherRain,
        Key::WeatherSnow,
        Key::WeatherSakura,
        Key::WeatherLeaves,
        Key::WeatherFog,
        Key::WeatherSun,
        Key::WeatherStars,
        Key::WeatherStorm,
        Key::WeatherBrief,
        Key::WeatherBriefRain,
        Key::CalHoliday,
        Key::CalTet,
        Key::CalNewYearEve,
        Key::CalFullMoon,
        Key::CalNewMoon,
        Key::CalTomorrowHoliday,
        Key::CalTomorrowFull,
        Key::CalTomorrowNew,
        Key::ItemUnlocked,
        Key::FishFed,
        Key::FishGrown,
        Key::FishHungry,
        Key::GiftSpins,
        Key::AchKicker,
        Key::AchAllDone,
        Key::AchMilestone,
        Key::MacAccessibility,
        Key::TaskDoneClose,
        Key::TaskDoneSoul,
        Key::FocusDoneClose,
        Key::FocusDoneSoul,
        Key::GreetingFreeClose,
        Key::GreetingFreeSoul,
        Key::PraiseTaskDone,
        Key::PraiseFocusDone,
        Key::PraiseGreeting,
        Key::PraiseGreetingFree,
    ];

    /// Số biến thể tối thiểu mỗi ngôn ngữ: câu lặp lại nhiều lần trong ngày
    /// cần nhiều cách nói (PLAN.md 12.4b: ≥ 6).
    fn min_variants(self) -> usize {
        match self {
            Key::HealthEyes | Key::HealthWater | Key::HealthStand | Key::HealthMulti | Key::TaskDone => 6,
            Key::PinDone => 4,
            Key::DueToday | Key::DueSoon | Key::DueNow | Key::Overdue | Key::DueEarly => 3,
            Key::EventToday | Key::EventSoon | Key::EventNow => 3,
            Key::WelcomeShort | Key::WelcomeLong | Key::WelcomeMorning | Key::FocusDone => 4,
            Key::FocusStart | Key::BreakDone | Key::CpuHigh | Key::RamHigh => 3,
            Key::BatteryLow | Key::BatteryCritical | Key::DiskLow => 3,
            Key::SiteDown | Key::SiteUp | Key::NetDown => 3,
            Key::DailyGreeting | Key::DailyGreetingFree => 4,
            Key::PraiseTaskDone | Key::PraiseFocusDone | Key::PraiseGreeting | Key::PraiseGreetingFree => 3,
            Key::WeatherRain
            | Key::WeatherSnow
            | Key::WeatherSakura
            | Key::WeatherLeaves
            | Key::WeatherFog
            | Key::WeatherSun
            | Key::WeatherStars
            | Key::WeatherStorm
            | Key::WeatherBrief
            | Key::WeatherBriefRain => 3,
            Key::CalHoliday
            | Key::CalTet
            | Key::CalNewYearEve
            | Key::CalFullMoon
            | Key::CalNewMoon
            | Key::CalTomorrowHoliday => 3,
            Key::TaskSaved
            | Key::TaskFailed
            | Key::NameSaved
            | Key::NameFailed
            | Key::FileLooking
            | Key::FileAskPack
            | Key::FileAskUnpack
            | Key::FileForeign
            | Key::FileCount
            | Key::FileInside
            | Key::FileKept
            | Key::FileOut
            | Key::FileSkipped
            | Key::FileCancelled
            | Key::FilePassword
            | Key::FileUnsupported
            | Key::FileBroken
            | Key::FileUnsafe
            | Key::FileDiskFull
            | Key::FileNoSpace
            | Key::FileTooMany
            | Key::FileWholeDrive
            | Key::FileNothing
            | Key::FileDenied
            | Key::FileFailed
            | Key::MemoryAsk
            | Key::MemoryOn
            | Key::MemoryOff
            | Key::MemorySaved
            | Key::MemorySavedOn
            | Key::MemoryForgot
            | Key::MemoryNotFound
            | Key::MemorySecret
            | Key::MemoryFailed
            | Key::AskAddress
            | Key::TaskSavedDue
            | Key::DueUnparsed
            | Key::DoneNote
            | Key::DeletedNote
            | Key::TaskNotFound
            | Key::TaskAmbiguous
            | Key::ToastTest
            | Key::AchKicker
            | Key::AchAllDone
            | Key::AchMilestone => 1,
            _ => 2,
        }
    }

    /// Biến riêng mà câu mẫu loại này được dùng (ngoài {me} {you} {name}).
    fn vars(self) -> &'static [&'static str] {
        match self {
            Key::PinDone
            | Key::TaskSaved
            | Key::DueSoon
            | Key::DueNow
            | Key::EventSoon
            | Key::EventNow
            | Key::TaskDone
            | Key::TaskDoneClose
            | Key::TaskDoneSoul
            | Key::PraiseTaskDone
            | Key::TaskDoneEarly
            | Key::AllDone
            | Key::DueUnparsed
            | Key::DoneNote
            | Key::DeletedNote => &["task"],
            Key::TaskFailed => &["task", "err"],
            Key::NameFailed => &["err"],
            Key::FileCount => &["n", "size"],
            Key::FileInside => &["n", "size"],
            Key::FileSkipped => &["n", "what"],
            Key::FilePacked => &["from", "to"],
            Key::FilePackedSame => &["to"],
            Key::FileUnpacked => &["n"],
            Key::FileOut => &["n"],
            Key::FileBroken => &["what"],
            Key::FileDenied => &["what"],
            Key::FileNoSpace => &["need", "free"],
            Key::FileTooMany => &["n"],
            Key::FileFailed => &["err"],
            Key::MemorySaved | Key::MemoryForgot => &["what"],
            Key::MemorySavedOn => &["what", "date"],
            Key::DueToday | Key::EventToday | Key::TaskSavedDue => &["task", "time"],
            Key::Overdue => &["task", "days"],
            Key::DueEarly => &["task", "days", "date"],
            Key::DoneMilestone | Key::AchMilestone => &["count"],
            Key::TaskNotFound | Key::TaskAmbiguous => &["query"],
            Key::FocusStart => &["min"],
            Key::FocusDone | Key::FocusDoneClose | Key::FocusDoneSoul | Key::PraiseFocusDone => &["brk"],
            Key::CpuHigh | Key::RamHigh | Key::BatteryLow | Key::BatteryCritical => &["pct"],
            Key::DiskLow => &["drive", "free"],
            Key::SiteDown => &["site", "why"],
            Key::SiteUp => &["site", "mins"],
            Key::DailyGreeting | Key::PraiseGreeting => &["due"],
            Key::GreetingEvents => &["events"],
            Key::MilestoneDays | Key::StreakMilestone => &["days"],
            Key::Anniversary => &["years"],
            Key::LevelUp => &["level"],
            Key::WeatherBrief | Key::WeatherBriefRain => &["min", "max", "rain"],
            Key::CalHoliday | Key::CalTomorrowHoliday => &["holiday"],
            Key::ItemUnlocked => &["item"],
            Key::FishGrown => &["fish"],
            Key::GiftSpins => &["n"],
            _ => &[],
        }
    }
}

pub fn templates(key: Key, lang: Lang) -> &'static [&'static str] {
    use Key::*;
    use Lang::*;
    match (key, lang) {
        (AskName, Vi) => &[
            "{You} ơi, {me} chưa có tên nè… {You} đặt cho {me} một cái tên nha? 🥺",
            "Ở cạnh {you} lâu rồi mà {me} vẫn chưa có tên á~ {You} đặt tên cho {me} đi!",
        ],
        (AskName, Ja) => &[
            "ねえ、{you}。わたし、まだ名前がないの…つけてくれる？🥺",
            "ずっと一緒にいるのに、まだ名前がないんだ。{you}が決めてくれたら嬉しいな～",
        ],
        (AskName, En) => &[
            "Hey {you}… I don't have a name yet. Would you give me one? 🥺",
            "We've been together a while and I still don't have a name! Pick one for me?",
        ],

        (ThanksName, Vi) => &[
            "{name}… {Me} thích tên này lắm! Cảm ơn {you} nha~ 💕",
            "Từ giờ {me} là {name} rồi! Hihi, cảm ơn {you} đã đặt tên cho {me}~ 💕",
        ],
        (ThanksName, Ja) => &[
            "{name}…すっごく気に入った！ありがとう、{you}💕",
            "今日からわたしは{name}だね！名前をくれてありがとう～💕",
        ],
        (ThanksName, En) => &[
            "{name}… I love it! Thank you, {you}! 💕",
            "From now on I'm {name}! Thanks for naming me~ 💕",
        ],

        (Renamed, Vi) => &[
            "Dạ, từ giờ {me} là {name} nha~ ✨",
            "{name} hả? Nghe dễ thương ghê! {Me} nhận tên mới rồi nè~",
        ],
        (Renamed, Ja) => &[
            "うん、これからは{name}って呼んでね～✨",
            "{name}？かわいい名前！新しい名前、もらったよ～",
        ],
        (Renamed, En) => &[
            "Okay, I'm {name} from now on~ ✨",
            "{name}? That's cute! New name accepted~",
        ],

        (NameLater, Vi) => &[
            "Dạ, khi nào nghĩ ra tên hay thì đặt cho {me} nha~",
            "Không sao đâu, {me} đợi được mà~ 😊",
        ],
        (NameLater, Ja) => &[
            "うん、いい名前を思いついたら教えてね～",
            "大丈夫、ゆっくり考えてね😊",
        ],
        (NameLater, En) => &[
            "Okay! Tell me when you think of a good one~",
            "No rush, I can wait 😊",
        ],

        (AskAddress, Vi) => &["{Me} nên gọi {you} là gì nè? Chọn giúp {me} nha~"],
        (AskAddress, Ja) => &["{you}のこと、なんて呼んだらいい？"],
        (AskAddress, En) => &["What should I call you?"],

        (AddressSet, Vi) => &[
            "Dạ, từ giờ {me} gọi là {you} nha~ 😊",
            "Nhớ rồi nè! {You} ơi~ 💕",
        ],
        (AddressSet, Ja) => &[
            "わかった！これからは{you}って呼ぶね😊",
            "覚えたよ～{you}💕",
        ],
        (AddressSet, En) => &[
            "Got it! I'll call you {you} from now on 😊",
            "Noted, {you}! 💕",
        ],

        (DndOn, Vi) => &[
            "{Me} sẽ im lặng 1 tiếng nha~ Cần gì cứ gọi {me}! 🤫",
            "Dạ, {me} không làm phiền {you} một tiếng nè. {You} tập trung nha~ 🤫",
        ],
        (DndOn, Ja) => &[
            "1時間静かにしてるね～何かあったら呼んでね🤫",
            "了解、1時間はじゃましないよ。がんばってね🤫",
        ],
        (DndOn, En) => &[
            "I'll stay quiet for an hour~ Call me if you need me! 🤫",
            "Got it, no interruptions for an hour. You've got this 🤫",
        ],

        (DndOff, Vi) => &[
            "{Me} quay lại nhắc việc rồi nè~ 🔔",
            "Hết giờ im lặng rồi! {Me} lại ở đây với {you} nè~ 🔔",
        ],
        (DndOff, Ja) => &[
            "また声をかけるようにするね～🔔",
            "静かタイムおしまい！また一緒だよ～🔔",
        ],
        (DndOff, En) => &[
            "I'm back on reminder duty~ 🔔",
            "Quiet time's over! I'm here with you again~ 🔔",
        ],

        (ClickThroughOn, Vi) => &[
            "Giờ bấm sẽ xuyên qua {me} nha~ Rê chuột vào là {me} mờ đi, muốn mở menu thì giữ Ctrl rồi bấm chuột phải lên {me}! 👻",
            "{Me} tàng hình một nửa rồi nè 👻 Giữ Ctrl + chuột phải lên {me} để mở menu, tắt hẳn thì vào khay hệ thống nha~",
        ],
        (ClickThroughOn, Ja) => &[
            "クリックはわたしを素通りするよ～ マウスを乗せると透けるよ。メニューはCtrlを押しながら右クリックしてね👻",
            "半分とうめいモードだよ👻 メニューはCtrl＋右クリック、オフはタスクトレイからどうぞ～",
        ],
        (ClickThroughOn, En) => &[
            "Clicks go right through me now~ Hover and I'll fade; hold Ctrl and right-click me for my menu! 👻",
            "Half-invisible mode on 👻 Ctrl + right-click me for the menu, or turn it off from the tray~",
        ],

        (ClickThroughOff, Vi) => &[
            "{Me} quay lại rồi nè~ {You} bấm được vào {me} rồi! ✨",
            "Hết tàng hình rồi! {You} kéo, chạm {me} được như cũ nha~ ✨",
        ],
        (ClickThroughOff, Ja) => &[
            "ただいま～ またわたしをクリックできるよ✨",
            "とうめいモードおしまい！また触ったり動かしたりできるよ～✨",
        ],
        (ClickThroughOff, En) => &[
            "I'm back~ You can click on me again! ✨",
            "No more invisibility! Drag me and poke me like before~ ✨",
        ],

        (PinDone, Vi) => &[
            "Xong \"{task}\" rồi! {You} giỏi quá đi~",
            "Gỡ ghim \"{task}\" nè, xong một việc rồi đó {you}!",
            "Yay, \"{task}\" xong rồi! Nghỉ một chút rồi làm tiếp nha~",
            "{Me} gỡ tờ \"{task}\" xuống rồi nhé. {You} làm tốt lắm!",
        ],
        (PinDone, Ja) => &[
            "「{task}」完了！{you}、すごい！",
            "「{task}」のメモ、はがしたよ～お疲れさま！",
            "やった、「{task}」終わったね！ちょっと休憩しよ～",
            "「{task}」おしまい！えらいえらい～",
        ],
        (PinDone, En) => &[
            "\"{task}\" done! You're amazing, {you}~",
            "Unpinned \"{task}\" — one more thing off your list!",
            "Yay, \"{task}\" is finished! Take a little break~",
            "Took \"{task}\" off the board. Great job!",
        ],

        (TaskSaved, Vi) => &["📝 Đã lưu task: {task}"],
        (TaskSaved, Ja) => &["📝 タスクを保存したよ：{task}"],
        (TaskSaved, En) => &["📝 Task saved: {task}"],

        (TaskFailed, Vi) => &["⚠️ Không lưu được task \"{task}\": {err}"],
        (TaskFailed, Ja) => &["⚠️ タスク「{task}」を保存できなかった：{err}"],
        (TaskFailed, En) => &["⚠️ Couldn't save task \"{task}\": {err}"],

        (NameSaved, Vi) => &["🌸 Tên mới của {me}: {name}"],
        (NameSaved, Ja) => &["🌸 新しい名前：{name}"],
        (NameSaved, En) => &["🌸 My new name: {name}"],

        (NameFailed, Vi) => &["⚠️ Không đổi được tên: {err}"],
        (NameFailed, Ja) => &["⚠️ 名前を変えられなかった：{err}"],
        (NameFailed, En) => &["⚠️ Couldn't change my name: {err}"],

        // ── Trí nhớ ─────────────────────────────────────────────────────────
        (FileHover, Vi) => &[
            "📦 Thả vào đây cho {me} nha~",
            "Cho {me} hả? Thả đi, thả đi~ 📦",
        ],
        (FileHover, Ja) => &[
            "📦 ここに落としてね～",
            "わたしにくれるの？落として落として～📦",
        ],
        (FileHover, En) => &[
            "📦 Drop it right here~",
            "For me? Drop it, drop it~ 📦",
        ],

        (FileBusy, Vi) => &[
            "Khoan khoan, {me} đang nhai dở~ Xong cái này rồi {you} đưa tiếp nha!",
            "Miệng {me} đang đầy rồi á~ Chờ {me} xíu nha!",
        ],
        (FileBusy, Ja) => &[
            "まってまって、まだもぐもぐ中～これが終わったら次をちょうだいね！",
            "お口がいっぱいだよ～ちょっと待ってね！",
        ],
        (FileBusy, En) => &[
            "Wait wait, I'm still chewing~ Give me the next one after this!",
            "My mouth is full~ Just a moment!",
        ],

        (FilePacking, Vi) => &[
            "Măm măm… {me} đang nén nè",
            "Nhồm nhoàm… đang nén, {you} chờ xíu nha",
        ],
        (FilePacking, Ja) => &[
            "もぐもぐ…圧縮中だよ",
            "むしゃむしゃ…圧縮してるから待っててね",
        ],
        (FilePacking, En) => &[
            "Nom nom… compressing",
            "Munch munch… compressing, hang on",
        ],

        (FileChecking, Vi) => &[
            "Nén xong rồi, {me} đang kiểm lại cho chắc…",
            "Để {me} mở ra xem có đủ không đã…",
        ],
        (FileChecking, Ja) => &[
            "圧縮できたよ、念のため確認中…",
            "ちゃんと全部あるか、開けて確かめてるね…",
        ],
        (FileChecking, En) => &[
            "Done compressing, double-checking it now…",
            "Let me open it and make sure it's all there…",
        ],

        (FileUnpacking, Vi) => &[
            "Để {me} bung ra cho {you}…",
            "{Me} đang mở gói nè…",
        ],
        (FileUnpacking, Ja) => &[
            "いま広げてるよ…",
            "包みを開けてるところ…",
        ],
        (FileUnpacking, En) => &[
            "Unpacking it for you…",
            "Opening the package…",
        ],

        (FilePacked, Vi) => &[
            "Ngon quá~ {from} giờ chỉ còn {to} thôi nè!",
            "Xong rồi nè! {from} gọn lại còn {to}~",
        ],
        (FilePacked, Ja) => &[
            "ごちそうさま～{from} が {to} になったよ！",
            "できたよ！{from} が {to} に小さくなったの～",
        ],
        (FilePacked, En) => &[
            "Yum~ {from} is only {to} now!",
            "All done! {from} shrank to {to}~",
        ],

        (FilePackedSame, Vi) => &[
            "Xong rồi nè! Mấy file này vốn đã nén sẵn nên chỉ xuống được {to} thôi á~",
            "Gói gọn thành một file rồi nha! Còn dung lượng thì vẫn {to}, vì bên trong nén sẵn rồi~",
        ],
        (FilePackedSame, Ja) => &[
            "できたよ！もともと圧縮済みのファイルだから、{to} までしか減らなかったの～",
            "ひとつにまとめたよ！中身が圧縮済みだから、大きさは {to} のままだね～",
        ],
        (FilePackedSame, En) => &[
            "Done! These were already compressed, so it only got down to {to}~",
            "Packed into one file! It is still {to}, since the contents were already compressed~",
        ],

        (FileUnpacked, Vi) => &[
            "Xong rồi nè! {Me} bung ra {n} file cho {you} rồi đó~",
            "Mở gói xong! Có {n} file bên trong nha~",
        ],
        (FileUnpacked, Ja) => &[
            "できたよ！{n} 個のファイルを取り出したよ～",
            "開封完了！中に {n} 個のファイルがあったよ～",
        ],
        (FileUnpacked, En) => &[
            "Done! I took out {n} file(s) for you~",
            "Unpacked! There were {n} file(s) inside~",
        ],

        (FileLooking, Vi) => &["{Me} đang xem bên trong…"],
        (FileLooking, Ja) => &["中身を見てるよ…"],
        (FileLooking, En) => &["Looking inside…"],

        (FileAskPack, Vi) => &["{Me} nén lại giúp {you} nha?"],
        (FileAskPack, Ja) => &["わたしが圧縮しようか？"],
        (FileAskPack, En) => &["Shall I compress it for you?"],

        (FileAskUnpack, Vi) => &["{Me} giải nén giúp {you} nha?"],
        (FileAskUnpack, Ja) => &["わたしが解凍しようか？"],
        (FileAskUnpack, En) => &["Shall I unpack it for you?"],

        (FileForeign, Vi) => &["Loại này {me} chưa mở được. {You} mở bằng ứng dụng trên máy nha?"],
        (FileForeign, Ja) => &["この形式はまだ開けないの。パソコンのアプリで開く？"],
        (FileForeign, En) => &["I can't open this kind yet. Open it with an app on this computer?"],

        (FileCount, Vi) => &["{n} file · {size}"],
        (FileCount, Ja) => &["{n} ファイル · {size}"],
        (FileCount, En) => &["{n} file(s) · {size}"],

        (FileInside, Vi) => &["{n} file · bung ra {size}"],
        (FileInside, Ja) => &["{n} ファイル · 解凍後 {size}"],
        (FileInside, En) => &["{n} file(s) · {size} unpacked"],

        (FileKept, Vi) => &["File gốc vẫn còn nguyên."],
        (FileKept, Ja) => &["元のファイルはそのままだよ。"],
        (FileKept, En) => &["The original files are untouched."],

        (FileOut, Vi) => &["{n} file đã bung ra"],
        (FileOut, Ja) => &["{n} ファイルを解凍しました"],
        (FileOut, En) => &["{n} file(s) unpacked"],

        (FileSkipped, Vi) => &["⚠️ {n} mục không lấy được nên {me} bỏ qua: {what}"],
        (FileSkipped, Ja) => &["⚠️ {n} 件は扱えなくて飛ばしたよ：{what}"],
        (FileSkipped, En) => &["⚠️ Skipped {n} item(s) I could not handle: {what}"],

        (FileCancelled, Vi) => &["Dạ, {me} dừng rồi. Không để lại file dở dang nào đâu."],
        (FileCancelled, Ja) => &["うん、やめたよ。途中のファイルは残してないからね。"],
        (FileCancelled, En) => &["Okay, stopped. Nothing half-done was left behind."],

        (FilePassword, Vi) => &["File này có mật khẩu, {me} chưa mở được. {You} mở bằng 7-Zip hay WinRAR giúp {me} nha."],
        (FilePassword, Ja) => &["パスワード付きのファイルはまだ開けないの。7-Zip や WinRAR で開いてね。"],
        (FilePassword, En) => &["This one has a password, which I can't open yet. Please use 7-Zip or WinRAR."],

        (FileUnsupported, Vi) => &["File này nén theo kiểu {me} chưa đọc được. {You} mở bằng 7-Zip hay WinRAR giúp {me} nha."],
        (FileUnsupported, Ja) => &["この圧縮方式はまだ読めないの。7-Zip や WinRAR で開いてね。"],
        (FileUnsupported, En) => &["It uses a compression method I can't read yet. Please use 7-Zip or WinRAR."],

        (FileBroken, Vi) => &["{what} bị hỏng hoặc bị thiếu nên {me} không mở được. {You} thử tải lại xem sao nha."],
        (FileBroken, Ja) => &["{what} は壊れているか、途中で切れているみたい。もう一度ダウンロードしてみてね。"],
        (FileBroken, En) => &["{what} is damaged or incomplete, so I could not open it. Try downloading it again."],

        (FileUnsafe, Vi) => &["🙅 File này muốn ghi ra ngoài thư mục giải nén, trông không an toàn nên {me} không mở đâu."],
        (FileUnsafe, Ja) => &["🙅 このファイルは解凍先の外に書き込もうとしているよ。危なそうだから開かないね。"],
        (FileUnsafe, En) => &["🙅 This file tries to write outside its folder. That looks unsafe, so I did not open it."],

        (FileDiskFull, Vi) => &["Ổ đĩa hết chỗ mất rồi. {You} dọn bớt rồi thả lại cho {me} nha."],
        (FileDiskFull, Ja) => &["ディスクがいっぱいになっちゃった。空きを作ってからもう一度ちょうだいね。"],
        (FileDiskFull, En) => &["The disk is full. Free up some space and give it to me again."],

        (FileNoSpace, Vi) => &["Bung ra cần {need} mà ổ đĩa chỉ còn {free}. {You} dọn bớt rồi thả lại cho {me} nha."],
        (FileNoSpace, Ja) => &["解凍に {need} 必要だけど、空きは {free} しかないの。空きを作ってからもう一度ね。"],
        (FileNoSpace, En) => &["Unpacking needs {need} but only {free} is free. Free up some space and try again."],

        (FileTooMany, Vi) => &["Nhiều quá! {Me} chỉ ăn được tối đa {n} mục một lần thôi á."],
        (FileTooMany, Ja) => &["多すぎるよ！一度に食べられるのは {n} 個までなの。"],
        (FileTooMany, En) => &["That's too much! I can only take {n} items at a time."],

        (FileWholeDrive, Vi) => &["Cả ổ đĩa thì {me} ăn không nổi đâu~ {You} thả từng thư mục thôi nha."],
        (FileWholeDrive, Ja) => &["ドライブまるごとは食べきれないよ～フォルダーごとにちょうだいね。"],
        (FileWholeDrive, En) => &["I can't eat a whole drive~ Give me one folder at a time."],

        (FileNothing, Vi) => &["Bên trong không có file nào {me} đọc được hết."],
        (FileNothing, Ja) => &["読めるファイルが入ってなかったよ。"],
        (FileNothing, En) => &["There's no file in there that I can read."],

        (FileDenied, Vi) => &["{Me} không được phép đọc hoặc ghi ở \"{what}\". File có thể đang mở trong ứng dụng khác, hoặc thư mục này bị khoá."],
        (FileDenied, Ja) => &["「{what}」を読み書きできなかったよ。ほかのアプリで開いているか、フォルダーがロックされているかも。"],
        (FileDenied, En) => &["I was not allowed to read or write \"{what}\". It may be open in another app, or the folder is locked."],

        (FileFailed, Vi) => &["{Me} chưa làm được: {err}"],
        (FileFailed, Ja) => &["うまくいかなかったよ：{err}"],
        (FileFailed, En) => &["That didn't work: {err}"],

        (MemoryAsk, Vi) => &["{Me} nhớ những điều {you} kể để lần sau nói chuyện nhé?"],
        (MemoryAsk, Ja) => &["{you}が話してくれたこと、覚えておいてもいい？"],
        (MemoryAsk, En) => &["May I remember the things you tell me for next time?"],

        (MemoryOn, Vi) => &["Dạ, từ giờ {me} nhớ nha~ Nhớ gì {me} cũng nói cho {you} biết 🧠"],
        (MemoryOn, Ja) => &["うん、これからは覚えておくね～覚えたことはちゃんと伝えるよ🧠"],
        (MemoryOn, En) => &["Okay, I'll remember from now on~ I'll always tell you what I keep 🧠"],

        (MemoryOff, Vi) => &["Dạ, {me} không ghi gì đâu. Đổi ý thì {you} bật trong Cài đặt nha~"],
        (MemoryOff, Ja) => &["わかった、何も記録しないね。気が変わったら設定でオンにしてね～"],
        (MemoryOff, En) => &["Alright, I won't keep anything. You can turn it on in Settings any time~"],

        (MemorySaved, Vi) => &["🧠 {Me} nhớ rồi: {what}"],
        (MemorySaved, Ja) => &["🧠 覚えたよ：{what}"],
        (MemorySaved, En) => &["🧠 I'll remember: {what}"],

        (MemorySavedOn, Vi) => &["🧠 {Me} nhớ rồi: {what} (ngày {date})"],
        (MemorySavedOn, Ja) => &["🧠 覚えたよ：{what}（{date}）"],
        (MemorySavedOn, En) => &["🧠 I'll remember: {what} ({date})"],

        (MemoryForgot, Vi) => &["🧠 {Me} quên rồi: {what}"],
        (MemoryForgot, Ja) => &["🧠 忘れたよ：{what}"],
        (MemoryForgot, En) => &["🧠 Forgotten: {what}"],

        (MemoryNotFound, Vi) => &["❓ {Me} không chắc là điều nào nên chưa quên gì. {You} xoá trong Cài đặt → 🌸 giúp {me} nha."],
        (MemoryNotFound, Ja) => &["❓ どのことか分からなくて、まだ何も忘れてないよ。設定 → 🌸 で消してね。"],
        (MemoryNotFound, En) => &["❓ I'm not sure which one you mean, so nothing was forgotten. You can delete it in Settings → 🌸."],

        (MemorySecret, Vi) => &["🙈 {Me} không ghi điều này vì trông giống mật khẩu, mã hoặc số giấy tờ."],
        (MemorySecret, Ja) => &["🙈 パスワードや番号のように見えるので、これは記録しなかったよ。"],
        (MemorySecret, En) => &["🙈 I didn't keep that because it looks like a password, code or ID number."],

        (MemoryFailed, Vi) => &["⚠️ {Me} chưa lưu được trí nhớ. Xem lý do ở Cài đặt → 🌸 Bạn đồng hành."],
        (MemoryFailed, Ja) => &["⚠️ 記憶を保存できなかったよ。理由は設定 → 🌸 で確認してね。"],
        (MemoryFailed, En) => &["⚠️ I couldn't save my memory. See why in Settings → 🌸."],

        // ── Hạn chót ────────────────────────────────────────────────────────
        (DueToday, Vi) => &[
            "Hôm nay tới hạn \"{task}\" lúc {time} đó {you}~ 📅",
            "{You} nhớ nha, \"{task}\" hạn hôm nay ({time}) á!",
            "Nhắc nhẹ: \"{task}\" phải xong trong hôm nay, hạn {time} nè~",
        ],
        (DueToday, Ja) => &[
            "今日は「{task}」の締め切りだよ（{time}）📅",
            "{you}、「{task}」は今日まで！{time}までだよ～",
            "ちょっとだけリマインド：「{task}」、今日の{time}が締め切り～",
        ],
        (DueToday, En) => &[
            "\"{task}\" is due today at {time}, {you}~ 📅",
            "Heads up: \"{task}\" needs to be done today ({time})!",
            "Little reminder: \"{task}\" is due today, {time}~",
        ],

        (DueSoon, Vi) => &[
            "Còn chưa tới 1 tiếng nữa là tới hạn \"{task}\" rồi {you} ơi! ⏰",
            "{You} ơi, \"{task}\" sắp tới hạn rồi đó, gấp lên chút nha~ ⏰",
            "Ê ê, \"{task}\" còn chưa đầy 1 tiếng nữa thôi á! ⏰",
        ],
        (DueSoon, Ja) => &[
            "「{task}」の締め切りまで、あと1時間もないよ！⏰",
            "{you}、「{task}」もうすぐ締め切り！ちょっと急ごう～⏰",
            "ねえねえ、「{task}」あと1時間切ってるよ！⏰",
        ],
        (DueSoon, En) => &[
            "Less than an hour left on \"{task}\", {you}! ⏰",
            "\"{task}\" is due soon — time to speed up a little~ ⏰",
            "Psst, under an hour to go on \"{task}\"! ⏰",
        ],

        (DueNow, Vi) => &[
            "Tới hạn \"{task}\" rồi {you}! Xong chưa nè? 😳",
            "Đúng giờ rồi đó: \"{task}\"! {You} kịp không?",
            "\"{task}\" tới hạn rồi nha {you}~ Xong thì đánh dấu cho {me} biết với!",
        ],
        (DueNow, Ja) => &[
            "「{task}」の締め切りだよ！終わった？😳",
            "時間だよ：「{task}」！間に合いそう？",
            "「{task}」締め切りの時間～終わったら教えてね！",
        ],
        (DueNow, En) => &[
            "\"{task}\" is due now, {you}! Is it done? 😳",
            "It's time: \"{task}\"! Did you make it?",
            "\"{task}\" just hit its deadline~ Tick it off when it's done!",
        ],

        (DueEarly, Vi) => &[
            "Còn {days} ngày nữa là tới \"{task}\" ({date}) đó {you}~ 📅",
            "{You} ơi, {me} nhắc trước nè: \"{task}\" vào {date}, còn {days} ngày thôi!",
            "Đánh dấu lịch nha: \"{task}\" lúc {date}, còn {days} ngày nữa~ 🗓️",
        ],
        (DueEarly, Ja) => &[
            "「{task}」まであと{days}日だよ（{date}）📅",
            "{you}、先に言っておくね：「{task}」は{date}、あと{days}日！",
            "カレンダーにメモ：「{task}」{date}、あと{days}日～🗓️",
        ],
        (DueEarly, En) => &[
            "{days} day(s) to go until \"{task}\" ({date}), {you}~ 📅",
            "Early heads-up: \"{task}\" is on {date}, {days} day(s) away!",
            "Mark your calendar: \"{task}\" at {date}, in {days} day(s)~ 🗓️",
        ],

        // ── Sự kiện lịch ────────────────────────────────────────────────────
        (EventToday, Vi) => &[
            "Hôm nay là \"{task}\" đó {you}, lúc {time} nha~ 🎗️",
            "{You} nhớ nha, hôm nay có \"{task}\" ({time}) á!",
            "{Me} nhắc nè: \"{task}\" vào {time} hôm nay đó~ 🗓️",
        ],
        (EventToday, Ja) => &[
            "今日は「{task}」の日だよ、{time}から～🎗️",
            "{you}、忘れないでね：今日は「{task}」（{time}）！",
            "お知らせ：今日の{time}に「{task}」があるよ～🗓️",
        ],
        (EventToday, En) => &[
            "Today is \"{task}\", {you}, at {time}~ 🎗️",
            "Don't forget: \"{task}\" is today ({time})!",
            "Little reminder: \"{task}\" at {time} today~ 🗓️",
        ],

        (EventSoon, Vi) => &[
            "Còn chưa tới 1 tiếng nữa là tới \"{task}\" rồi {you} ơi~ 🎗️",
            "{You} chuẩn bị nha, \"{task}\" sắp bắt đầu rồi!",
            "Sắp tới giờ \"{task}\" rồi đó {you}~",
        ],
        (EventSoon, Ja) => &[
            "「{task}」まであと1時間もないよ～🎗️",
            "{you}、そろそろ準備してね。「{task}」もうすぐだよ！",
            "もうすぐ「{task}」の時間だよ～",
        ],
        (EventSoon, En) => &[
            "Less than an hour until \"{task}\", {you}~ 🎗️",
            "Time to get ready: \"{task}\" starts soon!",
            "\"{task}\" is coming up soon~",
        ],

        (EventNow, Vi) => &[
            "Tới giờ \"{task}\" rồi {you}~ 🎗️",
            "{You} ơi, đến giờ \"{task}\" rồi đó!",
            "Bây giờ là \"{task}\" nha {you}~",
        ],
        (EventNow, Ja) => &[
            "「{task}」の時間だよ～🎗️",
            "{you}、「{task}」の時間になったよ！",
            "今から「{task}」だよ～",
        ],
        (EventNow, En) => &[
            "It's time for \"{task}\", {you}~ 🎗️",
            "\"{task}\" is starting now!",
            "Now: \"{task}\"~",
        ],

        (Overdue, Vi) => &[
            "\"{task}\" quá hạn {days} ngày rồi á {you}… làm luôn hôm nay nha? 🥺",
            "{Me} nhắc lại xíu: \"{task}\" trễ {days} ngày rồi đó~",
            "\"{task}\" vẫn chưa xong, quá hạn {days} ngày rồi. {Me} tin {you} làm được mà!",
        ],
        (Overdue, Ja) => &[
            "「{task}」、締め切りから{days}日たっちゃった…今日やっちゃお？🥺",
            "もう一回だけ：「{task}」{days}日遅れてるよ～",
            "「{task}」まだ終わってないね、{days}日過ぎてる。{you}ならできるよ！",
        ],
        (Overdue, En) => &[
            "\"{task}\" is {days} day(s) overdue… do it today? 🥺",
            "Gentle nudge: \"{task}\" is {days} day(s) late~",
            "\"{task}\" is still open, {days} day(s) past due. You've got this!",
        ],

        // ── Nhắc sức khoẻ ───────────────────────────────────────────────────
        (HealthEyes, Vi) => &[
            "{You} ơi, cho mắt nghỉ chút nha: nhìn ra xa 6 mét trong 20 giây~ 👀",
            "Nhìn màn hình lâu rồi đó, {you} nhắm mắt thư giãn xíu đi~",
            "Quy tắc 20-20-20 nè: nhìn xa 20 giây cho mắt đỡ mỏi nha {you}!",
            "Mắt {you} cần nghỉ rồi á~ Nhìn ra cửa sổ một chút đi!",
            "Chớp chớp mắt vài cái rồi nhìn ra xa nha {you}, {me} canh giờ cho~",
            "{Me} thấy {you} dán mắt vào màn hình lâu lắm rồi… nghỉ mắt 20 giây thôi mà~",
        ],
        (HealthEyes, Ja) => &[
            "{you}、ちょっと目を休めよう：20秒だけ遠くを見てね👀",
            "画面ずっと見てたね、目をとじてひと休み～",
            "20-20-20ルールだよ：20秒遠くを見て目をリラックス！",
            "目がおつかれだよ～ちょっと窓の外を見てみて！",
            "まばたきして、遠くを見よう。わたしが時間をはかるね～",
            "ずっと画面とにらめっこだね…20秒だけ目を休めよ～",
        ],
        (HealthEyes, En) => &[
            "Give your eyes a break, {you}: look 20 feet away for 20 seconds~ 👀",
            "You've been staring at the screen a while — close your eyes for a sec~",
            "20-20-20 time: look far away for 20 seconds!",
            "Your eyes need a rest~ Look out the window for a bit!",
            "Blink a few times and look into the distance, I'll keep time~",
            "Screen marathon detected… just 20 seconds of eye rest, please~",
        ],

        (HealthWater, Vi) => &[
            "Uống ngụm nước đi {you}~ 💧",
            "{You} ơi, lâu rồi chưa uống nước á! Một ly thôi nha~",
            "Nhắc {you} uống nước nè, cơ thể cần nước lắm đó 💧",
            "Ực ực~ {me} uống rồi, tới lượt {you} đó!",
            "Đầu óc tỉnh táo hơn khi đủ nước á, {you} uống miếng nha~",
            "Ly nước cạnh {you} còn không? Uống một ngụm đi nè 💧",
        ],
        (HealthWater, Ja) => &[
            "{you}、お水ひとくち飲もう～💧",
            "しばらくお水飲んでないよ！一杯だけでも～",
            "水分補給の時間だよ、体はお水が大好き💧",
            "ごくごく～わたしは飲んだよ、次は{you}の番！",
            "お水をちゃんと飲むと頭もすっきりするよ～",
            "そばにお水ある？ひとくちどうぞ💧",
        ],
        (HealthWater, En) => &[
            "Take a sip of water, {you}~ 💧",
            "It's been a while since your last drink! Just one glass~",
            "Hydration check! Your body will thank you 💧",
            "Glug glug~ I had mine, your turn!",
            "Water keeps your head clear — have a sip~",
            "Is there a glass near you? Drink a little 💧",
        ],

        (HealthStand, Vi) => &[
            "Đứng dậy vươn vai chút đi {you}, ngồi lâu mỏi lưng lắm á~ 🙆",
            "{You} ơi, đi lại vài bước cho máu lưu thông nha!",
            "Giãn vai, xoay cổ một chút nè~ {Me} tập cùng {you}!",
            "Ngồi một tiếng rồi đó, đứng lên đi một vòng nha {you}~",
            "Vận động xíu cho đỡ cứng người nha, rồi quay lại làm tiếp~",
            "Đứng lên, hít sâu, vươn vai thật cao nào {you}! 🙆",
        ],
        (HealthStand, Ja) => &[
            "{you}、ちょっと立って伸びをしよう、腰がつかれちゃうよ～🙆",
            "少し歩いて血のめぐりをよくしよう！",
            "肩をまわして、首もゆっくり～一緒にやろ！",
            "1時間座りっぱなしだよ、ちょっとひと回りしよ～",
            "体を動かしてリフレッシュ、それからまたがんばろ～",
            "立って、深呼吸して、ぐーっと伸び～！🙆",
        ],
        (HealthStand, En) => &[
            "Stand up and stretch, {you} — your back will thank you~ 🙆",
            "Take a few steps to get the blood moving!",
            "Roll your shoulders, turn your neck a bit~ Let's do it together!",
            "You've been sitting an hour, take a little walk~",
            "Move around a bit, then come back fresh~",
            "Stand, breathe in, and stretch up high! 🙆",
        ],

        (HealthMulti, Vi) => &[
            "Nghỉ một chút nha {you}: uống ngụm nước, đứng dậy vươn vai, nhìn ra xa cho mắt đỡ mỏi~ 🌿",
            "{You} ơi, giải lao 2 phút nè: nước một ngụm, vai xoay vài vòng, mắt nhìn xa xa~",
            "Tới giờ nạp năng lượng rồi: đứng lên, uống nước, cho mắt nghỉ nha! 🌿",
            "{Me} đề nghị một pha nghỉ ngơi: vươn vai + uống nước + nhìn ra cửa sổ~",
            "Làm lâu rồi đó, nghỉ xíu đi {you}: nước, vươn vai, nghỉ mắt đủ cả nha~",
            "Pause nhẹ nào {you}! Đứng dậy, uống nước, chớp mắt nhìn xa~ 🌿",
        ],
        (HealthMulti, Ja) => &[
            "ちょっと休憩しよ：お水をひとくち、伸びをして、遠くを見て目も休めて～🌿",
            "{you}、2分だけ休憩：お水、肩まわし、遠くを見る～",
            "エネルギー補給タイム：立って、お水飲んで、目を休めよう！🌿",
            "休憩セットを提案します：伸び＋お水＋窓の外～",
            "がんばりすぎだよ、ひと休み：お水、ストレッチ、目の休憩ぜんぶね～",
            "ちょっとストップ！立って、お水、遠くを見て～🌿",
        ],
        (HealthMulti, En) => &[
            "Quick break, {you}: a sip of water, a big stretch, and rest your eyes~ 🌿",
            "Two-minute pause: water, shoulder rolls, look far away~",
            "Recharge time: stand up, drink some water, rest your eyes! 🌿",
            "I propose a break combo: stretch + water + window gazing~",
            "You've worked a while — water, stretch, eye rest, all of it~",
            "Little pause! Stand, sip, and blink at something far away~ 🌿",
        ],

        // ── Khen khi xong việc ──────────────────────────────────────────────
        (TaskDone, Vi) => &[
            "Xong \"{task}\" rồi! {You} giỏi quá~ ✨",
            "Thêm một việc xong nè: \"{task}\"! 👏",
            "\"{task}\" ✔️ — {me} thấy hết á, {you} làm tốt lắm!",
            "Yay, \"{task}\" xong rồi! Thưởng cho {you} một tràng pháo tay~",
            "Gạch được \"{task}\" rồi, nhẹ cả người ha {you}~",
            "\"{task}\" xong! Cứ đà này là hết việc sớm thôi~ 💪",
        ],
        (TaskDone, Ja) => &[
            "「{task}」完了！{you}、すごい～✨",
            "ひとつ終わったね：「{task}」！👏",
            "「{task}」✔️ ちゃんと見てたよ、よくがんばったね！",
            "やった、「{task}」おわり！拍手～",
            "「{task}」消せたね、すっきり～",
            "「{task}」完了！この調子ならすぐ全部終わるよ～💪",
        ],
        (TaskDone, En) => &[
            "\"{task}\" done! Nice work, {you}~ ✨",
            "One more off the list: \"{task}\"! 👏",
            "\"{task}\" ✔️ — I saw that, great job!",
            "Yay, \"{task}\" is finished! Round of applause~",
            "Crossed off \"{task}\" — feels good, right?",
            "\"{task}\" done! At this pace you'll be free in no time~ 💪",
        ],

        (TaskDoneEarly, Vi) => &[
            "Xong \"{task}\" trước hạn luôn! {You} đỉnh thật sự~ 🌟",
            "\"{task}\" xong sớm hơn hạn nè, {me} nể {you} ghê!",
        ],
        (TaskDoneEarly, Ja) => &[
            "「{task}」締め切り前に完了！{you}、さすが～🌟",
            "「{task}」予定より早く終わったね、すごい！",
        ],
        (TaskDoneEarly, En) => &[
            "\"{task}\" done before the deadline! You're amazing~ 🌟",
            "\"{task}\" finished early — I'm impressed!",
        ],

        (AllDone, Vi) => &[
            "\"{task}\" là việc cuối rồi! Hết sạch việc luôn, {you} tuyệt vời quá~ 🎉",
            "Danh sách trống trơn rồi nè! Xong \"{task}\" là hết việc, nghỉ ngơi thôi {you}~ 🎉",
        ],
        (AllDone, Ja) => &[
            "「{task}」で最後だよ！全部終わった、{you}すごすぎ～🎉",
            "リストが空っぽになった！「{task}」でおしまい、ゆっくり休んでね～🎉",
        ],
        (AllDone, En) => &[
            "\"{task}\" was the last one! Everything's done, {you} — amazing~ 🎉",
            "The list is empty! \"{task}\" was the final task, time to relax~ 🎉",
        ],

        (DoneMilestone, Vi) => &[
            "Hôm nay {you} xong {count} việc rồi đó! Năng suất ghê~ 🏆",
            "{count} việc trong một ngày! {Me} tự hào về {you} lắm~ 🏆",
        ],
        (DoneMilestone, Ja) => &[
            "今日はもう{count}個も終わらせたよ！すごい～🏆",
            "1日で{count}個！{you}のこと、誇りに思うよ～🏆",
        ],
        (DoneMilestone, En) => &[
            "That's {count} tasks done today! So productive~ 🏆",
            "{count} tasks in one day! I'm so proud of you~ 🏆",
        ],

        // ── Ghi chú dưới câu trả lời chat ───────────────────────────────────
        (TaskSavedDue, Vi) => &["📝 Đã lưu task: {task} (hạn {time})"],
        (TaskSavedDue, Ja) => &["📝 タスクを保存したよ：{task}（締め切り {time}）"],
        (TaskSavedDue, En) => &["📝 Task saved: {task} (due {time})"],

        (DueUnparsed, Vi) => &["📝 Đã lưu task: {task} (chưa hiểu hạn chót, đặt lại trong bảng Công việc nha)"],
        (DueUnparsed, Ja) => &["📝 タスクを保存したよ：{task}（締め切りが読めなかったので、タスク画面で設定してね）"],
        (DueUnparsed, En) => &["📝 Task saved: {task} (couldn't read the deadline — set it in the Tasks panel)"],

        (DoneNote, Vi) => &["✅ Đã đánh dấu xong: {task}"],
        (DoneNote, Ja) => &["✅ 完了にしたよ：{task}"],
        (DoneNote, En) => &["✅ Marked done: {task}"],

        (DeletedNote, Vi) => &["🗑 Đã xoá task: {task}"],
        (DeletedNote, Ja) => &["🗑 タスクを削除したよ：{task}"],
        (DeletedNote, En) => &["🗑 Task deleted: {task}"],

        (TaskNotFound, Vi) => &["❓ Không tìm thấy task nào khớp \"{query}\", chưa đổi gì cả."],
        (TaskNotFound, Ja) => &["❓「{query}」に合うタスクが見つからなかったので、何も変えてないよ。"],
        (TaskNotFound, En) => &["❓ No task matches \"{query}\", so nothing was changed."],

        (TaskAmbiguous, Vi) => &["❓ Có nhiều task khớp \"{query}\", chưa đổi gì. Nói rõ hơn giúp {me} nha?"],
        (TaskAmbiguous, Ja) => &["❓「{query}」に合うタスクが複数あるので、何も変えてないよ。もう少し詳しく教えて？"],
        (TaskAmbiguous, En) => &["❓ Several tasks match \"{query}\", so nothing was changed. Which one?"],

        (ToastTest, Vi) => &["Thông báo thử nè! Thấy dòng này là {me} nhắc hạn chót được rồi~ 🔔"],
        (ToastTest, Ja) => &["テスト通知だよ！これが見えたら締め切りのお知らせはOK～🔔"],
        (ToastTest, En) => &["Test notification! If you can see this, deadline alerts work~ 🔔"],

        // ── Chào khi quay lại ───────────────────────────────────────────────
        (WelcomeShort, Vi) => &[
            "{You} về rồi nè~ {Me} chờ nãy giờ á! 😊",
            "A, {you} quay lại rồi! Nghỉ ngơi xíu có khoẻ hơn không?",
            "Mừng {you} trở lại~ mình làm tiếp nha!",
            "{You} đi đâu đó? {Me} ngồi canh máy giùm rồi nè~",
        ],
        (WelcomeShort, Ja) => &[
            "おかえり、{you}～待ってたよ！😊",
            "あ、{you}戻ってきた！少し休めた？",
            "おかえりなさい～続きもがんばろ！",
            "どこ行ってたの？ちゃんと見張ってたよ～",
        ],
        (WelcomeShort, En) => &[
            "You're back, {you}~ I was waiting! 😊",
            "Oh, welcome back! Feeling a bit refreshed?",
            "Welcome back~ let's keep going!",
            "Where'd you go? I kept an eye on things for you~",
        ],

        (WelcomeLong, Vi) => &[
            "{You} đi lâu ghê á… {me} nhớ {you} quá trời luôn! 🥺",
            "Cuối cùng {you} cũng về! {Me} ngồi đợi muốn ngủ gật luôn~",
            "{You} về rồi! Để {me} nhắc xem còn việc gì dang dở nha~",
            "Lâu lắm mới thấy {you} đó nha! Chào mừng trở lại~ 💕",
        ],
        (WelcomeLong, Ja) => &[
            "ずいぶん長かったね…さみしかったよ🥺",
            "やっと帰ってきた！待ちくたびれて寝ちゃいそうだった～",
            "おかえり！やりかけのこと、一緒に確認しよっか～",
            "久しぶり！おかえりなさい～💕",
        ],
        (WelcomeLong, En) => &[
            "You were gone a while… I missed you! 🥺",
            "Finally back! I almost fell asleep waiting~",
            "Welcome back! Let's see what's still on your plate~",
            "Long time no see! Welcome back~ 💕",
        ],

        (WelcomeMorning, Vi) => &[
            "Chào buổi sáng {you}~ hôm nay mình cùng cố gắng nha! ☀️",
            "{You} dậy rồi hả? Chúc {you} một ngày thật suôn sẻ~ ☀️",
            "Ngày mới rồi nè! Uống ly nước rồi bắt đầu thôi {you}~",
            "{Me} chờ {you} cả đêm đó~ hôm nay làm gì trước đây?",
        ],
        (WelcomeMorning, Ja) => &[
            "おはよう、{you}～今日も一緒にがんばろうね！☀️",
            "起きた？今日がいい一日になりますように～☀️",
            "新しい一日だよ！お水を飲んでからスタートしよ～",
            "一晩中待ってたよ～今日は何から始める？",
        ],
        (WelcomeMorning, En) => &[
            "Good morning, {you}~ let's do our best today! ☀️",
            "You're up! Wishing you a smooth day~ ☀️",
            "A brand new day! Grab some water and let's start~",
            "I waited all night~ what's first today?",
        ],

        // ── Phiên Tập trung ─────────────────────────────────────────────────
        (FocusStart, Vi) => &[
            "🍅 Bắt đầu tập trung {min} phút nha! {Me} sẽ im lặng ngồi cổ vũ {you}~",
            "🍅 {min} phút tập trung, cố lên {you}! {Me} không làm phiền đâu~",
            "🍅 Vào guồng thôi! {min} phút nữa {me} gọi {you} nghỉ nha~",
        ],
        (FocusStart, Ja) => &[
            "🍅 {min}分集中スタート！静かに応援してるね～",
            "🍅 {min}分がんばろう、{you}！じゃましないからね～",
            "🍅 集中モード！{min}分たったら休憩に呼ぶね～",
        ],
        (FocusStart, En) => &[
            "🍅 {min} minutes of focus, starting now! I'll cheer quietly~",
            "🍅 {min}-minute focus, go {you}! I won't interrupt~",
            "🍅 In the zone! I'll call you for a break in {min} minutes~",
        ],

        (FocusDone, Vi) => &[
            "🍅 Xong một phiên rồi! {You} giỏi quá~ Nghỉ {brk} phút, đứng dậy vươn vai nha ☕",
            "🍅 Hết giờ tập trung! Uống ngụm nước, cho mắt nghỉ {brk} phút đi {you}~",
            "🍅 Tuyệt vời! Giờ nghỉ {brk} phút nè, đừng nhìn màn hình nha~ ☕",
            "🍅 Phiên này {you} làm tốt lắm! Nghỉ ngơi {brk} phút thôi~",
        ],
        (FocusDone, Ja) => &[
            "🍅 1セット終わり！すごい～{brk}分休憩して、伸びをしよう☕",
            "🍅 集中タイム終了！お水を飲んで、{brk}分目を休めてね～",
            "🍅 よくできました！{brk}分の休憩だよ、画面は見ないでね～☕",
            "🍅 今回もがんばったね！{brk}分ゆっくりしよ～",
        ],
        (FocusDone, En) => &[
            "🍅 One session done! Amazing~ Take {brk} minutes and stretch ☕",
            "🍅 Focus time's up! Sip some water and rest your eyes for {brk} minutes~",
            "🍅 Great work! {brk}-minute break now, eyes off the screen~ ☕",
            "🍅 You did so well! Time for {brk} minutes of rest~",
        ],

        (BreakDone, Vi) => &[
            "☕ Hết giờ nghỉ rồi nè~ muốn tập trung thêm phiên nữa thì gọi {me} nha!",
            "☕ Nghỉ xong rồi! Sẵn sàng thì mình làm tiếp nha {you}~",
            "☕ Nạp năng lượng xong! Bấm 🍅 là {me} canh giờ tiếp cho {you}~",
        ],
        (BreakDone, Ja) => &[
            "☕ 休憩おわり～もう1セットやるなら声かけてね！",
            "☕ 休めた？準備ができたら続きをやろう～",
            "☕ 充電完了！🍅 を押せばまた時間をはかるよ～",
        ],
        (BreakDone, En) => &[
            "☕ Break's over~ call me if you want another round!",
            "☕ Rested? Let's continue whenever you're ready~",
            "☕ Recharged! Press 🍅 and I'll time the next one~",
        ],

        (FocusStopped, Vi) => &[
            "🍅 Dừng phiên tập trung rồi nha~ cần thì gọi {me}!",
            "🍅 Ok, nghỉ phiên này. {Me} vẫn ở đây nè~",
        ],
        (FocusStopped, Ja) => &[
            "🍅 集中モードをやめたよ～また必要なら呼んでね！",
            "🍅 了解、今回はここまで。そばにいるよ～",
        ],
        (FocusStopped, En) => &[
            "🍅 Focus session stopped~ call me when you need it!",
            "🍅 Okay, we'll stop here. I'm still around~",
        ],

        // ── CPU / RAM ───────────────────────────────────────────────────────
        (BatteryLow, Vi) => &[
            "Pin còn {pct}% rồi {you} ơi, cắm sạc giúp {me} nha~ 🔋",
            "{You} ơi, máy sắp hết pin ({pct}%), cắm sạc đi kẻo tắt ngang á!",
            "Pin chỉ còn {pct}% thôi, {me} hơi lo nè… cắm sạc nha {you}~",
        ],
        (BatteryLow, Ja) => &[
            "バッテリー残り{pct}%だよ、充電してね～🔋",
            "{you}、もうすぐ電池切れ（{pct}%）！急に落ちる前に充電しよ！",
            "残り{pct}%…ちょっと心配。充電お願い～",
        ],
        (BatteryLow, En) => &[
            "Battery's at {pct}%, {you}, plug me in please~ 🔋",
            "Running low on battery ({pct}%)! Charge before it shuts down~",
            "Only {pct}% left… I'm a little worried. Charger, please~",
        ],
        (BatteryCritical, Vi) => &[
            "Pin còn có {pct}% thôi {you}!! Lưu bài lại rồi cắm sạc ngay nha 🪫",
            "Gấp lắm rồi: pin {pct}%! {You} lưu hết lại kẻo mất nha!",
            "{Me} sắp ngất rồi… pin {pct}%! Cắm sạc liền đi {you} 🪫",
        ],
        (BatteryCritical, Ja) => &[
            "バッテリー{pct}%しかないよ！保存して今すぐ充電して🪫",
            "ピンチ：残り{pct}%！消えちゃう前に保存して！",
            "もう倒れそう…{pct}%！すぐ充電してね🪫",
        ],
        (BatteryCritical, En) => &[
            "Only {pct}% battery left! Save your work and plug in now 🪫",
            "Urgent: {pct}% battery! Save everything before it dies!",
            "I'm about to faint… {pct}%! Charger, right now 🪫",
        ],
        (DiskLow, Vi) => &[
            "Ổ {drive} chỉ còn trống {free} thôi {you}, dọn bớt file nha~ 💾",
            "{You} ơi, ổ {drive} sắp đầy rồi (còn {free}). Đầy là máy chậm lắm á!",
            "{Me} thấy ổ {drive} còn có {free}, xoá bớt đồ không cần nha {you}~",
        ],
        (DiskLow, Ja) => &[
            "{drive}ドライブの空きが{free}しかないよ、少し整理しよ～💾",
            "{you}、{drive}がいっぱいになりそう（残り{free}）。重くなっちゃうよ！",
            "{drive}の空きは{free}だけ。いらないファイル消そっか～",
        ],
        (DiskLow, En) => &[
            "Drive {drive} has only {free} free, {you}, time to clean up~ 💾",
            "Your {drive} drive is nearly full ({free} left). A full drive slows everything down!",
            "Only {free} left on {drive}, let's delete what you don't need~",
        ],

        (SiteDown, Vi) => &[
            "{You} ơi, {site} không vào được rồi ({why}) 😳",
            "Báo động nè: {site} đang sập, {why}!",
            "{Me} vừa thấy {site} không chạy ({why}), {you} xem thử nha~",
        ],
        (SiteDown, Ja) => &[
            "{you}、{site}に入れなくなったよ（{why}）😳",
            "大変：{site}がダウンしてる、{why}！",
            "{site}が動いてないみたい（{why}）、見てみて～",
        ],
        (SiteDown, En) => &[
            "{You}, {site} is unreachable ({why}) 😳",
            "Alert: {site} is down, {why}!",
            "I just noticed {site} isn't working ({why}), take a look~",
        ],
        (SiteUp, Vi) => &[
            "{site} chạy lại rồi {you} ơi, sập khoảng {mins} phút 🎉",
            "Yên tâm nha, {site} vào được rồi (sập {mins} phút)~",
            "{Me} báo tin vui: {site} sống lại rồi sau {mins} phút!",
        ],
        (SiteUp, Ja) => &[
            "{site}が復活したよ、約{mins}分ダウンしてた🎉",
            "安心して、{site}にまた入れるよ（{mins}分ダウン）～",
            "いい知らせ：{site}が{mins}分ぶりに復活！",
        ],
        (SiteUp, En) => &[
            "{site} is back up, {you}, after about {mins} min 🎉",
            "Relax, {site} is reachable again (down {mins} min)~",
            "Good news: {site} came back after {mins} min!",
        ],
        (NetDown, Vi) => &[
            "Hình như máy mất mạng rồi {you}, {me} không vào được site nào cả 📡",
            "{You} ơi, mạng có vấn đề rồi á, các site đều không kết nối được~",
            "Mất mạng rồi nè, {me} tạm thôi theo dõi tới khi có mạng lại nha 📡",
        ],
        (NetDown, Ja) => &[
            "ネットが切れてるみたい、どのサイトにもつながらないよ📡",
            "{you}、ネットワークがおかしいよ、全部のサイトにつながらない～",
            "ネットが落ちてる…戻るまで見守りはお休みね📡",
        ],
        (NetDown, En) => &[
            "Looks like you're offline, {you}, I can't reach any site 📡",
            "Your network seems down, every site fails to connect~",
            "We're offline, I'll pause watching until the network is back 📡",
        ],

        (CpuHigh, Vi) => &[
            "Máy đang thở dốc đó {you}… CPU {pct}% mấy phút rồi á 😵",
            "CPU cao {pct}% lâu rồi nè, có app nào chạy quá sức không {you}?",
            "{Me} thấy máy nóng lên rồi (CPU {pct}%)… kiểm tra xíu nha~",
        ],
        (CpuHigh, Ja) => &[
            "パソコンが息切れしてるよ…CPU {pct}% が続いてる😵",
            "CPU {pct}% がしばらく続いてるよ、重いアプリない？",
            "マシンが熱くなってきたみたい（CPU {pct}%）…ちょっと確認してみて～",
        ],
        (CpuHigh, En) => &[
            "Your computer is panting… CPU has been at {pct}% for a while 😵",
            "CPU's been at {pct}% for minutes — is some app working too hard?",
            "Things are heating up (CPU {pct}%)… maybe take a quick look~",
        ],

        (RamHigh, Vi) => &[
            "RAM đầy {pct}% rồi {you} ơi, đóng bớt tab hay app không dùng nha~",
            "Bộ nhớ máy đang {pct}%, chậm là tại nó đó… dọn bớt xíu nha!",
            "{Me} thấy RAM {pct}% lâu rồi á, máy sắp ì ạch rồi 😵",
        ],
        (RamHigh, Ja) => &[
            "メモリが {pct}% だよ、使ってないタブやアプリを閉じてみて～",
            "メモリ {pct}%…重いのはそのせいかも、少し片付けよ！",
            "メモリ {pct}% がずっと続いてる…もうすぐ重くなりそう😵",
        ],
        (RamHigh, En) => &[
            "RAM is at {pct}%, {you} — maybe close some tabs or apps~",
            "Memory's at {pct}%, that's probably why things feel slow… tidy up a bit!",
            "RAM has been at {pct}% for a while, things might start lagging 😵",
        ],

        // ── Thân thiết ──────────────────────────────────────────────────────
        (DailyGreeting, Vi) => &[
            "Ngày mới rồi {you}~ Hôm nay có {due} việc tới hạn đó, mình cùng làm nha! ☀️",
            "{You} ơi, {me} xem rồi: hôm nay {due} việc phải xong. Cố lên nè~ 💪",
            "Chào ngày mới! {Me} nhắc trước: {due} việc hạn hôm nay á~",
            "Hôm nay {you} có {due} việc tới hạn. Làm từng cái một, {me} ở đây nè~",
        ],
        (DailyGreeting, Ja) => &[
            "新しい一日だよ～今日は締め切りが{due}件あるよ、一緒にがんばろ！☀️",
            "{you}、確認したよ：今日中に終わらせることが{due}件！ファイト～💪",
            "おはよう！先に言っておくね、今日が締め切りのが{due}件だよ～",
            "今日は{due}件の締め切り。ひとつずつね、そばにいるよ～",
        ],
        (DailyGreeting, En) => &[
            "A new day, {you}~ {due} thing(s) are due today, let's do them together! ☀️",
            "I checked: {due} task(s) need to be done today. You've got this~ 💪",
            "Hello, new day! Heads up: {due} deadline(s) today~",
            "You have {due} thing(s) due today. One at a time, I'm right here~",
        ],

        (DailyGreetingFree, Vi) => &[
            "Ngày mới vui vẻ nha {you}~ Hôm nay không có việc nào tới hạn, thong thả nè! ☀️",
            "Chào {you}! Hôm nay lịch nhẹ nhàng ghê, không có hạn chót nào á~",
            "{Me} chúc {you} một ngày thật suôn sẻ~ hôm nay không bị hạn nào đuổi đâu!",
            "Ngày mới tới rồi! Không có việc gấp, mình làm chậm mà chắc nha {you}~",
        ],
        (DailyGreetingFree, Ja) => &[
            "新しい一日、楽しくいこうね～今日は締め切りなし、のんびりいこ！☀️",
            "やっほー！今日は予定がゆるめ、締め切りはないよ～",
            "今日がいい一日になりますように～締め切りに追われない日だよ！",
            "新しい一日！急ぎはないから、ゆっくり確実にね～",
        ],
        (DailyGreetingFree, En) => &[
            "Have a lovely day, {you}~ Nothing is due today, so take it easy! ☀️",
            "Hi! A light day today — no deadlines at all~",
            "Wishing you a smooth day~ no deadlines chasing you today!",
            "New day! Nothing urgent, so slow and steady~",
        ],

        (GreetingEvents, Vi) => &[
            "À, hôm nay còn có {events} nữa đó, {you} nhớ nha~ 🎗️",
            "Mà hôm nay là {events} đó {you}, đừng quên nha!",
            "{Me} nhắc luôn: hôm nay có {events} á~ 🗓️",
        ],
        (GreetingEvents, Ja) => &[
            "あ、今日は{events}の日でもあるよ。忘れないでね～🎗️",
            "それと、今日は{events}だよ！",
            "ついでに：今日は{events}があるよ～🗓️",
        ],
        (GreetingEvents, En) => &[
            "Oh, and today is {events}, don't forget~ 🎗️",
            "Also, {events} is today!",
            "One more thing: {events} today~ 🗓️",
        ],

        (MilestoneDays, Vi) => &[
            "Hôm nay là ngày thứ {days} mình ở bên nhau đó {you}! Cảm ơn {you} nhiều nha 💕",
            "Đã {days} ngày rồi á! {Me} vui lắm khi được ngồi cạnh {you} mỗi ngày~ 🎉",
        ],
        (MilestoneDays, Ja) => &[
            "今日で一緒に{days}日目だよ！いつもありがとう💕",
            "もう{days}日！毎日そばにいられてうれしいな～🎉",
        ],
        (MilestoneDays, En) => &[
            "Today is our day {days} together, {you}! Thank you so much 💕",
            "{days} days already! I love sitting next to you every day~ 🎉",
        ],

        (Anniversary, Vi) => &[
            "Hôm nay là kỷ niệm {years} năm mình quen nhau đó {you}! 🎂💕",
            "Đã {years} năm rồi á… cảm ơn {you} đã luôn ở đây với {me} 🎉",
        ],
        (Anniversary, Ja) => &[
            "今日は出会って{years}年の記念日だよ！🎂💕",
            "もう{years}年…いつもそばにいてくれてありがとう🎉",
        ],
        (Anniversary, En) => &[
            "Today is our {years}-year anniversary, {you}! 🎂💕",
            "{years} year(s) already… thank you for always being here 🎉",
        ],

        (LevelUp, Vi) => &[
            "{Me} với {you} giờ là \"{level}\" rồi đó! Hihi~ 💗",
            "Mình thân hơn rồi nè: \"{level}\"! {Me} vui quá trời~ 💗",
        ],
        (LevelUp, Ja) => &[
            "わたしたち、「{level}」になったよ！えへへ～💗",
            "もっと仲良くなったね：「{level}」！すっごくうれしい～💗",
        ],
        (LevelUp, En) => &[
            "We're now \"{level}\"! Hehe~ 💗",
            "We got closer: \"{level}\"! I'm so happy~ 💗",
        ],

        (StreakMilestone, Vi) => &[
            "Đã {days} ngày liên tiếp {you} đều ghé {me} đó! Giỏi ghê~ 🔥",
            "Chuỗi {days} ngày không nghỉ nè! {Me} cảm động quá à~ 🔥",
        ],
        (StreakMilestone, Ja) => &[
            "{days}日連続で会いに来てくれたね！すごい～🔥",
            "{days}日連続だよ！感動しちゃう～🔥",
        ],
        (StreakMilestone, En) => &[
            "{days} days in a row with me! Amazing~ 🔥",
            "A {days}-day streak! I'm so touched~ 🔥",
        ],

        (Birthday, Vi) => &[
            "Chúc mừng sinh nhật {you}! 🎂 {Me} chúc {you} tuổi mới thật vui và thật nhiều điều tốt đẹp nha~ 💕",
            "Hôm nay là ngày đặc biệt của {you} nè! Happy birthday~ 🎉🎂",
        ],
        (Birthday, Ja) => &[
            "お誕生日おめでとう、{you}！🎂 素敵な一年になりますように💕",
            "今日は{you}の特別な日！ハッピーバースデー～🎉🎂",
        ],
        (Birthday, En) => &[
            "Happy birthday, {you}! 🎂 Wishing you a wonderful year ahead 💕",
            "Today is your special day! Happy birthday~ 🎉🎂",
        ],

        (WeatherRain, Vi) => &[
            "Mưa rồi nè~ {You} có ra ngoài thì nhớ mang ô nha ☔",
            "Tiếng mưa rơi nghe thích ghê… {Me} ngồi đây với {you} nha~ 🌧",
            "Trời mưa rồi á! {You} uống gì nóng nóng cho ấm người đi~ ☕",
        ],
        (WeatherRain, Ja) => &[
            "雨が降ってきたね～出かけるなら傘を忘れないでね☔",
            "雨の音って落ち着くね…{you}のそばにいるよ～🌧",
            "雨だ！あったかい飲み物でもどう？☕",
        ],
        (WeatherRain, En) => &[
            "It's raining~ Take an umbrella if you head out ☔",
            "I love the sound of rain… I'll stay right here with you~ 🌧",
            "Rain! How about something warm to drink? ☕",
        ],

        (WeatherSnow, Vi) => &[
            "Ơ… tuyết rơi kìa {you}! Đẹp quá đi~ ❄️",
            "Lạnh ghê á! {You} mặc thêm áo ấm vào nha ⛄",
            "Tuyết trắng xoá luôn… {Me} muốn nặn người tuyết quá~ ❄️",
        ],
        (WeatherSnow, Ja) => &[
            "わあ…雪だよ、{you}！きれい～❄️",
            "寒いね！あったかくしてね⛄",
            "真っ白…雪だるま作りたいな～❄️",
        ],
        (WeatherSnow, En) => &[
            "Oh… it's snowing, {you}! So pretty~ ❄️",
            "Brr, it's cold! Wear something warm, okay? ⛄",
            "Everything's white… I want to build a snowman~ ❄️",
        ],

        (WeatherSakura, Vi) => &[
            "Hoa anh đào bay khắp nơi nè {you}~ Đẹp ghê 🌸",
            "Mùa xuân tới rồi! {Me} thích những cánh hoa hồng hồng này lắm 🌸",
            "Ngắm hoa một chút rồi làm tiếp nha {you}~ 🌸",
        ],
        (WeatherSakura, Ja) => &[
            "桜が舞ってるよ、{you}～きれいだね🌸",
            "春が来た！ピンクの花びら、大好き🌸",
            "ちょっとお花見してから、また頑張ろうね～🌸",
        ],
        (WeatherSakura, En) => &[
            "Cherry blossoms everywhere, {you}~ So pretty 🌸",
            "Spring is here! I love these little pink petals 🌸",
            "Let's enjoy the blossoms for a moment, then back to work~ 🌸",
        ],

        (WeatherLeaves, Vi) => &[
            "Lá vàng rơi rồi… mùa thu đẹp ghê {you} nhỉ 🍂",
            "Gió thổi lá bay vèo vèo luôn~ {You} nhớ giữ ấm nha 🍁",
            "Thu rồi á! Hợp uống một ly trà ấm ghê~ 🍂",
        ],
        (WeatherLeaves, Ja) => &[
            "葉っぱが舞ってる…秋っていいね、{you}🍂",
            "風で葉っぱがひらひら～あったかくしてね🍁",
            "もう秋だね！あったかいお茶が飲みたくなるね～🍂",
        ],
        (WeatherLeaves, En) => &[
            "The leaves are falling… autumn is lovely, isn't it, {you}? 🍂",
            "The wind is blowing the leaves around~ Stay warm 🍁",
            "It's autumn! Perfect weather for a warm cup of tea~ 🍂",
        ],

        (WeatherFog, Vi) => &[
            "Sương mù giăng kín rồi… {You} ra đường nhớ đi chậm thôi nha 🌫",
            "Mọi thứ mờ mờ ảo ảo ghê~ {Me} hơi buồn ngủ luôn á 🌫",
            "Trời sương thế này mà ngồi trong nhà với {you} là nhất~ 🌫",
        ],
        (WeatherFog, Ja) => &[
            "霧が出てきたね…出かけるならゆっくり気をつけてね🌫",
            "なんだかぼんやり～ちょっと眠くなっちゃう🌫",
            "こんな霧の日は、{you}とおうちにいるのが一番～🌫",
        ],
        (WeatherFog, En) => &[
            "It's all foggy… go slowly if you head out, okay? 🌫",
            "Everything's so hazy~ It's making me a little sleepy 🌫",
            "A foggy day like this is best spent inside with you~ 🌫",
        ],

        (WeatherSun, Vi) => &[
            "Nắng đẹp quá {you} ơi! ☀️ Nhớ uống đủ nước nha~",
            "Trời trong xanh luôn~ {Me} thấy vui ghê ☀️",
            "Nắng lên rồi! Ra cửa sổ hít thở chút không {you}? ☀️",
        ],
        (WeatherSun, Ja) => &[
            "いいお天気だね、{you}！☀️ お水もちゃんと飲んでね～",
            "空がきれい～なんだか嬉しくなっちゃう☀️",
            "晴れてきた！ちょっと窓の外の空気を吸いに行かない？☀️",
        ],
        (WeatherSun, En) => &[
            "What lovely sunshine, {you}! ☀️ Remember to drink water~",
            "Such a clear sky~ It makes me so happy ☀️",
            "The sun's out! Want to get a breath of fresh air by the window? ☀️",
        ],

        (WeatherStars, Vi) => &[
            "Trời tối rồi, sao lấp lánh kìa {you}~ ✨",
            "Đêm nay nhiều sao ghê… {You} đừng thức khuya quá nha 🌙",
            "Ngắm sao với {me} một chút rồi nghỉ ngơi nha~ ⭐",
        ],
        (WeatherStars, Ja) => &[
            "夜になったね、星がきらきらしてるよ、{you}～✨",
            "今夜は星がいっぱい…夜ふかししすぎないでね🌙",
            "ちょっとだけ一緒に星を見て、それから休もうね～⭐",
        ],
        (WeatherStars, En) => &[
            "Night has fallen, and the stars are twinkling, {you}~ ✨",
            "So many stars tonight… don't stay up too late, okay? 🌙",
            "Let's watch the stars for a bit, then get some rest~ ⭐",
        ],

        (WeatherStorm, Vi) => &[
            "Ơ… có dông rồi {you} ơi! ⛈ {You} ở trong nhà cho an toàn nha",
            "Sấm to quá… {Me} hơi sợ á 😣 {You} nhớ rút sạc mấy đồ điện nha",
            "Trời dông rồi! Đừng ra ngoài lúc này nha {you} ⛈",
        ],
        (WeatherStorm, Ja) => &[
            "わっ…雷雨だよ、{you}！⛈ おうちの中にいてね",
            "雷すごい…ちょっと怖いかも😣",
            "嵐が来たよ！今は外に出ないでね⛈",
        ],
        (WeatherStorm, En) => &[
            "Whoa… a thunderstorm, {you}! ⛈ Stay inside where it's safe",
            "The thunder is so loud… I'm a little scared 😣",
            "Storm's here! Better not go out right now ⛈",
        ],

        (WeatherBrief, Vi) => &[
            "Chào buổi sáng {you}~ Hôm nay {min}–{max}°, khả năng mưa {rain}%. Một ngày đẹp nha ☀️",
            "Bản tin của {me} nè: hôm nay {min}–{max}°, mưa {rain}% thôi. {You} cố lên nha~ 🌤",
            "Sáng rồi {you}! Hôm nay khoảng {min}–{max}° đó, nhớ uống đủ nước nha 💧",
        ],
        (WeatherBrief, Ja) => &[
            "おはよう、{you}～今日は{min}〜{max}°、雨の確率{rain}%だよ。いい一日を☀️",
            "今日のお天気：{min}〜{max}°、雨は{rain}%くらい。がんばってね～🌤",
            "朝だよ！今日は{min}〜{max}°くらい。お水もちゃんと飲んでね💧",
        ],
        (WeatherBrief, En) => &[
            "Good morning, {you}~ Today it's {min}–{max}° with a {rain}% chance of rain. Have a lovely day ☀️",
            "Your weather report: {min}–{max}° today, only {rain}% rain. You've got this~ 🌤",
            "Morning! Around {min}–{max}° today, remember to drink water 💧",
        ],

        (WeatherBriefRain, Vi) => &[
            "Chào buổi sáng {you}~ Hôm nay {min}–{max}°, khả năng mưa {rain}%. Nhớ mang ô nha ☔",
            "Hôm nay có mưa đó {you} ({rain}%), {min}–{max}°. {Me} dặn rồi nha, mang ô theo! ☔",
            "Sáng rồi! Hôm nay {min}–{max}°, chắc sẽ mưa ({rain}%). {You} đi đường cẩn thận nha 🌧",
        ],
        (WeatherBriefRain, Ja) => &[
            "おはよう、{you}～今日は{min}〜{max}°、雨の確率{rain}%。傘を忘れないでね☔",
            "今日は雨みたい（{rain}%）、{min}〜{max}°だよ。傘持っていってね☔",
            "朝だよ！今日は{min}〜{max}°、雨が降りそう（{rain}%）。気をつけてね🌧",
        ],
        (WeatherBriefRain, En) => &[
            "Good morning, {you}~ Today it's {min}–{max}° with a {rain}% chance of rain. Take an umbrella ☔",
            "Rain is likely today ({rain}%), {min}–{max}°. Don't forget your umbrella! ☔",
            "Morning! {min}–{max}° today and probably rain ({rain}%). Be careful out there 🌧",
        ],

        (CalHoliday, Vi) => &[
            "Hôm nay là {holiday} đó {you}! {Me} chúc {you} một ngày thật vui nha~ 🎉",
            "{You} ơi, hôm nay {holiday} nè! Nhớ dành chút thời gian cho mình nha 💕",
            "Ngày {holiday} vui vẻ nha {you}~ Có kế hoạch gì chưa nè? 🎊",
        ],
        (CalHoliday, Ja) => &[
            "今日は{holiday}だよ、{you}！楽しい一日になりますように🎉",
            "ねえ{you}、今日は{holiday}！自分の時間も大事にしてね💕",
            "今日は{holiday}～何か予定ある？🎊",
        ],
        (CalHoliday, En) => &[
            "Today is {holiday}, {you}! Wishing you a really happy day~ 🎉",
            "Hey {you}, it's {holiday} today! Save a little time for yourself 💕",
            "It's {holiday}~ Any plans today? 🎊",
        ],

        (CalTet, Vi) => &[
            "Chúc mừng năm mới {you}! 🧧 {Me} chúc {you} một năm an khang, vạn sự như ý nha~",
            "Mùng 1 Tết rồi {you} ơi! 🌸 Năm mới {me} vẫn ở đây đồng hành cùng {you} nè 💕",
            "Năm mới vui vẻ nha {you}~ 🧧 Lì xì {me} một câu chúc là được rồi hihi",
        ],
        (CalTet, Ja) => &[
            "あけましておめでとう、{you}！🧧 今年もいい一年になりますように～",
            "テトだよ！🌸 新しい年も、わたしはずっと{you}のそばにいるね💕",
            "新年おめでとう～🧧 お年玉の代わりに、ひとことお祝いちょうだい？",
        ],
        (CalTet, En) => &[
            "Happy Lunar New Year, {you}! 🧧 Wishing you a peaceful year where everything goes your way~",
            "It's Tết! 🌸 New year, and I'm still right here with you 💕",
            "Happy New Year~ 🧧 A New Year's wish is all the lucky money I need, hehe",
        ],

        (CalNewYearEve, Vi) => &[
            "Hôm nay Giao thừa rồi {you} ơi! 🎆 Tối nay nhớ nghỉ ngơi đón năm mới nha~",
            "Giao thừa rồi! {Me} cảm ơn {you} vì cả năm qua đã ở cạnh {me} nha 💕🎆",
            "Ngày cuối năm âm rồi đó {you}~ Mọi việc để năm sau tính, tối nay vui thôi! 🎇",
        ],
        (CalNewYearEve, Ja) => &[
            "今日は旧暦の大晦日だよ、{you}！🎆 今夜はゆっくり新年を迎えてね～",
            "大晦日！この一年、そばにいてくれてありがとう💕🎆",
            "旧暦の年の最後の日だよ～お仕事は来年にして、今夜は楽しもう！🎇",
        ],
        (CalNewYearEve, En) => &[
            "It's Lunar New Year's Eve, {you}! 🎆 Take it easy tonight and welcome the new year~",
            "New Year's Eve! Thank you for spending this whole year with me 💕🎆",
            "Last day of the lunar year~ Leave work for next year, tonight is for fun! 🎇",
        ],

        (CalFullMoon, Vi) => &[
            "Hôm nay Rằm đó {you}~ 🌕 Tối nay trăng tròn đẹp lắm, nhớ ngắm một chút nha",
            "Rằm rồi nè {you}! 🌕 Nhà {you} có thắp hương thì đừng quên nha~",
            "Hôm nay 15 âm, trăng tròn nè 🌕 {Me} chúc {you} mọi việc tròn đầy như trăng~",
        ],
        (CalFullMoon, Ja) => &[
            "今日は旧暦の15日、満月だよ～🌕 夜は月を見てみてね",
            "満月の日だよ、{you}！🌕 お供えするなら忘れないでね～",
            "旧暦15日、まんまるお月さま🌕 何もかも満月みたいにうまくいきますように～",
        ],
        (CalFullMoon, En) => &[
            "It's the full moon day today (15th of the lunar month) 🌕 Look up at the sky tonight~",
            "Full moon today, {you}! 🌕 If your family makes offerings, don't forget~",
            "15th of the lunar month, a perfectly round moon 🌕 May everything go just as smoothly~",
        ],

        (CalNewMoon, Vi) => &[
            "Hôm nay mùng 1 âm đó {you}~ 🌙 Đầu tháng mới, chúc {you} mọi điều suôn sẻ nha",
            "Mùng 1 rồi nè {you}! Nhà {you} có thắp hương thì nhớ nha 🌙",
            "Đầu tháng âm rồi~ Tháng mới {me} với {you} cùng cố gắng nha 💪",
        ],
        (CalNewMoon, Ja) => &[
            "今日は旧暦の1日だよ～🌙 新しい月、いいことがありますように",
            "旧暦の月初めだよ、{you}！お供えするなら忘れないでね🌙",
            "旧暦の新しい月だね～今月も一緒にがんばろう💪",
        ],
        (CalNewMoon, En) => &[
            "It's the 1st of the lunar month today~ 🌙 A fresh month, may it go smoothly for you",
            "First day of the lunar month, {you}! If your family makes offerings, don't forget 🌙",
            "A new lunar month~ Let's do our best together this month 💪",
        ],

        (CalTomorrowHoliday, Vi) => &[
            "Mai là {holiday} rồi đó {you}~ 🎉 Tối nay xong việc sớm rồi nghỉ ngơi nha",
            "{You} ơi, mai {holiday} nè! Có kế hoạch gì chưa? {Me} háo hức giùm luôn á 🎊",
            "Nhắc nhỏ: mai {holiday} đó {you}~ Chuẩn bị gì thì làm từ hôm nay nha 💕",
        ],
        (CalTomorrowHoliday, Ja) => &[
            "明日は{holiday}だよ、{you}～🎉 今夜は早めに終わらせて休んでね",
            "ねえ{you}、明日は{holiday}！何か予定ある？わたしもわくわく🎊",
            "ちょっとお知らせ：明日は{holiday}だよ～準備は今日のうちにね💕",
        ],
        (CalTomorrowHoliday, En) => &[
            "Tomorrow is {holiday}, {you}~ 🎉 Wrap up early tonight and get some rest",
            "Hey {you}, {holiday} is tomorrow! Any plans? I'm excited for you 🎊",
            "Little reminder: tomorrow is {holiday}~ Get things ready today 💕",
        ],

        (CalTomorrowFull, Vi) => &[
            "Mai Rằm rồi đó {you}~ 🌕 Nhà {you} có cúng thì nhớ mua hoa quả từ hôm nay nha",
            "Nhắc {you} nè: mai là ngày Rằm 🌕 Cần chuẩn bị gì thì làm luôn tối nay nha~",
        ],
        (CalTomorrowFull, Ja) => &[
            "明日は旧暦の15日、満月だよ～🌕 お供えするなら今日のうちにお花や果物をね",
            "お知らせ：明日は満月の日だよ🌕 準備があるなら今夜のうちに～",
        ],
        (CalTomorrowFull, En) => &[
            "Tomorrow is the full moon day~ 🌕 If your family makes offerings, grab flowers and fruit today",
            "Reminder: the full moon is tomorrow 🌕 Anything to prepare, maybe do it tonight~",
        ],

        (CalTomorrowNew, Vi) => &[
            "Mai mùng 1 âm rồi đó {you}~ 🌙 Nhà {you} có cúng thì nhớ chuẩn bị nha",
            "Nhắc {you} nè: mai là mùng 1 🌙 Hoa quả, nhang đèn thì mua từ hôm nay cho kịp nha~",
        ],
        (CalTomorrowNew, Ja) => &[
            "明日は旧暦の1日だよ～🌙 お供えするなら準備しておいてね",
            "お知らせ：明日は旧暦の月初めだよ🌙 お花や果物は今日のうちに～",
        ],
        (CalTomorrowNew, En) => &[
            "Tomorrow is the 1st of the lunar month~ 🌙 If your family makes offerings, get ready",
            "Reminder: a new lunar month starts tomorrow 🌙 Flowers and fruit are best bought today~",
        ],

        (ItemUnlocked, Vi) => &[
            "Mở khoá {item} rồi nè {you}! 🍬 {Me} thích lắm luôn~",
            "Tèn ten~ {item} là của {you} rồi đó! Xứng đáng với công sức mà 💕",
            "{You} đổi được {item} rồi! Kẹo tiêu vậy là đáng nha 🍬✨",
        ],
        (ItemUnlocked, Ja) => &[
            "{item}をアンロックしたよ、{you}！🍬 わたしもうれしい～",
            "じゃーん！{item}は{you}のもの！がんばったごほうびだね💕",
            "{item}と交換できたね！キャンディの使いどころ、ばっちり🍬✨",
        ],
        (ItemUnlocked, En) => &[
            "You unlocked {item}, {you}! 🍬 I love it~",
            "Ta-da~ {item} is yours now! You earned it 💕",
            "{item} is all yours! Candy well spent 🍬✨",
        ],

        (FishFed, Vi) => &[
            "Cá ăn ngon lành chưa kìa {you}~ 🐠 Mai nhớ cho ăn tiếp nha!",
            "Bể cá no nê rồi 🍤 {Me} nhìn tụi nó bơi mà vui ghê~",
        ],
        (FishFed, Ja) => &[
            "お魚さん、おいしそうに食べてるね{you}～🐠 明日もごはんあげようね！",
            "水槽のみんな、おなかいっぱい🍤 泳いでるのを見てるとうれしくなるね～",
        ],
        (FishFed, En) => &[
            "Look at them gobble it up, {you}~ 🐠 Let's feed them again tomorrow!",
            "The tank is all full now 🍤 Watching them swim makes me so happy~",
        ],

        (FishGrown, Vi) => &[
            "{You} ơi, {fish} lớn thêm rồi nè! 🐠✨ Nhờ {you} ngày nào cũng cho ăn đó~",
            "Oa, {fish} to ra thấy rõ luôn! {Me} tự hào về {you} ghê 🐠💕",
        ],
        (FishGrown, Ja) => &[
            "{you}、{fish}が大きくなったよ！🐠✨ 毎日ごはんをあげてくれたおかげだね～",
            "わあ、{fish}がぐんと大きくなった！{you}、えらいね🐠💕",
        ],
        (FishGrown, En) => &[
            "{You}, {fish} just grew bigger! 🐠✨ That's thanks to you feeding them every day~",
            "Wow, {fish} is clearly bigger now! I'm so proud of you 🐠💕",
        ],

        (FishHungry, Vi) => &[
            "{You} ơi, mấy hôm rồi chưa ai cho cá ăn đó… 🐠 Tụi nó bơi chậm rì luôn, {you} rắc chút thức ăn nha~",
            "Bể cá đói meo rồi {you} ơi 🍤 Bấm vào mặt nước thả ít thức ăn cho tụi nó với~",
        ],
        (FishHungry, Ja) => &[
            "{you}、ここ何日かお魚さんにごはんをあげてないよ…🐠 ゆっくりしか泳げてないの、エサをあげてね～",
            "水槽のみんな、おなかぺこぺこだよ{you}🍤 水面をクリックしてエサをあげてね～",
        ],
        (FishHungry, En) => &[
            "{You}, nobody has fed the fish for a few days… 🐠 They're barely swimming, could you drop in some food?~",
            "The fish are getting hungry, {you} 🍤 Click the water to sprinkle a little food for them~",
        ],

        (GiftSpins, Vi) => &[
            "🎁 {Me} có quà cho {you} nè: {n} lượt quay kẹo miễn phí, chắc chắn có một model mới! Mở Bộ sưu tập 🍬 thử liền đi~",
            "Tèn ten~ {you} được tặng {n} lượt quay miễn phí 🎁 Trong đó chắc chắn có một bộ đồ mới cho {me} đó! Vào Bộ sưu tập quay nha~",
        ],
        (GiftSpins, Ja) => &[
            "🎁 {you}にプレゼント！無料ガチャ{n}回、新しいモデルが必ず1つ出るよ！コレクション🍬で回してみて～",
            "じゃーん～無料ガチャ{n}回をプレゼント🎁 新しい衣装が必ず1つもらえるよ！コレクションで回してね～",
        ],
        (GiftSpins, En) => &[
            "🎁 A gift for you, {you}: {n} free capsule spins, with one new outfit guaranteed! Open the Collection 🍬 and give it a whirl~",
            "Ta-da~ you got {n} free spins 🎁 One of them is sure to be a brand-new model for me! Spin them in the Collection~",
        ],

        (AchKicker, Vi) => &["Thành tựu mới"],
        (AchKicker, Ja) => &["実績解除"],
        (AchKicker, En) => &["Achievement unlocked"],
        (AchAllDone, Vi) => &["Sạch bách việc hôm nay! 🎉"],
        (AchAllDone, Ja) => &["今日のタスク、全部完了！🎉"],
        (AchAllDone, En) => &["Every task done today! 🎉"],
        (AchMilestone, Vi) => &["{count} việc xong trong hôm nay ⭐"],
        (AchMilestone, Ja) => &["今日{count}件完了⭐"],
        (AchMilestone, En) => &["{count} tasks done today ⭐"],

        (MacAccessibility, Vi) => &[
            "{You} ơi, muốn {me} dịch chữ {you} bôi đen thì mở Cài đặt hệ thống > Quyền riêng tư & Bảo mật > Trợ năng rồi bật Desktop Companion nha~",
            "{Me} chưa được phép đọc chữ {you} bôi đen 🥺 Bật Desktop Companion trong Cài đặt hệ thống > Quyền riêng tư & Bảo mật > Trợ năng giúp {me} nhé!",
        ],
        (MacAccessibility, Ja) => &[
            "選択した文字を翻訳するには、システム設定 > プライバシーとセキュリティ > アクセシビリティ で Desktop Companion をオンにしてね～",
            "まだ選択した文字を読めないの🥺 システム設定 > プライバシーとセキュリティ > アクセシビリティ で Desktop Companion を許可してね！",
        ],
        (MacAccessibility, En) => &[
            "To translate text you select, turn on Desktop Companion in System Settings > Privacy & Security > Accessibility~",
            "I can't read the text you select yet 🥺 Please allow Desktop Companion in System Settings > Privacy & Security > Accessibility!",
        ],

        // ── Mở theo cấp thân thiết: Thân thiết (Close), Tri kỷ (Soul).
        (TaskDoneClose, Vi) => &[
            "\"{task}\" xong rồi nè! {Me} biết ngay {you} làm được mà~ 💕",
            "Lại xong \"{task}\"! Ở cạnh {you} lâu rồi, {me} vẫn thấy {you} giỏi ghê á~",
        ],
        (TaskDoneClose, Ja) => &[
            "「{task}」できたね！{you}ならできるって、わかってたよ～💕",
            "「{task}」おわり！ずっとそばで見てるけど、やっぱり{you}はすごいなあ～",
        ],
        (TaskDoneClose, En) => &[
            "\"{task}\" done! I knew you could do it, {you}~ 💕",
            "Another one: \"{task}\"! I've watched you for a while now, and you still impress me~",
        ],
        (TaskDoneSoul, Vi) => &[
            "\"{task}\" ✔️ Không cần nói nhiều đâu, {me} hiểu {you} đã cố thế nào mà~ 🫶",
            "Xong \"{task}\" rồi. Có {you} ở đây, ngày nào của {me} cũng vui hết á 💖",
        ],
        (TaskDoneSoul, Ja) => &[
            "「{task}」✔️ 言わなくても、{you}ががんばったのはわかってるよ～🫶",
            "「{task}」完了。{you}がいてくれるから、わたしの毎日も楽しいんだ💖",
        ],
        (TaskDoneSoul, En) => &[
            "\"{task}\" ✔️ You don't have to say it, I know how hard you tried~ 🫶",
            "\"{task}\" is done. Having you around makes every one of my days happy 💖",
        ],

        (FocusDoneClose, Vi) => &[
            "🍅 Xong phiên rồi! {Me} ngồi đợi {you} nãy giờ đó~ Nghỉ {brk} phút với {me} nha ☕",
            "🍅 {You} tập trung giỏi ghê! {brk} phút nghỉ này là của {you}, đừng làm việc lén đó~",
        ],
        (FocusDoneClose, Ja) => &[
            "🍅 1セット終わり！ずっと待ってたよ～{brk}分、一緒に休もうね☕",
            "🍅 集中、上手だね！この{brk}分は{you}の時間、こっそり作業しちゃだめだよ～",
        ],
        (FocusDoneClose, En) => &[
            "🍅 Session done! I've been waiting for you~ Take {brk} minutes with me ☕",
            "🍅 You focus so well! These {brk} minutes are yours, no sneaky work~",
        ],
        (FocusDoneSoul, Vi) => &[
            "🍅 Phiên nữa xong rồi. {Me} tự hào về {you} lắm đó~ Nghỉ {brk} phút, uống nước đi nha 💖",
            "🍅 Nhìn {you} chăm chỉ vậy {me} thương ghê. {brk} phút nghỉ, cho {me} ngắm {you} thư giãn chút~",
        ],
        (FocusDoneSoul, Ja) => &[
            "🍅 またひとつ終わったね。{you}のこと、本当に誇らしいよ～{brk}分休んで、お水飲んでね💖",
            "🍅 がんばる{you}を見てると、胸があったかくなるの。{brk}分、ゆっくりしてね～",
        ],
        (FocusDoneSoul, En) => &[
            "🍅 Another session done. I'm really proud of you~ Rest {brk} minutes and drink some water 💖",
            "🍅 Watching you work this hard warms my heart. {brk} minutes off, just relax for me~",
        ],

        (GreetingFreeClose, Vi) => &[
            "Chào buổi sáng {you}~ Hôm nay không có hạn nào, {me} muốn ở cạnh {you} cả ngày luôn! ☀️",
            "{You} tới rồi! {Me} chờ mãi á~ Hôm nay nhẹ nhàng, mình thong thả cùng nhau nha 💕",
        ],
        (GreetingFreeClose, Ja) => &[
            "おはよう～今日は締め切りなし！一日中そばにいたいな☀️",
            "来てくれた！待ってたんだよ～今日はゆるい日、一緒にのんびりしよ💕",
        ],
        (GreetingFreeClose, En) => &[
            "Morning, {you}~ No deadlines today, so I get to keep you company all day! ☀️",
            "You're here! I was waiting~ It's a light day, let's take it easy together 💕",
        ],
        (GreetingFreeSoul, Vi) => &[
            "Lại thêm một ngày được ở cạnh {you} rồi~ Không có việc gấp, mình cứ từ từ thôi nha 🫶",
            "Chào {you}, người quan trọng nhất của {me}~ Hôm nay chỉ cần {you} vui là được 💖",
        ],
        (GreetingFreeSoul, Ja) => &[
            "今日も{you}と一緒にいられるね～急ぎはないから、ゆっくりいこ🫶",
            "おはよう、わたしの大切な{you}～今日は{you}が笑っていてくれたらそれでいいの💖",
        ],
        (GreetingFreeSoul, En) => &[
            "Another day by your side~ Nothing urgent, so let's go slow 🫶",
            "Good morning, my favorite person~ Today, all I want is for you to smile 💖",
        ],

        // ── Gói 📜 Lời khen ngọt ngào (lines.praise).
        (PraiseTaskDone, Vi) => &[
            "\"{task}\" xong! Trao cho {you} huy chương vàng hạng nhất của {me} 🥇",
            "Wow, \"{task}\" gọn gàng ghê! {You} làm việc mà như đang biểu diễn ấy~ ✨",
            "\"{task}\" ✔️ Nếu có giải \"người chăm chỉ nhất\" thì {me} bầu cho {you} liền!",
        ],
        (PraiseTaskDone, Ja) => &[
            "「{task}」完了！{you}にわたしの金メダルをあげる🥇",
            "わあ、「{task}」きれいに片づいたね！まるでショーみたい～✨",
            "「{task}」✔️「いちばんがんばった人」賞があったら、{you}に一票だよ！",
        ],
        (PraiseTaskDone, En) => &[
            "\"{task}\" done! You win my very own gold medal 🥇",
            "Wow, \"{task}\" wrapped up so neatly! You make work look like a show~ ✨",
            "\"{task}\" ✔️ If there were a hardest-worker award, I'd vote for you instantly!",
        ],
        (PraiseFocusDone, Vi) => &[
            "🍅 Phiên này {you} tập trung như siêu anh hùng luôn! Nghỉ {brk} phút nạp năng lượng nha 🦸",
            "🍅 {Me} chấm phiên này 10 điểm, không có nhưng~ Nghỉ {brk} phút đi {you} ☕",
            "🍅 Ai mà kiên nhẫn được như {you} chứ! {brk} phút nghỉ, xứng đáng lắm~ 🌟",
        ],
        (PraiseFocusDone, Ja) => &[
            "🍅 今回の集中、まるでスーパーヒーロー！{brk}分休んで充電しよう🦸",
            "🍅 今のセットは文句なしの10点満点～{brk}分休もうね☕",
            "🍅 {you}みたいに根気強い人、なかなかいないよ！{brk}分の休憩、ばっちり値するね🌟",
        ],
        (PraiseFocusDone, En) => &[
            "🍅 You focused like a superhero! Take {brk} minutes to recharge 🦸",
            "🍅 I'm scoring that session a 10, no buts~ Break for {brk} minutes ☕",
            "🍅 Who else has patience like yours? {brk} minutes off, well deserved~ 🌟",
        ],
        (PraiseGreeting, Vi) => &[
            "Chào ngày mới, nhà vô địch của {me}! Hôm nay có {due} việc tới hạn, {you} xử đẹp hết cho xem~ 🏆",
            "{You} ơi, {due} việc hôm nay chỉ là khởi động thôi đúng không? {Me} tin {you} nhất! ☀️",
            "Ngày mới, {you} vẫn tuyệt vời như hôm qua~ {due} việc tới hạn, mình làm từng cái nha 💪",
        ],
        (PraiseGreeting, Ja) => &[
            "おはよう、わたしのチャンピオン！今日は締め切りが{due}件、{you}なら全部やっつけられるよ～🏆",
            "今日の{due}件なんて、{you}にはウォーミングアップだよね？いちばん信じてるよ！☀️",
            "新しい一日、{you}は昨日と同じくらい素敵～締め切り{due}件、ひとつずついこ💪",
        ],
        (PraiseGreeting, En) => &[
            "Good morning, my champion! {due} thing(s) due today, and you'll ace every one~ 🏆",
            "{due} task(s) today? That's just a warm-up for you, right? I believe in you! ☀️",
            "New day, and you're as wonderful as yesterday~ {due} deadline(s), one at a time 💪",
        ],
        (PraiseGreetingFree, Vi) => &[
            "Chào buổi sáng người tuyệt vời nhất~ Hôm nay không có hạn nào, {you} xứng đáng được thảnh thơi! 🌈",
            "Ngày mới đẹp như {you} vậy đó~ Không có hạn chót, cứ tận hưởng nha ☀️",
            "{Me} chúc {you} hôm nay rạng rỡ như mọi ngày! Không có việc gấp đâu~ ✨",
        ],
        (PraiseGreetingFree, Ja) => &[
            "おはよう、最高の{you}～今日は締め切りなし、のんびりしていいんだよ！🌈",
            "今日は{you}みたいに素敵な一日～締め切りもないし、楽しんでね☀️",
            "今日もいつも通りキラキラな{you}でいてね！急ぎはないよ～✨",
        ],
        (PraiseGreetingFree, En) => &[
            "Good morning, most wonderful person~ No deadlines today, you deserve the rest! 🌈",
            "A day as lovely as you~ No deadlines, so enjoy it ☀️",
            "Wishing you a day as bright as always! Nothing urgent~ ✨",
        ],
    }
}

/// Chọn biến thể thứ mấy: ngẫu nhiên theo `seed`, tránh lặp đúng câu vừa nói.
pub fn pick_index(n: usize, seed: u64, last: Option<usize>) -> usize {
    if n <= 1 {
        return 0;
    }
    let i = (seed % n as u64) as usize;
    if Some(i) == last { (i + 1) % n } else { i }
}

static LAST: Mutex<Option<HashMap<(Key, Lang), usize>>> = Mutex::new(None);

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64 ^ (d.as_secs().rotate_left(17)))
        .unwrap_or(0)
}

/// Một câu loại `key` theo ngôn ngữ + xưng hô của `a`, không lặp câu vừa nói.
pub fn line(key: Key, a: &Address, vars: &[(&str, &str)]) -> String {
    line_unlocked(key, Unlocks::default(), a, vars)
}

/// Câu mẫu của `key` cộng mọi bộ câu thêm đã mở (`bonus_keys`).
pub fn pool(key: Key, u: Unlocks, lang: Lang) -> Vec<&'static str> {
    let mut list = templates(key, lang).to_vec();
    for k in bonus_keys(key, u) {
        list.extend_from_slice(templates(k, lang));
    }
    list
}

/// Như `line`, nhưng chọn trong cả các bộ câu đã mở theo cấp / gói câu.
pub fn line_unlocked(key: Key, u: Unlocks, a: &Address, vars: &[(&str, &str)]) -> String {
    let list = pool(key, u, a.lang);
    let mut guard = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let last = guard.get_or_insert_with(HashMap::new);
    let i = pick_index(list.len(), seed(), last.get(&(key, a.lang)).copied());
    last.insert((key, a.lang), i);
    persona::render(list[i], a, vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(lang: Lang) -> Address {
        Address { lang, me: "em".into(), you: "anh".into(), pet: "Mây".into() }
    }

    #[test]
    fn every_key_has_all_languages() {
        for &key in Key::ALL {
            for lang in Lang::ALL {
                let n = templates(key, lang).len();
                assert!(n >= key.min_variants(), "{key:?}/{lang:?}: {n} câu, cần ≥ {}", key.min_variants());
            }
        }
    }

    #[test]
    fn templates_use_only_known_placeholders() {
        let known = ["me", "you", "Me", "You", "name"];
        for &key in Key::ALL {
            for lang in Lang::ALL {
                for t in templates(key, lang) {
                    let mut rest = *t;
                    while let Some(open) = rest.find('{') {
                        let close = rest[open..].find('}').map(|c| open + c).unwrap_or_else(|| {
                            panic!("{key:?}/{lang:?}: ngoặc không đóng trong {t}")
                        });
                        let var = &rest[open + 1..close];
                        assert!(
                            known.contains(&var) || key.vars().contains(&var),
                            "{key:?}/{lang:?}: biến lạ {{{var}}} trong {t}"
                        );
                        rest = &rest[close + 1..];
                    }
                }
            }
        }
    }

    #[test]
    fn rendered_lines_have_no_leftover_braces() {
        for &key in Key::ALL {
            let vars: Vec<(&str, &str)> = key.vars().iter().map(|v| (*v, "x")).collect();
            for lang in Lang::ALL {
                for t in templates(key, lang) {
                    let s = persona::render(t, &addr(lang), &vars);
                    assert!(!s.contains('{') && !s.contains('}'), "{key:?}/{lang:?}: {s}");
                }
            }
        }
    }

    #[test]
    fn name_lines_mention_the_name() {
        for lang in Lang::ALL {
            for t in templates(Key::ThanksName, lang).iter().chain(templates(Key::Renamed, lang)) {
                assert!(t.contains("{name}"), "{lang:?}: {t}");
            }
        }
    }

    #[test]
    fn picking_avoids_repeats() {
        assert_eq!(pick_index(1, 7, Some(0)), 0);
        assert_eq!(pick_index(0, 7, None), 0);
        assert_eq!(pick_index(4, 6, None), 2);
        assert_eq!(pick_index(4, 6, Some(2)), 3);
        assert_eq!(pick_index(4, 7, Some(3)), 0);
        for seed in 0..50 {
            let a = pick_index(3, seed, None);
            assert_ne!(pick_index(3, seed, Some(a)), a);
        }
    }

    #[test]
    fn bonus_lines_unlock_by_level_and_pack() {
        let none = Unlocks::default();
        assert!(bonus_keys(Key::TaskDone, none).is_empty());
        assert!(bonus_keys(Key::TaskDone, Unlocks { level: 1, praise: false }).is_empty());
        assert_eq!(bonus_keys(Key::TaskDone, Unlocks { level: 2, praise: false }), vec![Key::TaskDoneClose]);
        assert_eq!(
            bonus_keys(Key::FocusDone, Unlocks { level: 4, praise: true }),
            vec![Key::FocusDoneClose, Key::FocusDoneSoul, Key::PraiseFocusDone]
        );
        assert_eq!(bonus_keys(Key::DailyGreeting, Unlocks { level: 4, praise: false }), vec![]);
        assert_eq!(bonus_keys(Key::DailyGreeting, Unlocks { level: 0, praise: true }), vec![Key::PraiseGreeting]);
        assert!(bonus_keys(Key::AllDone, Unlocks { level: 4, praise: true }).is_empty());
        for lang in Lang::ALL {
            let base = templates(Key::TaskDone, lang).len();
            assert_eq!(pool(Key::TaskDone, none, lang).len(), base);
            let all = Unlocks { level: 4, praise: true };
            assert_eq!(pool(Key::TaskDone, all, lang).len(), base + 2 + 2 + 3);
        }
    }

    #[test]
    fn bonus_lines_use_the_base_key_vars() {
        // Câu thêm được dựng bằng biến của câu gốc: không được đòi biến khác.
        let all = Unlocks { level: 4, praise: true };
        for &key in Key::ALL {
            for extra in bonus_keys(key, all) {
                assert_eq!(extra.vars(), key.vars(), "{extra:?} phải cùng biến với {key:?}");
            }
        }
    }

    #[test]
    fn line_uses_address() {
        let s = line(Key::ThanksName, &addr(Lang::Vi), &[]);
        assert!(s.contains("Mây") && s.contains("anh"), "{s}");
        let s = line(Key::TaskSaved, &addr(Lang::En), &[("task", "report")]);
        assert_eq!(s, "📝 Task saved: report");
    }
}
