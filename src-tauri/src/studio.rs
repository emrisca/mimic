//! The Voice studio's HTTP API.
use serde_json::Value;

use std::time::Duration;

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let response = request.send().await.map_err(|_| "Voice studio is off".to_string())?;
    let status = response.status();
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err("The studio refused this PC".into());
    }
    if !status.is_success() {
        let body: Value = response.json().await.unwrap_or_default();
        return Err(body["detail"].as_str().map(str::to_string).unwrap_or_else(|| format!("The studio answered {status}")));
    }
    Ok(response)
}

async fn json(request: reqwest::RequestBuilder) -> Result<Value, String> {
    send(request).await?.json().await.map_err(|e| e.to_string())
}

pub async fn health(base: &str) -> Result<Value, String> {
    json(client()?.get(format!("{base}/api/health"))).await
}

/// Ask for a line and wait for its WAV.
pub async fn speak(base: &str, voice: &str, text: &str, language: &str, style: &str) -> Result<Vec<u8>, String> {
    if text.chars().count() > 5000 {
        return Err("Keep it under 5000 characters".into());
    }
    let http = client()?;
    let body = serde_json::json!({ "voice": voice, "text": text, "language": language, "style": style, "temperature": 0.9 });
    let mut job = json(http.post(format!("{base}/api/jobs")).json(&body)).await?;
    let id = job["id"].as_str().ok_or("The studio sent no job")?.to_string();
    // Loading a model the first time can take minutes.
    for _ in 0..600 {
        match job["status"].as_str() {
            Some("done") => {
                let audio = send(http.get(format!("{base}/api/jobs/{id}/audio?format=wav"))).await?;
                return audio.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string());
            }
            Some("error") => return Err(job["error"].as_str().unwrap_or("The studio failed").to_string()),
            Some("cancelled") => return Err("Cancelled".into()),
            _ => {}
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        job = json(http.get(format!("{base}/api/jobs/{id}"))).await?;
    }
    Err("The studio took too long".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Answers each request with the next (status, body), and returns the base URL.
    fn mock(replies: Vec<(u16, &'static str)>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut seen = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    seen.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&seen).to_lowercase();
                    let Some(end) = text.find("\r\n\r\n") else { continue };
                    let length = text.split("content-length: ").nth(1).and_then(|s| s.split("\r\n").next()?.parse().ok()).unwrap_or(0);
                    if seen.len() >= end + 4 + length || n == 0 { break; }
                }
                write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        base
    }
    #[tokio::test]
    async fn a_finished_job_returns_its_audio() {
        let base = mock(vec![(200, r#"{"id":"j","status":"queued"}"#), (200, r#"{"id":"j","status":"done"}"#), (200, "RIFFaudio")]);
        assert_eq!(speak(&base, "ryan", "hi", "Auto", "").await.unwrap(), b"RIFFaudio");
    }
    #[tokio::test]
    async fn a_failed_job_shows_the_studios_reason() {
        let base = mock(vec![(200, r#"{"id":"j","status":"queued"}"#), (200, r#"{"id":"j","status":"error","error":"out of memory"}"#)]);
        assert_eq!(speak(&base, "ryan", "hi", "Auto", "").await.unwrap_err(), "out of memory");
    }
    #[tokio::test]
    async fn a_refusal_says_so() {
        let base = mock(vec![(403, r#"{"detail":"no"}"#)]);
        assert_eq!(speak(&base, "ryan", "hi", "Auto", "").await.unwrap_err(), "The studio refused this PC");
    }
    #[tokio::test]
    async fn nothing_listening_says_the_studio_is_off() {
        assert_eq!(health("http://127.0.0.1:1").await.unwrap_err(), "Voice studio is off");
    }
    #[tokio::test]
    async fn text_that_is_too_long_is_never_sent() {
        let error = speak("http://127.0.0.1:1", "ryan", &"a".repeat(5001), "Auto", "").await.unwrap_err();
        assert_eq!(error, "Keep it under 5000 characters");
    }
}
