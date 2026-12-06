// LLM calls, server-side (Rust) so there is no browser CORS issue and the API key
// never reaches the webview. Providers: Anthropic, Gemini (API key), and "chatgpt"
// (signed-in ChatGPT account through the Codex CLI, see codex.rs).

use serde_json::{json, Value};

use crate::chat::{parse_anthropic_event, parse_gemini_chunk, ChatMsg, SseLines};
use crate::store::Settings;

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2023-06-01";

// Provider-agnostic entry point used by the command layer. Routes the prompt by
// settings.provider. `max_tokens` does not apply to "chatgpt" (Codex has no such knob).
pub async fn complete(
    settings: &Settings,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, String> {
    match settings.provider.as_str() {
        "chatgpt" => crate::codex::complete(system, user, &settings.chatgpt_model).await,
        "gemini" => {
            gemini_complete(
                &settings.gemini_key,
                &settings.gemini_model,
                system,
                user,
                max_tokens,
            )
            .await
        }
        _ => {
            anthropic_complete(&settings.api_key, &settings.model, system, user, max_tokens).await
        }
    }
}

// Same routing for one prompt plus one PNG image (reading the text in a screenshot,
// ocr.rs). The image only leaves the machine through this call.
pub async fn complete_image(
    settings: &Settings,
    system: &str,
    user: &str,
    png: &[u8],
    max_tokens: u32,
) -> Result<String, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);
    match settings.provider.as_str() {
        "chatgpt" => {
            let url = format!("data:image/png;base64,{b64}");
            crate::codex::complete_image(system, user, url, &settings.chatgpt_model).await
        }
        "gemini" => {
            let body = gemini_image_body(system, user, &b64, max_tokens);
            gemini_send(&settings.gemini_key, &settings.gemini_model, &body).await
        }
        _ => {
            let body = anthropic_image_body(&settings.model, system, user, &b64, max_tokens);
            anthropic_send(&settings.api_key, &body).await
        }
    }
}

// Fetch the list of Gemini models available to this API key, keeping only the
// ones that support generateContent. Returns (id, display_name) pairs, newest
// first-ish (the API returns them grouped; we sort to surface 2.5 > 2.0 > 1.5).
pub async fn gemini_list_models(api_key: &str) -> Result<Vec<(String, String)>, String> {
    if api_key.trim().is_empty() {
        return Err("Chưa nhập Gemini API key.".to_string());
    }
    // Key đi qua header, không nằm trong URL: lỗi kết nối của reqwest in cả URL ra
    // và lỗi đó được hiện lên giao diện.
    let client = reqwest::Client::new();
    let resp = client
        .get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=200")
        .header("x-goog-api-key", api_key)
        .send()
        .await
        .map_err(|e| format!("Lỗi kết nối: {e}"))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi: {e}"))?;
    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error");
        return Err(format!("Gemini {status}: {msg}"));
    }

    let mut out: Vec<(String, String)> = Vec::new();
    if let Some(models) = val.get("models").and_then(|m| m.as_array()) {
        for m in models {
            let supports = m
                .get("supportedGenerationMethods")
                .and_then(|s| s.as_array())
                .map(|arr| {
                    arr.iter()
                        .any(|v| v.as_str() == Some("generateContent"))
                })
                .unwrap_or(false);
            if !supports {
                continue;
            }
            // name is "models/gemini-2.5-flash" → strip the prefix.
            let id = m
                .get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.trim_start_matches("models/").to_string());
            let Some(id) = id else { continue };
            // Skip non-chat helpers (embeddings, aqa, etc.)
            if !id.starts_with("gemini") {
                continue;
            }
            let display = m
                .get("displayName")
                .and_then(|d| d.as_str())
                .unwrap_or(&id)
                .to_string();
            out.push((id, display));
        }
    }

    // Sort newest-major-version first, then by name; keep it stable & readable.
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out)
}

// List Anthropic models available to this key (GET /v1/models).
pub async fn anthropic_list_models(api_key: &str) -> Result<Vec<(String, String)>, String> {
    if api_key.trim().is_empty() {
        return Err("Chưa nhập Anthropic API key.".to_string());
    }
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.anthropic.com/v1/models?limit=100")
        .header("x-api-key", api_key)
        .header("anthropic-version", API_VERSION)
        .send()
        .await
        .map_err(|e| format!("Lỗi kết nối: {e}"))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi: {e}"))?;
    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error");
        return Err(format!("Anthropic {status}: {msg}"));
    }
    let mut out: Vec<(String, String)> = Vec::new();
    if let Some(arr) = val.get("data").and_then(|d| d.as_array()) {
        for m in arr {
            let id = m.get("id").and_then(|i| i.as_str());
            let Some(id) = id else { continue };
            let name = m
                .get("display_name")
                .and_then(|d| d.as_str())
                .unwrap_or(id)
                .to_string();
            out.push((id.to_string(), name));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out)
}

pub async fn gemini_complete(
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, String> {
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "role": "user", "parts": [{ "text": user }] }],
        "generationConfig": { "maxOutputTokens": max_tokens }
    });
    gemini_send(api_key, model, &body).await
}

/// Thân yêu cầu Gemini cho một câu hỏi kèm một ảnh PNG (base64): ảnh đứng trước chữ.
pub fn gemini_image_body(system: &str, user: &str, png_b64: &str, max_tokens: u32) -> Value {
    json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "role": "user", "parts": [
            { "inlineData": { "mimeType": "image/png", "data": png_b64 } },
            { "text": user }
        ] }],
        "generationConfig": { "maxOutputTokens": max_tokens }
    })
}

async fn gemini_send(api_key: &str, model: &str, body: &Value) -> Result<String, String> {
    if api_key.trim().is_empty() {
        return Err("Chưa cấu hình Gemini API key. Mở Cài đặt để nhập key.".to_string());
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        model
    );

    let client = reqwest::Client::new();
    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .header("content-type", "application/json")
        .json(body)
        .send()
        .await
        .map_err(|e| format!("Lỗi kết nối: {e}"))?;

    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi: {e}"))?;

    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error");
        return Err(format!("Gemini {status}: {msg}"));
    }

    // candidates[0].content.parts[*].text, skipping any "thought" parts.
    let text = val
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter(|p| p.get("thought").and_then(|t| t.as_bool()) != Some(true))
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();

    if text.trim().is_empty() {
        return Err("Phản hồi rỗng từ Gemini.".to_string());
    }
    Ok(text)
}

pub async fn anthropic_complete(
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, String> {
    let body = json!({
        "model": model,
        "max_tokens": max_tokens,
        "system": system,
        "messages": [{ "role": "user", "content": user }],
    });
    anthropic_send(api_key, &body).await
}

/// Thân yêu cầu Anthropic cho một câu hỏi kèm một ảnh PNG (base64): ảnh đứng trước chữ.
pub fn anthropic_image_body(model: &str, system: &str, user: &str, png_b64: &str, max_tokens: u32) -> Value {
    json!({
        "model": model,
        "max_tokens": max_tokens,
        "system": system,
        "messages": [{ "role": "user", "content": [
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": png_b64 } },
            { "type": "text", "text": user }
        ] }],
    })
}

async fn anthropic_send(api_key: &str, body: &Value) -> Result<String, String> {
    if api_key.trim().is_empty() {
        return Err("Chưa cấu hình API key. Mở Cài đặt để nhập Anthropic API key.".to_string());
    }

    let client = reqwest::Client::new();
    let resp = client
        .post(API_URL)
        .header("x-api-key", api_key)
        .header("anthropic-version", API_VERSION)
        .header("content-type", "application/json")
        .json(body)
        .send()
        .await
        .map_err(|e| format!("Lỗi kết nối: {e}"))?;

    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi: {e}"))?;

    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error");
        return Err(format!("API {status}: {msg}"));
    }

    let text = val
        .get("content")
        .and_then(|c| c.as_array())
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();

    if text.trim().is_empty() {
        return Err("Phản hồi rỗng từ model.".to_string());
    }
    Ok(text)
}

// Multi-turn streaming chat (pet Quick Chat). `on_delta` gets each raw text
// chunk as it arrives and returns false to stop early. Returns the full raw text.
pub async fn stream_chat<F: FnMut(&str) -> bool>(
    settings: &Settings,
    system: &str,
    messages: &[ChatMsg],
    max_tokens: u32,
    mut on_delta: F,
) -> Result<String, String> {
    if settings.provider == "chatgpt" {
        let input = crate::codex::flatten_history(messages);
        return crate::codex::stream(system, &input, &settings.chatgpt_model, on_delta).await;
    }
    let gemini = settings.provider == "gemini";
    let client = reqwest::Client::new();
    let req = if gemini {
        if settings.gemini_key.trim().is_empty() {
            return Err("Chưa cấu hình Gemini API key. Mở Cài đặt để nhập key.".to_string());
        }
        let contents: Vec<Value> = messages
            .iter()
            .map(|m| {
                let role = if m.role == "assistant" { "model" } else { "user" };
                json!({ "role": role, "parts": [{ "text": m.content }] })
            })
            .collect();
        // Key đi qua header chứ không nằm trong URL: lỗi kết nối của reqwest
        // in cả URL ra, và lỗi đó được hiện lên bong bóng chat.
        client
            .post(format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse",
                settings.gemini_model
            ))
            .header("x-goog-api-key", &settings.gemini_key)
            .json(&json!({
                "systemInstruction": { "parts": [{ "text": system }] },
                "contents": contents,
                "generationConfig": { "maxOutputTokens": max_tokens }
            }))
    } else {
        if settings.api_key.trim().is_empty() {
            return Err("Chưa cấu hình API key. Mở Cài đặt để nhập Anthropic API key.".to_string());
        }
        let msgs: Vec<Value> = messages
            .iter()
            .map(|m| json!({ "role": m.role, "content": m.content }))
            .collect();
        client
            .post(API_URL)
            .header("x-api-key", &settings.api_key)
            .header("anthropic-version", API_VERSION)
            .json(&json!({
                "model": settings.model,
                "max_tokens": max_tokens,
                "system": system,
                "messages": msgs,
                "stream": true,
            }))
    };

    let mut resp = req.send().await.map_err(|e| format!("Lỗi kết nối: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let val: Value = resp.json().await.unwrap_or(Value::Null);
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error");
        let who = if gemini { "Gemini" } else { "API" };
        return Err(format!("{who} {status}: {msg}"));
    }

    let mut lines = SseLines::default();
    let mut full = String::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi: {e}"))?
    {
        for data in lines.push(&chunk) {
            let Ok(val) = serde_json::from_str::<Value>(&data) else {
                continue; // e.g. "[DONE]" sentinels
            };
            let delta = if gemini {
                parse_gemini_chunk(&val)?
            } else {
                parse_anthropic_event(&val)?.unwrap_or_default()
            };
            if delta.is_empty() {
                continue;
            }
            full.push_str(&delta);
            if !on_delta(&delta) {
                return Ok(full);
            }
        }
    }
    Ok(full)
}

/// Dòng mở đầu mô hình viết khi đoạn cần dịch đã là ngôn ngữ đích (và nó đã dịch sang ngôn
/// ngữ thứ hai). Cửa sổ dịch nhanh dựa vào đó để báo cho người dùng.
pub const ALREADY_MARK: &str = "[[ALREADY]]";

/// Ngôn ngữ thứ hai cho cửa sổ dịch nhanh: `alt` trong Cài đặt nếu hợp lệ và khác `target`;
/// không thì tiếng Anh, hoặc tiếng Việt khi chính đích đã là tiếng Anh.
pub fn alt_target(target: &str, alt: &str) -> &'static str {
    let pick = match alt.trim() {
        "vi" => "vi",
        "en" => "en",
        "ja" => "ja",
        _ => "",
    };
    if !pick.is_empty() && pick != target.trim() {
        pick
    } else if target.trim() == "en" {
        "vi"
    } else {
        "en"
    }
}

/// Tách dấu `ALREADY_MARK` khỏi câu trả lời: (đã là ngôn ngữ đích?, bản dịch). Chỉ nhận dấu ở
/// đầu câu trả lời (mô hình đôi khi bọc nó trong `` ` `` hoặc in đậm); dấu nằm giữa bản dịch là
/// chữ của bản dịch, không đụng.
pub fn split_already(raw: &str) -> (bool, String) {
    let t = raw.trim_start();
    let t2 = t.trim_start_matches(['`', '*', ' ']);
    if let Some(rest) = t2.strip_prefix(ALREADY_MARK) {
        let rest = rest.trim_start_matches(['`', '*', ' ', ':']);
        return (true, rest.trim().to_string());
    }
    (false, raw.trim().to_string())
}

// Cheap script heuristic so quick-reply can default its target language to the
// language of the selected text (Japanese vs. everything-else → English).
pub fn detect_lang(text: &str) -> &'static str {
    for ch in text.chars() {
        let c = ch as u32;
        // Hiragana, Katakana, CJK Unified Ideographs.
        if (0x3040..=0x30FF).contains(&c) || (0x4E00..=0x9FFF).contains(&c) {
            return "ja";
        }
    }
    "en"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_language_never_equals_the_target() {
        assert_eq!(alt_target("vi", "en"), "en");
        assert_eq!(alt_target("vi", "ja"), "ja");
        assert_eq!(alt_target("ja", "vi"), "vi");
        // Trùng đích hoặc giá trị lạ: tự chọn.
        assert_eq!(alt_target("vi", "vi"), "en");
        assert_eq!(alt_target("en", "en"), "vi");
        assert_eq!(alt_target("ja", ""), "en");
        assert_eq!(alt_target("en", "xx"), "vi");
    }

    #[test]
    fn the_already_mark_is_only_read_at_the_start() {
        assert_eq!(split_already("[[ALREADY]]\nHello team"), (true, "Hello team".to_string()));
        assert_eq!(split_already("  `[[ALREADY]]`\n\nHello"), (true, "Hello".to_string()));
        assert_eq!(split_already("**[[ALREADY]]** Hello"), (true, "Hello".to_string()));
        assert_eq!(split_already("Xin chào\n"), (false, "Xin chào".to_string()));
        // Dấu ở giữa là chữ của bản dịch.
        assert_eq!(split_already("Gõ [[ALREADY]] vào ô"), (false, "Gõ [[ALREADY]] vào ô".to_string()));
        // Chỉ có dấu: bản dịch rỗng, người gọi tự báo lỗi.
        assert_eq!(split_already("[[ALREADY]]"), (true, String::new()));
    }

    #[test]
    fn image_requests_carry_the_png_before_the_prompt() {
        let a = anthropic_image_body("m", "sys", "read", "QUJD", 100);
        assert_eq!(a["system"], "sys");
        let parts = a["messages"][0]["content"].as_array().unwrap();
        assert_eq!(parts[0]["type"], "image");
        assert_eq!(parts[0]["source"]["media_type"], "image/png");
        assert_eq!(parts[0]["source"]["data"], "QUJD");
        assert_eq!(parts[1]["text"], "read");

        let g = gemini_image_body("sys", "read", "QUJD", 100);
        assert_eq!(g["systemInstruction"]["parts"][0]["text"], "sys");
        let parts = g["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts[0]["inlineData"]["mimeType"], "image/png");
        assert_eq!(parts[0]["inlineData"]["data"], "QUJD");
        assert_eq!(parts[1]["text"], "read");
        assert_eq!(g["generationConfig"]["maxOutputTokens"], 100);
    }
}
