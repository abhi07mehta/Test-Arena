//! JSON-RPC client for the Playwright sidecar process.

use crate::{
    Action, ActionOutcome, BrowserDriver, DriverError, LaunchOptions, Observation, SessionId,
};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

struct Io {
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

/// Drives browsers through the Node/Playwright sidecar in `driver/`.
pub struct SidecarDriver {
    _child: Child,
    io: Mutex<Io>,
}

impl SidecarDriver {
    /// Spawn `node <script>`; `script` is usually `driver/dist/index.js`.
    pub fn spawn(node: &str, script: &Path) -> Result<Self, DriverError> {
        let mut child = Command::new(node)
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| DriverError::Protocol("sidecar stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DriverError::Protocol("sidecar stdout unavailable".into()))?;
        Ok(Self {
            _child: child,
            io: Mutex::new(Io {
                stdin,
                stdout: BufReader::new(stdout).lines(),
                next_id: 1,
            }),
        })
    }

    /// Send one request and wait for its response. Requests are serialized;
    /// notifications (messages without an `id`) are logged and skipped.
    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, DriverError> {
        let mut io = self.io.lock().await;
        let id = io.next_id;
        io.next_id += 1;

        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let mut line =
            serde_json::to_string(&request).map_err(|e| DriverError::Protocol(e.to_string()))?;
        line.push('\n');
        io.stdin.write_all(line.as_bytes()).await?;
        io.stdin.flush().await?;

        loop {
            let Some(raw) = io.stdout.next_line().await? else {
                return Err(DriverError::Protocol("sidecar exited".into()));
            };
            let msg: Value = match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(_) => {
                    tracing::debug!(target: "sidecar", "non-JSON output: {raw}");
                    continue;
                }
            };
            if msg.get("id").and_then(Value::as_u64) != Some(id) {
                tracing::debug!(target: "sidecar", "notification: {msg}");
                continue;
            }
            if let Some(err) = msg.get("error") {
                let text = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error");
                return Err(DriverError::Remote(text.to_string()));
            }
            let result = msg.get("result").cloned().unwrap_or(Value::Null);
            return serde_json::from_value(result)
                .map_err(|e| DriverError::Protocol(e.to_string()));
        }
    }
}

#[async_trait]
impl BrowserDriver for SidecarDriver {
    async fn launch(&self, opts: LaunchOptions) -> Result<SessionId, DriverError> {
        let v: Value = self
            .call(
                "browser.launch",
                serde_json::to_value(&opts).unwrap_or_default(),
            )
            .await?;
        v.get("sessionId")
            .and_then(Value::as_str)
            .map(|s| SessionId(s.to_string()))
            .ok_or_else(|| DriverError::Protocol("missing sessionId".into()))
    }

    async fn goto(&self, session: &SessionId, url: &str) -> Result<(), DriverError> {
        let _: Value = self
            .call("page.goto", json!({ "sessionId": session.0, "url": url }))
            .await?;
        Ok(())
    }

    async fn observe(&self, session: &SessionId) -> Result<Observation, DriverError> {
        self.call(
            "page.observe",
            json!({ "sessionId": session.0, "screenshot": false }),
        )
        .await
    }

    async fn act(
        &self,
        session: &SessionId,
        action: &Action,
    ) -> Result<ActionOutcome, DriverError> {
        self.call(
            "page.act",
            json!({ "sessionId": session.0, "action": action }),
        )
        .await
    }

    async fn close(&self, session: &SessionId) -> Result<(), DriverError> {
        let _: Value = self
            .call("session.close", json!({ "sessionId": session.0 }))
            .await?;
        Ok(())
    }
}
