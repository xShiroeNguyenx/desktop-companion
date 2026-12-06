// 🔎 Đọc chữ trong ảnh (PLAN.md 20.5) bằng bộ OCR có sẵn của Windows (Windows.Media.Ocr):
// chạy ngay trên máy, không cần mạng, không gửi ảnh đi đâu. Chỉ đọc được những ngôn ngữ
// mà Windows đã cài gói OCR (`languages()`); thiếu thì báo rõ thay vì trả chữ rác.
//
// Dùng cho nút 🌐 / 📄 của lớp phủ chụp màn hình (shot.rs). Chỉ Windows.
//
// 🤖 Đọc bằng AI (PLAN.md 20.7): mô hình đang dùng để dịch đọc được mọi ngôn ngữ mà không
// cần gói OCR, nhưng vùng ảnh phải rời máy tới nhà cung cấp AI. Vì vậy chỉ chạy khi người
// dùng bấm nút "Đọc bằng AI" sau khi Windows không đọc được, hoặc đã chọn "luôn dùng AI"
// trong Cài đặt (`shot_ocr_ai`). Phần gọi mạng nằm ở llm.rs; ở đây chỉ có lời nhắc, trần
// cỡ ảnh và hàm thuần.

// ─── Hàm thuần ───────────────────────────────────────────────────────────────

/// Lời nhắc cho mô hình khi đọc chữ trong ảnh: chép nguyên văn, không dịch, không bình luận.
pub const AI_SYSTEM: &str = "You are an OCR engine. Transcribe every piece of text visible in the image exactly as written: keep the original language, spelling, punctuation and line breaks. Do not translate, correct, summarize, describe the image or add any comment. Output only the transcribed text, with no code fences. If the image contains no readable text, output exactly: [NO_TEXT]";
pub const AI_USER: &str = "Transcribe the text in this image.";
/// Mô hình trả đúng chuỗi này khi ảnh không có chữ.
const AI_NO_TEXT: &str = "[NO_TEXT]";
/// Trần PNG gửi cho AI: base64 phình thêm 1/3 và Anthropic nhận tối đa 5 MB mỗi ảnh. Trang
/// (shot-core.js `aiScale` / `AI_MAX_CHARS`) thu nhỏ ảnh cho vừa trước khi gửi.
pub const AI_IMAGE_MAX: usize = 3_600_000;
pub const AI_MAX_TOKENS: u32 = 4096;

/// Giá trị hợp lệ của Cài đặt `shot_ocr_ai`; lạ thì về "ask".
pub fn clean_ai_setting(v: &str) -> &'static str {
    match v.trim() {
        "always" => "always",
        "never" => "never",
        _ => "ask",
    }
}

/// Lớp phủ dùng AI thế nào: "always" (đọc thẳng bằng AI), "ask" (Windows đọc trước, không
/// được thì hiện nút "Đọc bằng AI"), "never". Chưa có key / chưa đăng nhập thì luôn là
/// "never": không mời một việc chắc chắn sẽ lỗi.
pub fn ai_mode(setting: &str, has_key: bool) -> &'static str {
    if has_key { clean_ai_setting(setting) } else { "never" }
}

/// Dọn câu trả lời của mô hình: bỏ hàng rào ``` nếu nó vẫn thêm vào, cắt khoảng trắng thừa.
/// Trả None khi mô hình báo không có chữ (hoặc trả rỗng).
pub fn clean_ai_text(raw: &str) -> Option<String> {
    let mut t = raw.replace("\r\n", "\n");
    let trimmed = t.trim();
    if let Some(inner) = trimmed.strip_prefix("```").and_then(|x| x.strip_suffix("```")) {
        // Dòng đầu sau ``` là tên ngôn ngữ (thường rỗng hoặc "text"): bỏ.
        t = inner.split_once('\n').map(|(_, body)| body).unwrap_or("").to_string();
    }
    let t = t.trim();
    // Chỉ coi là "không có chữ" khi câu trả lời gần như chỉ có dấu hiệu đó (ảnh chụp một
    // đoạn văn dài có nhắc tới chuỗi này vẫn là chữ thật).
    if t.is_empty() || (t.contains(AI_NO_TEXT) && t.len() <= AI_NO_TEXT.len() + 8) {
        return None;
    }
    Some(t.to_string())
}

/// Tiếng Nhật / Trung viết liền: Windows tách mỗi chữ thành một "từ", ghép lại không chèn
/// dấu cách.
pub fn is_cjk(tag: &str) -> bool {
    let t = tag.to_ascii_lowercase();
    t.starts_with("ja") || t.starts_with("zh")
}

/// Ghép các từ của một dòng theo ngôn ngữ của bộ đọc.
pub fn join_line(words: &[String], tag: &str) -> String {
    words.join(if is_cjk(tag) { "" } else { " " })
}

/// Điểm "đọc ra chữ thật" của một kết quả: mỗi chữ / số được 1 điểm, chữ ngoài ASCII (có
/// dấu, kana, kanji) được 2 vì bộ đọc sai ngôn ngữ hiếm khi ra được những chữ đó.
pub fn score(text: &str) -> usize {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| if c.is_ascii() { 1 } else { 2 })
        .sum()
}

/// Chế độ tự động: trong các kết quả `(ngôn ngữ, chữ)` chọn cái điểm cao nhất; bằng điểm
/// thì lấy cái đứng trước. Toàn rỗng thì None.
pub fn pick_best(results: Vec<(String, String)>) -> Option<(String, String)> {
    let mut best: Option<(usize, (String, String))> = None;
    for r in results {
        let s = score(&r.1);
        if s > 0 && best.as_ref().is_none_or(|(b, _)| s > *b) {
            best = Some((s, r));
        }
    }
    best.map(|(_, r)| r)
}

/// Ngôn ngữ người dùng chọn trong Cài đặt, nếu máy còn cài nó; rỗng / đã gỡ = tự động.
pub fn clean_lang(want: &str, available: &[String]) -> Option<String> {
    let want = want.trim();
    available.iter().find(|a| a.eq_ignore_ascii_case(want)).cloned()
}

// ─── Phát hiện "ảnh có chữ mà bộ đọc không đọc được" ─────────────────────────
// Bộ đọc sai ngôn ngữ (máy chỉ có gói tiếng Anh, ảnh là chữ Nhật lẫn vài từ Latin) không
// báo lỗi: nó nhận ra mấy từ Latin, bỏ qua phần còn lại, và trả một mớ chữ rác. Dấu hiệu đo
// được: phần lớn "mực" (pixel khác nền) nằm NGOÀI các ô chữ nó trả về. Đo thật 2026-12-05
// (gói en-US, chữ 10,5pt phóng đôi): chữ Anh 0,999; chữ Việt 0,983; chữ Nhật lẫn Latin
// 0,46–0,48. Chữ Nhật / Hàn thuần thì không ra ô nào (đã là lỗi "notext").

/// Pixel lệch khỏi mức sáng của nền nhiều hơn ngần này thì tính là mực.
const INK_DELTA: i32 = 60;
/// Ít mực hơn thế này thì không đủ để kết luận gì.
const INK_MIN: usize = 200;
/// Tỉ lệ mực nằm trong ô chữ thấp hơn mức này = bộ đọc đã bỏ sót phần lớn chữ.
pub const COVERAGE_MIN: f32 = 0.75;

/// Mức sáng (0–255) của từng pixel BGRA.
pub fn luma_of_bgra(bgra: &[u8]) -> Vec<u8> {
    bgra.chunks_exact(4)
        .map(|p| ((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8)
        .collect()
}

/// Tỉ lệ mực nằm trong các ô chữ `rects` (x, y, rộng, cao; mỗi ô nới 2 px). Nền = mức sáng
/// hay gặp nhất. None khi ảnh gần như không có mực (hoặc sai cỡ).
pub fn ink_coverage(luma: &[u8], w: usize, h: usize, rects: &[(f32, f32, f32, f32)]) -> Option<f32> {
    if w == 0 || h == 0 || luma.len() != w * h {
        return None;
    }
    let mut hist = [0usize; 256];
    for &l in luma {
        hist[l as usize] += 1;
    }
    let bg = (0..256).max_by_key(|&i| hist[i]).unwrap_or(0) as i32;
    // Tô các ô chữ lên một mặt nạ rồi đếm một lượt: không phụ thuộc số ô.
    let mut inside = vec![false; w * h];
    for &(rx, ry, rw, rh) in rects {
        // Ô nằm hẳn ngoài ảnh thì bỏ.
        if rx + rw + 2.0 < 0.0 || ry + rh + 2.0 < 0.0 {
            continue;
        }
        let x0 = (rx - 2.0).max(0.0) as usize;
        let y0 = (ry - 2.0).max(0.0) as usize;
        if x0 >= w || y0 >= h {
            continue;
        }
        let x1 = ((rx + rw + 2.0) as usize).min(w - 1);
        let y1 = ((ry + rh + 2.0) as usize).min(h - 1);
        for y in y0..=y1 {
            inside[y * w + x0..=y * w + x1].fill(true);
        }
    }
    let (mut ink, mut covered) = (0usize, 0usize);
    for (i, &l) in luma.iter().enumerate() {
        if (l as i32 - bg).abs() > INK_DELTA {
            ink += 1;
            covered += usize::from(inside[i]);
        }
    }
    (ink >= INK_MIN).then(|| covered as f32 / ink as f32)
}

/// Bộ đọc có vẻ đã bỏ sót phần lớn chữ trong ảnh (ngôn ngữ chưa cài gói OCR).
pub fn looks_unreadable(coverage: Option<f32>) -> bool {
    coverage.is_some_and(|c| c < COVERAGE_MIN)
}

/// Kết quả đọc một ảnh.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub text: String,
    /// Tỉ lệ mực nằm trong ô chữ đã nhận ra (`ink_coverage`); None = không đo được.
    pub coverage: Option<f32>,
}

// ─── Windows.Media.Ocr ───────────────────────────────────────────────────────

/// Các ngôn ngữ OCR đã cài: `(mã, tên hiển thị)`, vd `("en-US", "English (United States)")`.
#[cfg(windows)]
pub fn languages() -> Vec<(String, String)> {
    use windows::Media::Ocr::OcrEngine;
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|l| Some((l.LanguageTag().ok()?.to_string(), l.DisplayName().ok()?.to_string())))
        .collect()
}

#[cfg(not(windows))]
pub fn languages() -> Vec<(String, String)> {
    Vec::new()
}

/// Đọc chữ trong ảnh BGRA `w × h`. `lang` = mã ngôn ngữ muốn dùng, rỗng = thử mọi bộ đọc
/// đã cài rồi chọn kết quả tốt nhất (`pick_best`). Lỗi là mã cho giao diện tự dịch
/// (`shot.err.<mã>`): "noocr" (máy chưa cài bộ đọc nào), "notext" (không thấy chữ),
/// "image" (ảnh quá lớn / sai cỡ), "ocr" (Windows báo lỗi). Có chữ nhưng `coverage` thấp là
/// việc của người gọi (`looks_unreadable`).
#[cfg(windows)]
pub fn recognize(bgra: &[u8], w: u32, h: u32, lang: &str) -> Result<Read, &'static str> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let max = OcrEngine::MaxImageDimension().unwrap_or(10_000);
    if w == 0 || h == 0 || w > max || h > max || bgra.len() != w as usize * h as usize * 4 {
        return Err("image");
    }
    let available: Vec<String> = languages().into_iter().map(|(tag, _)| tag).collect();
    if available.is_empty() {
        return Err("noocr");
    }
    let tags = match clean_lang(lang, &available) {
        Some(one) => vec![one],
        None => available,
    };

    type Boxes = Vec<(f32, f32, f32, f32)>;
    let run = || -> windows::core::Result<Vec<(String, String, Boxes)>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bgra)?;
        let buffer = writer.DetachBuffer()?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let mut out = Vec::new();
        for tag in tags {
            let engine = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(tag.as_str()))?)?;
            let result = engine.RecognizeAsync(&bitmap)?.get()?;
            let mut lines = Vec::new();
            let mut boxes = Boxes::new();
            for line in result.Lines()? {
                let mut words = Vec::new();
                for word in line.Words()? {
                    if let Ok(t) = word.Text() {
                        words.push(t.to_string());
                    }
                    if let Ok(r) = word.BoundingRect() {
                        boxes.push((r.X, r.Y, r.Width, r.Height));
                    }
                }
                lines.push(join_line(&words, &tag));
            }
            out.push((tag, lines.join("\n"), boxes));
        }
        Ok(out)
    };
    let mut results = run().map_err(|e| {
        eprintln!("[ocr] Windows.Media.Ocr lỗi: {e}");
        "ocr"
    })?;
    let (tag, text) = pick_best(results.iter().map(|(t, x, _)| (t.clone(), x.clone())).collect()).ok_or("notext")?;
    let boxes = results.iter_mut().find(|r| r.0 == tag).map(|r| std::mem::take(&mut r.2)).unwrap_or_default();
    let coverage = ink_coverage(&luma_of_bgra(bgra), w as usize, h as usize, &boxes);
    Ok(Read { text, coverage })
}

#[cfg(not(windows))]
pub fn recognize(_bgra: &[u8], _w: u32, _h: u32, _lang: &str) -> Result<Read, &'static str> {
    Err("noocr")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn cjk_lines_are_joined_without_spaces() {
        assert_eq!(join_line(&s(&["Hello", "world"]), "en-US"), "Hello world");
        assert_eq!(join_line(&s(&["こ", "ん", "に", "ち", "は"]), "ja"), "こんにちは");
        assert_eq!(join_line(&s(&["你", "好"]), "zh-Hans-CN"), "你好");
        // Tiếng Hàn có dấu cách giữa các từ.
        assert_eq!(join_line(&s(&["안녕", "하세요"]), "ko"), "안녕 하세요");
        assert_eq!(join_line(&[], "en-US"), "");
    }

    #[test]
    fn auto_mode_prefers_the_reader_that_found_real_text() {
        let r = |a: &str, b: &str| (a.to_string(), b.to_string());
        // Ảnh chữ Nhật: bộ đọc tiếng Anh ra vài ký tự rác, bộ tiếng Nhật ra chữ thật.
        let best = pick_best(vec![r("en-US", "L l ; -"), r("ja", "今日は良い天気です")]).unwrap();
        assert_eq!(best.0, "ja");
        // Ảnh chữ Anh: hai bộ đọc ra như nhau → giữ cái đứng trước.
        let best = pick_best(vec![r("en-US", "Hello world"), r("ja", "Hello world")]).unwrap();
        assert_eq!(best.0, "en-US");
        // Chỉ có dấu câu / khoảng trắng = không có chữ.
        assert_eq!(pick_best(vec![r("en-US", " .. - "), r("ja", "")]), None);
        assert_eq!(pick_best(Vec::new()), None);
    }

    #[test]
    fn score_counts_letters_and_digits_only() {
        assert_eq!(score("ab 12!"), 4);
        assert_eq!(score("việt"), 5); // "ệ" ngoài ASCII được 2
        assert_eq!(score("  ... "), 0);
    }

    #[test]
    fn chosen_language_must_still_be_installed() {
        let have = s(&["en-US", "ja"]);
        assert_eq!(clean_lang("ja", &have), Some("ja".to_string()));
        assert_eq!(clean_lang(" EN-us ", &have), Some("en-US".to_string()));
        assert_eq!(clean_lang("", &have), None);
        assert_eq!(clean_lang("fr-FR", &have), None);
    }

    /// Ảnh nền tối 200 × 40 với các vệt "chữ" sáng ở những khoảng cột cho trước (dòng 10–29).
    fn page(runs: &[(usize, usize)]) -> Vec<u8> {
        let (w, h) = (200usize, 40usize);
        let mut luma = vec![40u8; w * h];
        for &(x0, x1) in runs {
            for y in 10..30 {
                luma[y * w + x0..y * w + x1].fill(220);
            }
        }
        luma
    }

    #[test]
    fn text_the_reader_skipped_shows_up_as_ink_outside_its_boxes() {
        // Bộ đọc nhận ra cả hai "từ": mực nằm trọn trong ô.
        let luma = page(&[(10, 60), (80, 150)]);
        let all = [(10.0, 10.0, 50.0, 20.0), (80.0, 10.0, 70.0, 20.0)];
        let c = ink_coverage(&luma, 200, 40, &all).unwrap();
        assert!(c > 0.99, "{c}");
        assert!(!looks_unreadable(Some(c)));
        // Chỉ nhận ra từ đầu (50 / 120 cột mực, cộng 2 px nới): phần còn lại bị bỏ sót.
        let c = ink_coverage(&luma, 200, 40, &all[..1]).unwrap();
        assert!(c > 0.40 && c < 0.45, "{c}");
        assert!(looks_unreadable(Some(c)));
        // Không ô nào.
        assert_eq!(ink_coverage(&luma, 200, 40, &[]), Some(0.0));
        // Ô thò ra ngoài ảnh không làm hỏng gì.
        assert!(ink_coverage(&luma, 200, 40, &[(-50.0, -50.0, 500.0, 500.0)]).unwrap() > 0.99);
        assert!(ink_coverage(&luma, 200, 40, &[(900.0, 900.0, 5.0, 5.0)]).is_some());
    }

    #[test]
    fn too_little_ink_or_a_bad_size_gives_no_verdict() {
        // Ảnh trơn, hoặc chỉ vài chấm: không kết luận, và không coi là "không đọc được".
        assert_eq!(ink_coverage(&page(&[]), 200, 40, &[]), None);
        assert_eq!(ink_coverage(&page(&[(5, 9)]), 200, 40, &[]), None);
        assert_eq!(ink_coverage(&[0u8; 10], 200, 40, &[]), None);
        assert_eq!(ink_coverage(&[], 0, 0, &[]), None);
        assert!(!looks_unreadable(None));
        assert!(!looks_unreadable(Some(COVERAGE_MIN)));
        assert!(looks_unreadable(Some(0.48)));
    }

    #[test]
    fn luma_reads_bgra_order() {
        assert_eq!(luma_of_bgra(&[255, 255, 255, 255, 0, 0, 0, 255]), vec![255, 0]);
        // Xanh dương thuần tối hơn đỏ thuần.
        let l = luma_of_bgra(&[255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(l[0] < l[1]);
    }

    #[test]
    fn ai_reading_needs_a_key_and_is_never_the_silent_default() {
        // Mặc định (và giá trị lạ): chỉ mời, không tự gửi ảnh.
        assert_eq!(ai_mode("", true), "ask");
        assert_eq!(ai_mode("bogus", true), "ask");
        assert_eq!(ai_mode("always", true), "always");
        assert_eq!(ai_mode("never", true), "never");
        // Chưa có key thì không mời gì cả, kể cả khi đã chọn "luôn dùng".
        assert_eq!(ai_mode("always", false), "never");
        assert_eq!(ai_mode("ask", false), "never");
    }

    #[test]
    fn ai_answers_are_stripped_to_the_text_itself() {
        assert_eq!(clean_ai_text("  こんにちは\r\n世界  "), Some("こんにちは\n世界".to_string()));
        assert_eq!(clean_ai_text("```\nHello\nworld\n```"), Some("Hello\nworld".to_string()));
        assert_eq!(clean_ai_text("```text\nHello\n```"), Some("Hello".to_string()));
        // Chữ trong ảnh có thể chứa ``` ở giữa: không đụng.
        assert_eq!(clean_ai_text("a ``` b"), Some("a ``` b".to_string()));
        assert_eq!(clean_ai_text("[NO_TEXT]"), None);
        assert_eq!(clean_ai_text(" [NO_TEXT]\n"), None);
        assert_eq!(clean_ai_text("   "), None);
        assert_eq!(clean_ai_text("```\n```"), None);
    }

    /// Gọi OCR thật của Windows trên một ảnh trắng trơn: phải chạy được tới cùng và báo
    /// "không thấy chữ" (hoặc "noocr" nếu máy chưa cài bộ đọc nào), không được lỗi WinRT.
    /// `cargo test ocr -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_blank_image_has_no_text() {
        let (w, h) = (320u32, 120u32);
        let white = vec![255u8; (w * h * 4) as usize];
        let got = recognize(&white, w, h, "").map(|r| r.text);
        assert!(matches!(got, Err("notext") | Err("noocr")), "{got:?}");
        assert_eq!(recognize(&white[..16], w, h, "").map(|r| r.text), Err("image"));
    }
}
