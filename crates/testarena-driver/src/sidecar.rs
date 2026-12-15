//! JSON-RPC client for the Playwright sidecar process.

use crate::{
    A11yViolation, Action, ActionOutcome, BrowserDriver, DriverError, LaunchOptions, Observation,
    SessionArtifacts, SessionId,
};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{oneshot, Mutex};

type Pending = Arc<StdMutex<HashMap<u64, oneshot::Sender<Value>>>>;

/// Drives browsers through the Node/Playwright sidecar in `driver/`.
///
/// Requests are multiplexed: many can be in flight at once (one per browser
/// session running in parallel), and a reader task routes each response back
/// to its caller by JSON-RPC id.
pub struct SidecarDriver {
    _child: Child,
    stdin: Mutex<ChildStdin>,
    pending: Pending,
    next_id: AtomicU64,
}

impl SidecarDriver {
    /// Spawn `node <script>`; `script` is usually `driver/dist/index.js`.
    ///
    /// Must be called inside a tokio runtime.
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

        let pending: Pending = Arc::default();
        tokio::spawn(read_responses(stdout, pending.clone()));
        Ok(Self {
            _child: child,
            stdin: Mutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
        })
    }

    /// Send one request and wait for its response.
    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, DriverError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);

        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let mut line =
            serde_json::to_string(&request).map_err(|e| DriverError::Protocol(e.to_string()))?;
        line.push('\n');
        let written = {
            let mut stdin = self.stdin.lock().await;
            match stdin.write_all(line.as_bytes()).await {
                Ok(()) => stdin.flush().await,
                Err(e) => Err(e),
            }
        };
        if let Err(e) = written {
            lock(&self.pending).remove(&id);
            return Err(e.into());
        }

        let msg = rx
            .await
            .map_err(|_| DriverError::Protocol("sidecar exited".into()))?;
        decode_response(msg)
    }
}

fn lock(p: &Pending) -> std::sync::MutexGuard<'_, HashMap<u64, oneshot::Sender<Value>>> {
    // A poisoned map only means another caller panicked; the data is still usable.
    p.lock().unwrap_or_else(|e| e.into_inner())
}

/// Route each response line to the caller waiting on its id. When the sidecar
/// exits, dropping the pending senders wakes every caller with an error.
async fn read_responses(stdout: ChildStdout, pending: Pending) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(raw)) = lines.next_line().await {
        let msg: Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => {
                tracing::debug!(target: "sidecar", "non-JSON output: {raw}");
                continue;
            }
        };
        let waiter = msg
            .get("id")
            .and_then(Value::as_u64)
            .and_then(|id| lock(&pending).remove(&id));
        match waiter {
            Some(tx) => {
                let _ = tx.send(msg);
            }
            None => tracing::debug!(target: "sidecar", "notification: {msg}"),
        }
    }
    lock(&pending).clear();
}

/// Turn a JSON-RPC response into its result or error.
fn decode_response<T: DeserializeOwned>(msg: Value) -> Result<T, DriverError> {
    if let Some(err) = msg.get("error") {
        let text = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(DriverError::Remote(text.to_string()));
    }
    let result = msg.get("result").cloned().unwrap_or(Value::Null);
    serde_json::from_value(result).map_err(|e| DriverError::Protocol(e.to_string()))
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

    async fn observe(
        &self,
        session: &SessionId,
        screenshot: Option<&Path>,
    ) -> Result<Observation, DriverError> {
        let mut params = json!({ "sessionId": session.0, "screenshot": screenshot.is_some() });
        if let Some(path) = screenshot {
            params["screenshotPath"] = json!(path.to_string_lossy());
        }
        self.call("page.observe", params).await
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

    async fn close(
        &self,
        session: &SessionId,
        trace_path: Option<&Path>,
    ) -> Result<SessionArtifacts, DriverError> {
        let mut params = json!({ "sessionId": session.0 });
        if let Some(path) = trace_path {
            params["tracePath"] = json!(path.to_string_lossy());
        }
        self.call("session.close", params).await
    }

    async fn audit_accessibility(
        &self,
        session: &SessionId,
    ) -> Result<Vec<A11yViolation>, DriverError> {
        #[derive(serde::Deserialize)]
        struct Audit {
            violations: Vec<A11yViolation>,
        }
        let audit: Audit = self
            .call(
                "page.evaluate",
                json!({ "sessionId": session.0, "script": "axe" }),
            )
            .await?;
        Ok(audit.violations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A stand-in sidecar that answers `slow` after 1.5 s and `fast` at once,
    /// so responses come back out of order.
    const FAKE: &str = r#"
const rl = require("readline").createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const req = JSON.parse(line);
  const reply = () => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { method: req.method } }) + "\n");
  if (req.method === "fail") process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, error: { code: -32000, message: "nope" } }) + "\n");
  else if (req.method === "slow") setTimeout(reply, 1500);
  else reply();
});
"#;

    fn fake_sidecar(name: &str) -> Option<SidecarDriver> {
        if std::process::Command::new("node")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipping: node not installed");
            return None;
        }
        let path = std::env::temp_dir().join(format!(
            "testarena-fake-sidecar-{}-{name}.cjs",
            std::process::id()
        ));
        std::fs::write(&path, FAKE).unwrap();
        Some(SidecarDriver::spawn("node", &path).unwrap())
    }

    /// Fail instead of hanging if a response never arrives.
    async fn with_timeout<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(10), f)
            .await
            .expect("sidecar call timed out")
    }

    #[tokio::test]
    async fn requests_run_concurrently_and_responses_route_by_id() {
        let Some(driver) = fake_sidecar("concurrent") else {
            return;
        };
        // `slow` goes out first; if requests were serialized, `fast` could not
        // even be sent until `slow` answered, so it would finish second.
        let order = StdMutex::new(Vec::new());
        let call = |method: &'static str, delay_ms: u64| {
            let (driver, order) = (&driver, &order);
            async move {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                let v = driver.call::<Value>(method, json!({})).await.unwrap();
                order.lock().unwrap().push(method);
                v
            }
        };
        let (slow, fast) =
            with_timeout(async { tokio::join!(call("slow", 0), call("fast", 50)) }).await;
        assert_eq!(slow["method"], "slow");
        assert_eq!(fast["method"], "fast");
        assert_eq!(*order.lock().unwrap(), ["fast", "slow"]);
    }

    #[tokio::test]
    async fn remote_errors_are_returned() {
        let Some(driver) = fake_sidecar("errors") else {
            return;
        };
        let err = with_timeout(driver.call::<Value>("fail", json!({})))
            .await
            .unwrap_err();
        assert!(matches!(err, DriverError::Remote(m) if m == "nope"));
    }
}
