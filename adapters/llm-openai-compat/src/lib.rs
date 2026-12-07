#![forbid(unsafe_code)]

//! OpenAI-compatible HTTP adapter (`ureq` + `rustls`) implementing [`glyphgen_ports::LlmPort`].
//! Allows plaintext `http://` strictly for loopback inference hosts (`127.0.0.1`, `localhost`, `[::1]`).

use std::time::Duration;

use glyphgen_kernel::llm::LlmPrompt;
use glyphgen_ports::{LlmPort, PortError};
use serde::{Deserialize, Serialize};

/// OpenAI-compatible `/chat/completions` client.
pub struct OpenAiCompatLlm {
    agent: ureq::Agent,
    endpoint_url: String,
    model: String,
    api_key: Option<String>,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    temperature: f32,
    response_format: ResponseFormat<'a>,
    messages: [ChatMessage<'a>; 2],
}

#[derive(Serialize)]
struct ResponseFormat<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: AssistantMessage,
}

#[derive(Deserialize)]
struct AssistantMessage {
    content: String,
}

impl OpenAiCompatLlm {
    /// Creates a new OpenAI-compatible LLM adapter targeting `base_url` (e.g. `http://127.0.0.1:11434/v1`).
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Result<Self, PortError> {
        let base = base_url.into();
        let trimmed = base.trim().trim_end_matches('/');
        let is_loopback = validate_transport_url(trimmed)?;

        let mut builder = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60)));
        if is_loopback {
            builder = builder.proxy(None);
        }
        let agent = ureq::Agent::new_with_config(builder.build());

        Ok(Self {
            agent,
            endpoint_url: format!("{trimmed}/chat/completions"),
            model: model.into(),
            api_key,
        })
    }
}

fn validate_transport_url(url: &str) -> Result<bool, PortError> {
    if url.starts_with("https://") {
        return Ok(false);
    }
    if let Some(rest) = url.strip_prefix("http://") {
        let authority = rest.split('/').next().unwrap_or_default();
        let host = if authority.starts_with('[') {
            authority
                .split(']')
                .next()
                .map(|s| format!("{s}]"))
                .unwrap_or_default()
        } else {
            authority.split(':').next().unwrap_or_default().to_owned()
        };
        if matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
            return Ok(true);
        }
        return Err(PortError::Transport(format!(
            "plaintext http:// refused for non-loopback host: {host}"
        )));
    }
    Err(PortError::Transport(format!(
        "unsupported LLM endpoint scheme (expected https:// or loopback http://): {url}"
    )))
}

impl LlmPort for OpenAiCompatLlm {
    fn complete(&self, prompt: &LlmPrompt) -> Result<String, PortError> {
        let payload = ChatRequest {
            model: &self.model,
            temperature: 0.0,
            response_format: ResponseFormat { kind: "json_object" },
            messages: [
                ChatMessage {
                    role: "system",
                    content: &prompt.system,
                },
                ChatMessage {
                    role: "user",
                    content: &prompt.user,
                },
            ],
        };
        let body =
            serde_json::to_string(&payload).map_err(|e| PortError::Transport(e.to_string()))?;

        let mut req = self
            .agent
            .post(&self.endpoint_url)
            .header("Content-Type", "application/json");
        if let Some(key) = &self.api_key
            && !key.trim().is_empty()
        {
            req = req.header("Authorization", &format!("Bearer {}", key.trim()));
        }

        let mut response = req
            .send(body.as_bytes())
            .map_err(|e| PortError::Transport(e.to_string()))?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| PortError::Transport(e.to_string()))?;

        let parsed: ChatResponse = serde_json::from_str(&text)
            .map_err(|e| PortError::Transport(format!("invalid LLM response JSON: {e}")))?;
        let first = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| PortError::Transport("LLM response contained zero choices".into()))?;
        Ok(first.message.content)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    #[test]
    fn rejects_remote_plaintext_http_fail_closed() {
        let err = OpenAiCompatLlm::new("http://api.example.com/v1", "gpt-test", None)
            .err()
            .expect("must fail");
        assert!(matches!(err, PortError::Transport(_)));
    }

    #[test]
    fn loopback_server_round_trip_with_bearer_header() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            let mut expected_total = None;
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if expected_total.is_none()
                    && let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let hdrs = String::from_utf8_lossy(&raw[..hdr_end]);
                    let content_len = hdrs
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    expected_total = Some(hdr_end + 4 + content_len);
                }
                if let Some(total) = expected_total
                    && raw.len() >= total
                {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&raw).to_string();
            assert!(req.contains("POST /v1/chat/completions"));
            assert!(
                req.contains("Authorization: Bearer test-secret")
                    || req.contains("authorization: Bearer test-secret")
            );
            assert!(req.contains("\"model\":\"local-qwen\""));

            let json = r#"{"choices":[{"message":{"content":"{\"nodes\":[],\"edges\":[]}"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json.len(),
                json
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        let client = OpenAiCompatLlm::new(
            format!("http://{addr}/v1"),
            "local-qwen",
            Some("test-secret".into()),
        )
        .unwrap();
        let reply = client
            .complete(&LlmPrompt {
                system: "sys".into(),
                user: "usr".into(),
            })
            .unwrap();
        assert_eq!(reply, r#"{"nodes":[],"edges":[]}"#);
        handle.join().unwrap();
    }
}
