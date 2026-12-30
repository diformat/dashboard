use std::time::Duration;

use reqwest::Client;
use serde::{de::DeserializeOwned, Serialize};

use crate::config::Config;

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    temperature: f32,
    messages: [ChatMessage<'a>; 2],
}

/// Calls an OpenAI-compatible `/chat/completions` endpoint and deserializes JSON output.
/// Returns `None` if LLM env vars are not configured, if the request fails, or if parsing fails,
/// so callers can transparently fall back to deterministic heuristics.
pub async fn complete_json<T: DeserializeOwned>(
    config: &Config,
    system_prompt: &str,
    user_prompt: &str,
) -> Option<T> {
    let base_url = config.llm_base_url.as_deref()?;
    let api_key = config.llm_api_key.as_deref()?;

    let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let client = Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .ok()?;

    let payload = ChatCompletionRequest {
        model: &config.llm_model,
        temperature: 0.2,
        messages: [
            ChatMessage {
                role: "system",
                content: system_prompt,
            },
            ChatMessage {
                role: "user",
                content: user_prompt,
            },
        ],
    };

    let resp = match client
        .post(&endpoint)
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!(error = %err, "LLM request failed; falling back to deterministic agent");
            return None;
        }
    };

    if !resp.status().is_success() {
        tracing::warn!(
            status = %resp.status(),
            "LLM endpoint returned non-success status; falling back to deterministic agent"
        );
        return None;
    }

    let body: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(err) => {
            tracing::warn!(error = %err, "Failed reading LLM JSON response");
            return None;
        }
    };

    let content = body
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(|c| c.as_str())?;

    let cleaned = strip_markdown_json_fence(content);
    match serde_json::from_str::<T>(cleaned) {
        Ok(parsed) => Some(parsed),
        Err(err) => {
            tracing::warn!(error = %err, "LLM returned invalid JSON for schema; falling back");
            None
        }
    }
}

pub fn strip_markdown_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(fence_start) = trimmed
        .find("```json")
        .map(|i| i + "```json".len())
        .or_else(|| {
            trimmed.find("```").map(|i| {
                let after = &trimmed[i + 3..];
                if let Some(nl) = after.find('\n') {
                    i + 3 + nl + 1
                } else {
                    i + 3
                }
            })
        })
    {
        if let Some(rel_end) = trimmed[fence_start..].find("```") {
            return trimmed[fence_start..fence_start + rel_end].trim();
        }
    }

    let obj_start = trimmed.find('{');
    let arr_start = trimmed.find('[');
    match (obj_start, arr_start) {
        (Some(os), Some(as_)) if as_ < os => {
            if let Some(end) = trimmed.rfind(']') {
                if end >= as_ {
                    return &trimmed[as_..=end];
                }
            }
        }
        (Some(os), _) => {
            if let Some(end) = trimmed.rfind('}') {
                if end >= os {
                    return &trimmed[os..=end];
                }
            }
        }
        (None, Some(as_)) => {
            if let Some(end) = trimmed.rfind(']') {
                if end >= as_ {
                    return &trimmed[as_..=end];
                }
            }
        }
        (None, None) => {}
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_fence() {
        assert_eq!(
            strip_markdown_json_fence("```json\n{\"ok\":true}\n```"),
            "{\"ok\":true}"
        );
        assert_eq!(
            strip_markdown_json_fence("Berikut JSON-nya:\n{\"a\":1}\nSelesai."),
            "{\"a\":1}"
        );
    }

    #[test]
    fn test_strip_fence_preamble_and_arrays() {
        assert_eq!(
            strip_markdown_json_fence(
                "Hasil analisis:\n```json\n[{\"id\":1},{\"id\":2}]\n```\nTerima kasih."
            ),
            "[{\"id\":1},{\"id\":2}]"
        );
        assert_eq!(
            strip_markdown_json_fence("Ini daftar bab [{\"title\":\"BAB I\"}] selesai."),
            "[{\"title\":\"BAB I\"}]"
        );
    }
}
