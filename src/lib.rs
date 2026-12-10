use std::env;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum InfraiError { Config(String), Transport(String), Api { code: String, message: String, status: i32 } }

impl std::fmt::Display for InfraiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self { Self::Config(message) | Self::Transport(message) => write!(f, "{}", message), Self::Api { code, message, status } => write!(f, "{} ({}): {}", code, status, message) }
    }
}
impl std::error::Error for InfraiError {}

#[derive(Debug, PartialEq)]
pub enum DeliveryDecision { Retry { next_attempt: u32 }, Delivered, DeadLetter }

pub fn delivery_decision(attempt: u32, status: u16) -> DeliveryDecision {
    if (200..300).contains(&status) { DeliveryDecision::Delivered }
    else if attempt < 4 { DeliveryDecision::Retry { next_attempt: attempt + 1 } }
    else { DeliveryDecision::DeadLetter }
}

pub fn verify_webhook_signature(body: &str, secret: &str, signature: &str) -> Result<bool, InfraiError> {
    let mut child = Command::new("openssl").args(["dgst", "-sha256", "-hmac", secret]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| InfraiError::Transport(e.to_string()))?;
    child.stdin.as_mut().ok_or_else(|| InfraiError::Transport("could not open signature input".into()))?.write_all(body.as_bytes()).map_err(|e| InfraiError::Transport(e.to_string()))?;
    let output = child.wait_with_output().map_err(|e| InfraiError::Transport(e.to_string()))?;
    let output_text = String::from_utf8_lossy(&output.stdout);
    let digest = output_text.split('=').nth(1).unwrap_or("").trim();
    Ok(signature.strip_prefix("sha256=").unwrap_or(signature) == digest)
}

pub struct Infrai { key: String, base_url: String }

impl Infrai {
    pub fn from_env() -> Result<Self, InfraiError> {
        let key = env::var("INFRAI_API_KEY").map_err(|_| InfraiError::Config("set INFRAI_API_KEY".into()))?;
        Ok(Self { key, base_url: "https://api.infrai.cc".into() })
    }

    fn call(&self, method: &str, path: &str, body: Option<&str>) -> Result<String, InfraiError> {
        for attempt in 0..4 {
            let mut command = Command::new("curl");
            command.args(["--silent", "--show-error", "--request", method, "--header", &format!("Authorization: Bearer {}", self.key), "--header", "Content-Type: application/json", "--write-out", "\n%{http_code}", &format!("{}{}", self.base_url, path)]);
            if let Some(json) = body { command.args(["--data", json]); }
            let output = command.output().map_err(|e| InfraiError::Transport(e.to_string()))?;
            let raw = String::from_utf8_lossy(&output.stdout).to_string();
            let (payload, status) = raw.rsplit_once('\n').ok_or_else(|| InfraiError::Transport("invalid HTTP response".into()))?;
            let status: i32 = status.parse().map_err(|_| InfraiError::Transport("invalid HTTP status".into()))?;
            let ok = json_bool(payload, "ok").unwrap_or(false);
            if !ok {
                let code = json_string(payload, "code").unwrap_or_else(|| "API_ERROR".into());
                let message = json_string(payload, "message").unwrap_or_else(|| "request rejected".into());
                if status == 429 && attempt < 3 { sleep(Duration::from_secs(1 << attempt)); continue; }
                return Err(InfraiError::Api { code, message, status });
            }
            return Ok(payload.to_string());
        }
        Err(InfraiError::Transport("retry budget exhausted".into()))
    }

    pub fn queue_create(&self, name: &str) -> Result<String, InfraiError> { self.call("POST", "/v1/queue/create", Some(&format!(r#"{{"name":"{}"}}"#, name))) }
    // The copied capability idiom is queue.publish; it uses POST /v1/queue/publish.
    pub fn queue_publish(&self, queue: &str, payload: &str) -> Result<String, InfraiError> { self.call("POST", "/v1/queue/publish", Some(&format!(r#"{{"queue":"{}","payload":{}}}"#, queue, payload))) }
    pub fn queue_consume(&self, queue: &str) -> Result<String, InfraiError> { self.call("POST", "/v1/queue/consume", Some(&format!(r#"{{"queue":"{}","max_messages":1,"visibility_timeout":30}}"#, queue))) }
    pub fn webhook_register(&self, url: &str, events: &str, secret: &str) -> Result<String, InfraiError> { self.call("POST", "/v1/account/webhooks/register", Some(&format!(r#"{{"url":"{}","events":["{}"],"secret":"{}"}}"#, url, events, secret))) }
    pub fn webhook_deliveries(&self, id: &str) -> Result<String, InfraiError> { self.call("GET", &format!("/v1/account/webhooks/deliveries/{}", id), None) }
}

fn json_string(input: &str, key: &str) -> Option<String> {
    let marker = format!(r#""{}":"#, key); let start = input.find(&marker)? + marker.len(); let rest = &input[start..]; let end = rest.find('"')?; Some(rest[..end].to_string())
}
fn json_bool(input: &str, key: &str) -> Option<bool> { let marker = format!(r#""{}":"#, key); let rest = &input[input.find(&marker)? + marker.len()..]; if rest.starts_with("true") { Some(true) } else if rest.starts_with("false") { Some(false) } else { None } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_transient_delivery_and_dead_letters_after_four_attempts() {
        assert_eq!(delivery_decision(1, 503), DeliveryDecision::Retry { next_attempt: 2 });
        assert_eq!(delivery_decision(4, 503), DeliveryDecision::DeadLetter);
        assert_eq!(delivery_decision(1, 204), DeliveryDecision::Delivered);
    }
}
