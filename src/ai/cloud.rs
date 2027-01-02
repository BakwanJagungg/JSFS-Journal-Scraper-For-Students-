//! Optional free Cloud AI API provider (Groq, Google Gemini, or OpenAI-Compatible).

use super::{parse_json_lenient, run_selective_enrichment, GLOBAL_AI_BREAKER};
use crate::config::{MatcherConfig, CLOUD_PER_ITEM_TIMEOUT_SECS};
use crate::models::JournalRecord;
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GROQ_CHAT_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";

/// Validate a user-supplied OpenAI-compatible base URL: only `https://` is accepted,
/// except for `localhost` / `127.0.0.1` where plain `http://` is allowed (local gateways).
fn validate_cloud_base_url(clean: &str) -> Result<(), String> {
    let parsed =
        url::Url::parse(clean).map_err(|e| format!("Base URL Cloud API tidak valid: {e}"))?;
    let host = parsed.host_str().unwrap_or("");
    let is_local = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if is_local => Ok(()),
        "http" => Err(
            "Base URL Cloud API harus memakai https:// agar API key tidak terkirim tanpa enkripsi (http:// hanya diizinkan untuk localhost atau 127.0.0.1)."
                .to_string(),
        ),
        other => Err(format!(
            "Skema Base URL Cloud API tidak didukung: {other}. Gunakan https://."
        )),
    }
}

/// Resolve endpoint URL for OpenAI-compatible providers (`groq` or custom `base_url`).
pub fn resolve_openai_chat_url(provider: &str, base_url: &str) -> Result<String, String> {
    if provider == "groq" {
        return Ok(GROQ_CHAT_URL.to_string());
    }
    let clean = base_url.trim().trim_end_matches('/');
    if clean.is_empty() {
        return Ok("https://api.openai.com/v1/chat/completions".to_string());
    }
    validate_cloud_base_url(clean)?;
    if clean.ends_with("/chat/completions") {
        Ok(clean.to_string())
    } else {
        Ok(format!("{clean}/chat/completions"))
    }
}

/// Resolve Google Gemini `generateContent` endpoint for the chosen model.
/// The API key is sent via the `x-goog-api-key` header, never in the URL.
pub fn resolve_gemini_url(model: &str) -> String {
    let m = model.trim().trim_start_matches("models/");
    format!("{GEMINI_API_BASE}/{m}:generateContent")
}

async fn call_cloud_json(
    client: &reqwest::Client,
    cfg: &MatcherConfig,
    prompt: &str,
) -> Result<Value, String> {
    let key = cfg.cloud_api_key.trim();
    if key.is_empty() {
        return Err("API Key belum diisi".to_string());
    }
    let provider = cfg.normalized_provider();
    let model = cfg.effective_cloud_model();

    if provider == "gemini" {
        let url = resolve_gemini_url(&model);
        let body = serde_json::json!({
            "contents": [{ "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "temperature": 0,
                "maxOutputTokens": 256,
                "responseMimeType": "application/json"
            }
        });
        let resp = client
            .post(&url)
            .header("x-goog-api-key", key)
            .json(&body)
            .timeout(Duration::from_secs(CLOUD_PER_ITEM_TIMEOUT_SECS))
            .send()
            .await
            .map_err(|e| format!("Koneksi Gemini gagal: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Gemini HTTP {status}: {}",
                err_txt.chars().take(160).collect::<String>()
            ));
        }
        let val: Value = resp.json().await.map_err(|e| e.to_string())?;
        let text = val["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .ok_or_else(|| "Respons Gemini kosong".to_string())?;
        return parse_json_lenient(text);
    }

    // Groq & OpenAI-Compatible chat completions
    let url = resolve_openai_chat_url(provider, &cfg.cloud_base_url)?;
    let mut body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": "You return only valid minified JSON without markdown." },
            { "role": "user", "content": prompt }
        ],
        "temperature": 0,
        "max_tokens": 256
    });
    if provider == "groq" {
        body["response_format"] = serde_json::json!({ "type": "json_object" });
    }

    let resp = client
        .post(&url)
        .bearer_auth(key)
        .json(&body)
        .timeout(Duration::from_secs(CLOUD_PER_ITEM_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| format!("Koneksi Cloud API gagal: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Cloud HTTP {status}: {}",
            err_txt.chars().take(160).collect::<String>()
        ));
    }

    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let content = val["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "Respons Cloud API kosong".to_string())?;
    parse_json_lenient(content)
}

/// Live connection test for Groq / Gemini / OpenAI-compatible settings.
pub async fn test_cloud_connection(
    client: &reqwest::Client,
    cfg: &MatcherConfig,
) -> Result<String, String> {
    let started = Instant::now();
    let ping_prompt = r#"Balas HANYA JSON persis berikut: {"ok": true}"#;
    let val = call_cloud_json(client, cfg, ping_prompt).await?;
    let ms = started.elapsed().as_millis();
    let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) || val.is_object();
    if ok {
        Ok(format!(
            "Koneksi {} ({}) berhasil ({} ms).",
            cfg.normalized_provider().to_uppercase(),
            cfg.effective_cloud_model(),
            ms
        ))
    } else {
        Err("Respons JSON tidak valid.".to_string())
    }
}

/// Enrich up to `OLLAMA_MAX_ITEMS` (8) highest-priority incomplete records via Cloud AI API.
pub async fn enrich_records_cloud<F>(
    client: &reqwest::Client,
    records: &mut [JournalRecord],
    usd_to_idr: i64,
    cfg: &MatcherConfig,
    cancel_flag: Arc<AtomicBool>,
    on_progress: F,
) where
    F: Fn(usize, usize, &str) + Send + Sync,
{
    if GLOBAL_AI_BREAKER.is_open() || cfg.cloud_api_key.trim().is_empty() {
        return;
    }
    let src = format!(
        "Cloud:{}/{}",
        cfg.normalized_provider(),
        cfg.effective_cloud_model()
    );
    run_selective_enrichment(
        records,
        usd_to_idr,
        &src,
        cancel_flag,
        on_progress,
        |prompt| async move { call_cloud_json(client, cfg, &prompt).await },
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cloud_endpoint_resolution_and_lenient_json() {
        assert_eq!(resolve_openai_chat_url("groq", "").unwrap(), GROQ_CHAT_URL);
        assert_eq!(
            resolve_openai_chat_url("openai_compatible", "https://openrouter.ai/api/v1/").unwrap(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_chat_url(
                "openai_compatible",
                "https://api.example.com/v1/chat/completions"
            )
            .unwrap(),
            "https://api.example.com/v1/chat/completions"
        );
        let gemini = resolve_gemini_url("gemini-2.5-flash");
        assert!(gemini.ends_with("gemini-2.5-flash:generateContent"));
        assert!(!gemini.contains("key="));

        let fenced =
            "```json\n{\"focus_scope\": \"Riset sistem informasi dan bisnis digital.\"}\n```";
        let parsed = parse_json_lenient(fenced).unwrap();
        assert_eq!(
            parsed["focus_scope"].as_str(),
            Some("Riset sistem informasi dan bisnis digital.")
        );
    }

    #[test]
    fn test_cloud_base_url_rejects_plain_http_except_localhost() {
        let err =
            resolve_openai_chat_url("openai_compatible", "http://evil.example.com/v1").unwrap_err();
        assert!(err.contains("https://"));
        assert!(resolve_openai_chat_url("openai_compatible", "ftp://example.com/v1").is_err());
        assert!(resolve_openai_chat_url("openai_compatible", "bukan url").is_err());
        assert_eq!(
            resolve_openai_chat_url("openai_compatible", "http://localhost:1234/v1").unwrap(),
            "http://localhost:1234/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_chat_url("openai_compatible", "http://127.0.0.1:11434/v1/").unwrap(),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        // Lookalike host must not be treated as localhost.
        assert!(
            resolve_openai_chat_url("openai_compatible", "http://localhost.evil.com/v1").is_err()
        );
    }
}
