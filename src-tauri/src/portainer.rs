use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const STATUS_PATH: &str = "/api/system/status";

/// `GET /api/system/status` が 200 を返すまで待つ。
/// 依存を増やさないよう、HTTP/1.0 を素の TCP で投げる。
pub async fn wait_ready(port: u16, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        if probe(port).await {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Portainer が {} 秒以内に応答しませんでした",
                timeout.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn probe(port: u16) -> bool {
    let attempt = async {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let req = format!("GET {STATUS_PATH} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        s.write_all(req.as_bytes()).await.ok()?;
        let mut buf = [0u8; 16];
        let n = s.read(&mut buf).await.ok()?;
        let head = std::str::from_utf8(&buf[..n]).ok()?;
        Some(head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200"))
    };
    tokio::time::timeout(Duration::from_secs(2), attempt)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// Portainer と同一オリジンのページで実行する自動ログイン用スクリプト。
/// `/api/auth` が httpOnly cookie（portainer_api_key）を発行するので、
/// 同一オリジンの fetch で cookie を受け取ってからトップへ移動する。
/// 失敗した場合もトップへ移動し、Portainer 通常のログイン画面が表示される。
pub fn login_script(password: &str) -> String {
    let body = serde_json::json!({ "Username": "admin", "Password": password }).to_string();
    let body = serde_json::to_string(&body).expect("string serialization");
    format!(
        r#"(async () => {{
  if (window.__pdLogin) return;
  window.__pdLogin = true;
  try {{
    await fetch('/api/auth', {{
      method: 'POST',
      credentials: 'same-origin',
      headers: {{ 'Content-Type': 'application/json' }},
      body: {body}
    }});
  }} catch (e) {{}}
  location.replace('/');
}})();"#
    )
}
