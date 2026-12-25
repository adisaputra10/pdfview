//! The request and reply shapes of the supported AI services.

use serde_json::{Value, json};

const CLAUDE_HOST: &str = "api.anthropic.com";
const OPENAI_HOST: &str = "api.openai.com";
const CLAUDE_MAX_TOKENS: u32 = 16_000;
/// Models that may retry on another model when a request is declined.
const CLAUDE_FALLBACK_MODELS: [&str; 7] = [
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-opus-5-6",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-6",
    "claude-sonnet-5-5",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Api {
    /// `/chat/completions`: ChatGPT and other OpenAI-compatible servers.
    Chat,
    /// Anthropic's Messages API.
    Claude,
    /// OpenAI's Responses API, the only one that serves Codex models.
    Responses,
}

fn host(base: &str) -> &str {
    let rest = base.split_once("://").map_or("", |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

/// Only `https` addresses of the vendors count, so a key is never sent in clear.
fn is_vendor(base: &str, vendor: &str) -> bool {
    base.starts_with("https://") && host(base).eq_ignore_ascii_case(vendor)
}

pub(super) fn is_claude(base: &str) -> bool {
    is_vendor(base, CLAUDE_HOST)
}

pub(super) fn api_for(base: &str, model: &str) -> Api {
    if is_claude(base) {
        Api::Claude
    } else if is_vendor(base, OPENAI_HOST) && model.contains("codex") {
        Api::Responses
    } else {
        Api::Chat
    }
}

/// The API base, also when a full endpoint or a vendor's bare host was entered.
pub(super) fn api_base(address: &str) -> String {
    let mut base = address.trim().trim_end_matches('/');
    for endpoint in ["/chat/completions", "/messages", "/responses"] {
        base = base.strip_suffix(endpoint).unwrap_or(base);
    }
    let bare_vendor = [CLAUDE_HOST, OPENAI_HOST]
        .iter()
        .any(|vendor| base.eq_ignore_ascii_case(&format!("https://{vendor}")));
    if bare_vendor {
        format!("{base}/v1")
    } else {
        base.to_string()
    }
}

pub(super) fn headers(base: &str, api_key: &str) -> Vec<(&'static str, String)> {
    let key = api_key.trim();
    let mut headers = Vec::new();
    if is_claude(base) {
        headers.push(("anthropic-version", "2023-06-01".to_string()));
        if !key.is_empty() {
            headers.push(("x-api-key", key.to_string()));
        }
    } else if !key.is_empty() {
        headers.push(("Authorization", format!("Bearer {key}")));
    }
    headers
}

/// Route, extra headers and body for one reply. `messages` use the chat shape.
pub(super) fn request(
    api: Api,
    model: &str,
    messages: Vec<Value>,
) -> (&'static str, Vec<(&'static str, String)>, Value) {
    match api {
        Api::Chat => (
            "/chat/completions",
            Vec::new(),
            json!({ "model": model, "messages": messages, "stream": false }),
        ),
        Api::Responses => (
            "/responses",
            Vec::new(),
            json!({ "model": model, "input": messages, "store": false }),
        ),
        Api::Claude => {
            // Claude takes the instructions apart from the conversation.
            let (system, turns): (Vec<Value>, Vec<Value>) =
                messages.into_iter().partition(|m| m["role"] == "system");
            let system = system
                .iter()
                .filter_map(|m| m["content"].as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            let turns: Vec<Value> = turns
                .into_iter()
                .skip_while(|m| m["role"] != "user")
                .collect();
            let mut body = json!({
                "model": model,
                "max_tokens": CLAUDE_MAX_TOKENS,
                "system": system,
                "messages": turns,
            });
            let mut extra = Vec::new();
            if CLAUDE_FALLBACK_MODELS.contains(&model) {
                body["fallbacks"] = json!("default");
                extra.push((
                    "anthropic-beta",
                    "server-side-fallback-2026-07-01".to_string(),
                ));
            }
            ("/messages", extra, body)
        }
    }
}

/// All `text` values of the blocks of one type.
fn joined(blocks: &Value, kind: &str) -> String {
    blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == kind)
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("")
}

pub(super) fn reply_text(api: Api, reply: &Value) -> Result<String, String> {
    let (text, cut) = match api {
        Api::Chat => (
            reply["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            reply["choices"][0]["finish_reason"] == "length",
        ),
        Api::Claude => {
            if reply["stop_reason"] == "refusal" {
                return Err("Claude declined this request".to_string());
            }
            (
                joined(&reply["content"], "text"),
                reply["stop_reason"] == "max_tokens",
            )
        }
        Api::Responses => (
            reply["output"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| joined(&item["content"], "output_text"))
                .collect::<Vec<_>>()
                .join(""),
            reply["status"] == "incomplete",
        ),
    };
    // Some local reasoning models put their reasoning inline; show only the answer.
    let text = text.rsplit("</think>").next().unwrap_or_default().trim();
    if text.is_empty() {
        return Err("The AI server returned an empty answer".to_string());
    }
    Ok(if cut {
        format!("{text}\n\n[The reply was cut off at the model's length limit.]")
    } else {
        text.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = "https://api.anthropic.com/v1";
    const OPENAI: &str = "https://api.openai.com/v1";

    #[test]
    fn the_service_is_chosen_from_address_and_model() {
        assert_eq!(api_for(CLAUDE, "claude-opus-5-6"), Api::Claude);
        assert_eq!(api_for(OPENAI, "x-codex"), Api::Responses);
        assert_eq!(api_for(OPENAI, "gpt-x"), Api::Chat);
        assert_eq!(api_for("https://my.server/v1", "x-codex"), Api::Chat);
        assert!(!is_claude("http://api.anthropic.com/v1"));
        assert!(!is_claude("https://api.anthropic.com.evil.test/v1"));
    }

    #[test]
    fn addresses_are_completed_and_trimmed() {
        assert_eq!(api_base(" https://api.anthropic.com/ "), CLAUDE);
        assert_eq!(api_base("https://api.anthropic.com/v1/messages"), CLAUDE);
        assert_eq!(
            api_base("https://x.test/v1/chat/completions"),
            "https://x.test/v1"
        );
    }

    #[test]
    fn claude_requests_use_its_own_shape_and_headers() {
        let messages = vec![
            json!({"role": "system", "content": "rules"}),
            json!({"role": "assistant", "content": "old"}),
            json!({"role": "user", "content": "hi"}),
        ];
        let (route, extra, body) = request(Api::Claude, "claude-opus-5-6", messages);
        assert_eq!(route, "/messages");
        assert_eq!(body["system"], "rules");
        assert_eq!(body["messages"], json!([{"role": "user", "content": "hi"}]));
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(extra[0].0, "anthropic-beta");
        let sent = headers(CLAUDE, " k ");
        assert!(sent.contains(&("x-api-key", "k".to_string())));
        assert!(sent.iter().all(|h| h.0 != "Authorization"));

        let (_, extra, body) = request(Api::Claude, "claude-haiku-5-5", Vec::new());
        assert!(extra.is_empty() && body.get("fallbacks").is_none());
    }

    #[test]
    fn each_reply_shape_is_read() {
        let chat = json!({"choices": [{"message": {"content": "<think>x</think> A"}}]});
        assert_eq!(reply_text(Api::Chat, &chat).unwrap(), "A");
        let claude = json!({"stop_reason": "end_turn", "content": [
            {"type": "thinking", "thinking": ""}, {"type": "text", "text": "B"}]});
        assert_eq!(reply_text(Api::Claude, &claude).unwrap(), "B");
        let responses = json!({"status": "completed", "output": [
            {"type": "reasoning"},
            {"type": "message", "content": [{"type": "output_text", "text": "C"}]}]});
        assert_eq!(reply_text(Api::Responses, &responses).unwrap(), "C");
        assert!(reply_text(Api::Claude, &json!({"stop_reason": "refusal"})).is_err());
    }
}
