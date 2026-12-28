// 📋 Lịch sử clipboard: phần thuần (PLAN.md mục 21). Không đụng Windows, đĩa hay cửa sổ:
// thêm / gộp trùng / dọn bớt / tìm, tất cả trên một danh sách mới nhất đứng đầu.
// Đọc clipboard: clip_os.rs. Lưu, nghe, cửa sổ: clips.rs.

use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+H";
/// Một đoạn chữ dài hơn mức này thì không lưu (cắt bớt thì dán ra thiếu mà không ai biết).
pub const TEXT_MAX: usize = 200 * 1024;
/// Tổng chữ của mọi mục.
pub const TEXT_TOTAL: u64 = 10 * 1024 * 1024;
/// Tổng dung lượng ảnh; vượt thì ảnh cũ nhất tự xoá.
pub const IMAGE_TOTAL: u64 = 50 * 1024 * 1024;
/// Một ảnh nặng hơn mức này thì không lưu, kẻo một ảnh đẩy hết các ảnh khác ra.
pub const IMAGE_MAX: u64 = 20 * 1024 * 1024;
/// Số mục 📍 tối đa (mục 📍 không bao giờ tự xoá).
pub const PIN_MAX: usize = 50;
const PREVIEW_CHARS: usize = 220;
const DAY_MS: i64 = 86_400_000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: u64,
    pub kind: Kind,
    /// Toàn bộ chữ (mục ảnh: rỗng).
    #[serde(default)]
    pub text: String,
    /// Tên exe của app nguồn, rỗng = không biết.
    #[serde(default)]
    pub app: String,
    /// Lần chép gần nhất (mili-giây).
    pub at: i64,
    #[serde(default)]
    pub pinned: bool,
    /// Ảnh: dung lượng trên đĩa, cỡ và mã băm để nhận ra ảnh trùng.
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub w: u32,
    #[serde(default)]
    pub h: u32,
    #[serde(default)]
    pub hash: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub items: usize,
    /// 0 = không xoá theo tuổi.
    pub days: u32,
}

pub fn clean_items(n: u32) -> u32 {
    if [50, 200, 500].contains(&n) { n } else { 200 }
}

pub fn clean_days(n: u32) -> u32 {
    if [0, 1, 7, 30].contains(&n) { n } else { 7 }
}

/// Danh sách app không ghi, mỗi dòng một tên: bỏ khoảng trắng, ".exe", dòng trống và trùng.
pub fn clean_block(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = stem(line);
        if !name.is_empty() && !out.contains(&name) && out.len() < 50 {
            out.push(name.chars().take(64).collect());
        }
    }
    out.join("\n")
}

fn stem(exe: &str) -> String {
    let s = exe.trim().to_lowercase();
    s.strip_suffix(".exe").unwrap_or(&s).trim().to_string()
}

pub fn is_blocked(block: &str, exe: &str) -> bool {
    let exe = stem(exe);
    !exe.is_empty() && block.lines().map(stem).any(|b| !b.is_empty() && b == exe)
}

/// Mục cũ có cùng nội dung với `new`.
fn same(a: &Clip, b: &Clip) -> bool {
    a.kind == b.kind
        && match a.kind {
            Kind::Text => a.text == b.text,
            Kind::Image => a.hash == b.hash,
        }
}

/// Mục đã có cùng nội dung thì đưa lên đầu, giữ id và 📍; trả false nếu là nội dung mới.
pub fn touch_same(list: &mut Vec<Clip>, new: &Clip) -> bool {
    let Some(i) = list.iter().position(|c| same(c, new)) else { return false };
    let mut c = list.remove(i);
    c.at = new.at;
    if !new.app.is_empty() {
        c.app = new.app.clone();
    }
    list.insert(0, c);
    true
}

/// Đưa mục `id` lên đầu (vừa được dán lại).
pub fn touch(list: &mut Vec<Clip>, id: u64, now: i64) {
    if let Some(i) = list.iter().position(|c| c.id == id) {
        let mut c = list.remove(i);
        c.at = now;
        list.insert(0, c);
    }
}

/// Bỏ các mục quá số lượng, quá tuổi, quá dung lượng, cũ nhất bỏ trước. Mục 📍 luôn ở lại
/// nhưng vẫn tính vào dung lượng. Trả id các mục đã bỏ (để xoá file ảnh).
pub fn prune(list: &mut Vec<Clip>, lim: Limits, now: i64) -> Vec<u64> {
    let size = |k: Kind, only_pinned: bool, l: &[Clip]| -> u64 {
        l.iter().filter(|c| c.kind == k && (!only_pinned || c.pinned)).map(cost).sum()
    };
    let mut text = size(Kind::Text, true, list);
    let mut image = size(Kind::Image, true, list);
    let mut count = 0;
    let mut gone = Vec::new();
    // Từ mới tới cũ: hết chỗ của một loại thì mọi mục cũ hơn cùng loại đều bỏ.
    let (mut text_full, mut image_full) = (false, false);
    list.retain(|c| {
        if c.pinned {
            return true;
        }
        let (total, cap, full) = match c.kind {
            Kind::Text => (&mut text, TEXT_TOTAL, &mut text_full),
            Kind::Image => (&mut image, IMAGE_TOTAL, &mut image_full),
        };
        let old = lim.days > 0 && now - c.at > i64::from(lim.days) * DAY_MS;
        if *total + cost(c) > cap {
            *full = true;
        }
        if old || *full || count >= lim.items {
            gone.push(c.id);
            return false;
        }
        *total += cost(c);
        count += 1;
        true
    });
    gone
}

fn cost(c: &Clip) -> u64 {
    match c.kind {
        Kind::Text => c.text.len() as u64,
        Kind::Image => c.bytes,
    }
}

/// Bỏ dấu tiếng Việt + chữ thường, cùng luật với NotesCore.fold ở phía trang.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            c => c,
        })
        .collect()
}

/// Mọi từ gõ vào đều phải có trong chữ hoặc tên app. `filter`: "pinned" | "image" | khác = tất cả.
pub fn search<'a>(list: &'a [Clip], query: &str, filter: &str) -> Vec<&'a Clip> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    list.iter()
        .filter(|c| match filter {
            "pinned" => c.pinned,
            "image" => c.kind == Kind::Image,
            _ => true,
        })
        .filter(|c| {
            if words.is_empty() {
                return true;
            }
            let hay = format!("{}\n{}", fold(&c.text), fold(&c.app));
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// Bản rút gọn gửi cho trang: không gửi cả đoạn chữ.
#[derive(Serialize, Clone, Debug)]
pub struct Row {
    pub id: u64,
    pub kind: Kind,
    pub preview: String,
    pub chars: usize,
    pub app: String,
    pub at: i64,
    pub pinned: bool,
    pub link: bool,
    pub w: u32,
    pub h: u32,
}

pub fn row(c: &Clip) -> Row {
    let t = c.text.trim();
    let mut preview: String = t.chars().take(PREVIEW_CHARS).collect();
    if preview.len() < t.len() {
        preview.push('…');
    }
    Row {
        id: c.id,
        kind: c.kind,
        preview,
        chars: c.text.chars().count(),
        app: c.app.strip_suffix(".exe").unwrap_or(&c.app).to_string(),
        at: c.at,
        pinned: c.pinned,
        link: c.kind == Kind::Text && !t.contains(char::is_whitespace) && crate::links::safe_web_url(t).is_ok(),
        w: c.w,
        h: c.h,
    }
}

/// Chia một đoạn chữ thành (tiêu đề task, ghi chú): dòng đầu có chữ làm tiêu đề, dài hoặc
/// nhiều dòng thì cả đoạn vào ghi chú.
pub fn as_task(text: &str) -> (String, String) {
    let t = text.trim();
    let first = t.lines().next().unwrap_or("").trim();
    let mut title: String = first.chars().take(120).collect();
    if title.len() < first.len() {
        title.push('…');
    }
    let note = if title == t { String::new() } else { t.to_string() };
    (title, note)
}

/// Cỡ ảnh thu nhỏ vừa trong max_w × max_h, không phóng to, mỗi chiều ít nhất 1.
pub fn thumb_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let k = (f64::from(max_w) / f64::from(w.max(1))).min(f64::from(max_h) / f64::from(h.max(1))).min(1.0);
    (((f64::from(w) * k).round() as u32).max(1), ((f64::from(h) * k).round() as u32).max(1))
}

/// Thu nhỏ ảnh RGBA bằng trung bình ô.
pub fn shrink(rgba: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let (w, h, tw, th) = (w as usize, h as usize, tw as usize, th as usize);
    let mut out = Vec::with_capacity(tw * th * 4);
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1));
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for p in rgba[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += u64::from(*v);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.extend(sum.iter().map(|s| (s / n) as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIM: Limits = Limits { items: 200, days: 7 };

    fn text(id: u64, t: &str, at: i64) -> Clip {
        Clip { id, kind: Kind::Text, text: t.into(), app: "code.exe".into(), at, pinned: false, bytes: 0, w: 0, h: 0, hash: String::new() }
    }

    fn image(id: u64, mb: u64) -> Clip {
        Clip { kind: Kind::Image, text: String::new(), bytes: mb * 1024 * 1024, hash: id.to_string(), ..text(id, "", 0) }
    }

    fn ids(l: &[Clip]) -> Vec<u64> {
        l.iter().map(|c| c.id).collect()
    }

    #[test]
    fn copying_the_same_thing_again_moves_it_to_the_top() {
        let mut l = vec![text(3, "c", 3), text(2, "b", 2), text(1, "a", 1)];
        l[2].pinned = true;
        assert!(touch_same(&mut l, &text(9, "a", 10)));
        assert_eq!(ids(&l), [1, 3, 2]);
        assert!(l[0].pinned && l[0].at == 10);
        assert!(!touch_same(&mut l, &text(9, "A", 11)));
        // Ảnh không bao giờ trùng với chữ rỗng.
        assert!(!touch_same(&mut vec![text(1, "", 0)], &image(2, 1)));
    }

    #[test]
    fn prune_by_count_and_age_keeps_pinned() {
        let now = 100 * DAY_MS;
        let mut l: Vec<Clip> = (0..5).map(|i| text(i, &i.to_string(), now)).collect();
        l[4].pinned = true;
        assert_eq!(prune(&mut l, Limits { items: 2, days: 7 }, now), [2, 3]);
        assert_eq!(ids(&l), [0, 1, 4]);

        let mut l = vec![text(3, "c", now), text(2, "b", now - 8 * DAY_MS), text(1, "a", now - 8 * DAY_MS)];
        l[2].pinned = true;
        assert_eq!(prune(&mut l.clone(), Limits { items: 9, days: 0 }, now), Vec::<u64>::new());
        assert_eq!(prune(&mut l, LIM, now), [2]);
    }

    #[test]
    fn images_never_exceed_50_mb_and_the_oldest_go_first() {
        let mut l = vec![image(4, 20), text(9, "chữ", 0), image(3, 20), image(2, 15), image(1, 1)];
        assert_eq!(prune(&mut l, LIM, 0), [2, 1]);
        assert_eq!(ids(&l), [4, 9, 3]);
        // Ảnh 📍 cũ vẫn chiếm chỗ: ảnh thường cũ hơn nhường.
        let mut l = vec![image(4, 20), image(3, 20), image(2, 20)];
        l[2].pinned = true;
        assert_eq!(prune(&mut l, LIM, 0), [3]);
        let total: u64 = l.iter().map(|c| c.bytes).sum();
        assert!(total <= IMAGE_TOTAL);
    }

    #[test]
    fn search_ignores_accents_and_needs_every_word() {
        let l = vec![text(1, "Họp dự án ở Đà Nẵng", 0), text(2, "du an khac", 0), Clip { pinned: true, ..image(3, 1) }];
        let found = |q: &str, f: &str| search(&l, q, f).iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(found("DU AN", ""), [1, 2]);
        assert_eq!(found("da nang hop", ""), [1]);
        assert_eq!(found("code du", ""), [1, 2]); // tìm được theo tên app
        assert_eq!(found("", "image"), [3]);
        assert_eq!(found("", "pinned"), [3]);
        assert_eq!(found("", ""), [1, 2, 3]);
        // Chữ dựng sẵn và chữ tổ hợp ra cùng kết quả.
        assert_eq!(fold("ế"), fold("e\u{302}\u{301}"));
    }

    #[test]
    fn row_is_short_and_spots_links() {
        let r = row(&text(1, &"đ".repeat(1000), 0));
        assert_eq!((r.preview.chars().count(), r.chars, r.app.as_str(), r.link), (PREVIEW_CHARS + 1, 1000, "code", false));
        assert!(row(&text(1, " https://example.com/a?b=1\n", 0)).link);
        assert!(!row(&text(1, "xem https://example.com", 0)).link);
        assert!(!row(&text(1, "javascript:alert(1)", 0)).link);
    }

    #[test]
    fn block_list_matches_whole_names() {
        let b = clean_block(" KeePassXC.exe \n\nkeepassxc\nbitwarden");
        assert_eq!(b, "keepassxc\nbitwarden");
        assert!(is_blocked(&b, "KeePassXC.exe"));
        assert!(!is_blocked(&b, "keepassxc-proxy.exe"));
        assert!(!is_blocked("", "a.exe") && !is_blocked(&b, ""));
    }

    #[test]
    fn task_title_is_the_first_line() {
        assert_eq!(as_task("  Gọi khách \n"), ("Gọi khách".into(), String::new()));
        assert_eq!(as_task("Dòng 1\nDòng 2"), ("Dòng 1".into(), "Dòng 1\nDòng 2".into()));
        let (t, n) = as_task(&"x".repeat(300));
        assert_eq!((t.chars().count(), n.len()), (121, 300));
    }

    #[test]
    fn shrinks_images() {
        assert_eq!(thumb_size(1920, 1080, 240, 120), (213, 120));
        assert_eq!(thumb_size(10, 10, 240, 120), (10, 10));
        assert_eq!(thumb_size(10_000, 2, 240, 120), (240, 1));
        // 2×2 đen trắng → 1×1 xám.
        let px = [0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        assert_eq!(shrink(&px, 2, 2, 1, 1), [127, 127, 127, 255]);
        assert_eq!(shrink(&[7; 5 * 3 * 4], 5, 3, 3, 2).len(), 24);
    }

    #[test]
    fn settings_are_cleaned() {
        assert_eq!((clean_items(500), clean_items(3), clean_days(0), clean_days(99)), (500, 200, 0, 7));
    }
}
