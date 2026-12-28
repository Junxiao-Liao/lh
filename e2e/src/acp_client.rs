use std::{path::Path, process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::{
    failure_details::{follow_async, show},
    fixtures::apply_isolated_env_tokio,
};

pub struct AcpClient {
    pub child: tokio::process::Child,
    stdin: Option<tokio::process::ChildStdin>,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    next_id: u64,
    pub notifications: Vec<Value>,
}

impl AcpClient {
    pub async fn spawn(root: &Path, home: &Path) -> Self {
        Self::spawn_with_envs(root, home, &[]).await
    }

    pub async fn spawn_with_envs(root: &Path, home: &Path, envs: &[(&str, &str)]) -> Self {
        let mut command = tokio::process::Command::new(crate::lh_bin());
        command.arg("acp").current_dir(root);
        apply_isolated_env_tokio(&mut command, home);
        for (key, value) in envs {
            command.env(key, value);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        show("start", &format!("{:?}", command.as_std()));
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => panic!("failed to spawn lh acp: {error}"),
        };
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        match (stdin, stdout) {
            (Some(stdin), Some(stdout)) => Self::from_child(child, stdin, stdout),
            _ => panic!("lh acp streams were not piped"),
        }
    }

    pub fn from_child(
        mut child: tokio::process::Child,
        stdin: tokio::process::ChildStdin,
        stdout: tokio::process::ChildStdout,
    ) -> Self {
        tokio::spawn(follow_async("acp stderr".to_owned(), child.stderr.take()));
        Self {
            child,
            stdin: Some(stdin),
            lines: BufReader::new(stdout).lines(),
            next_id: 0,
            notifications: Vec::new(),
        }
    }

    pub fn close_stdin(&mut self) {
        drop(self.stdin.take());
    }

    pub async fn send_raw(&mut self, msg: &Value) {
        let line = serde_json::to_string(msg)
            .unwrap_or_else(|error| panic!("failed to serialize ACP message: {error}"));
        show("acp sent", &line);
        let Some(stdin) = self.stdin.as_mut() else {
            panic!("cannot write to closed ACP stdin");
        };
        if let Err(error) = stdin.write_all(line.as_bytes()).await {
            panic!("failed to write ACP message: {error}");
        }
        if let Err(error) = stdin.write_all(b"\n").await {
            panic!("failed to terminate ACP message: {error}");
        }
        if let Err(error) = stdin.flush().await {
            panic!("failed to flush ACP message: {error}");
        }
    }

    pub async fn send_request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.send_raw(&req).await;
        id
    }

    pub async fn begin_call(&mut self, method: &str, params: Value) -> u64 {
        self.send_request(method, params).await
    }

    pub async fn send_notification(&mut self, method: &str, params: Value) {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.send_raw(&notification).await;
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        self.send_notification(method, params).await;
    }

    pub async fn read_message(&mut self) -> Value {
        let line = match tokio::time::timeout(Duration::from_secs(45), self.lines.next_line()).await
        {
            Ok(Ok(Some(line))) => line,
            Ok(Ok(None)) => panic!("unexpected EOF on ACP stdout"),
            Ok(Err(error)) => panic!("failed to read ACP stdout: {error}"),
            Err(_) => panic!("timed out waiting for ACP output"),
        };
        show("acp received", &line);
        assert!(!line.contains('\x1b'), "ANSI leak on ACP stdout: {line}");
        serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("invalid JSON on ACP stdout {line:?}: {error}"))
    }

    pub async fn call<F>(&mut self, method: &str, params: Value, mut on_server_req: F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        let id = self.send_request(method, params).await;
        self.wait_for_id(id, &mut on_server_req).await
    }

    pub async fn wait_for_id<F>(&mut self, id: u64, on_server_req: &mut F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        loop {
            let msg = self.read_message().await;
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                return msg;
            }
            if let Some(method) = msg.get("method").and_then(Value::as_str) {
                if let Some(req_id) = msg.get("id") {
                    let result = on_server_req(method, &msg["params"]);
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": result,
                    });
                    self.send_raw(&resp).await;
                } else {
                    self.notifications.push(msg);
                }
            }
        }
    }

    pub async fn wait_response<F>(
        &mut self,
        id: u64,
        window: Duration,
        mut on_server_req: F,
    ) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        let deadline = tokio::time::Instant::now() + window;
        loop {
            let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now())
            else {
                panic!("timed out waiting for ACP response");
            };
            let line = match tokio::time::timeout(remaining, self.lines.next_line()).await {
                Ok(Ok(Some(line))) => line,
                Ok(Ok(None)) => panic!("unexpected EOF on ACP stdout"),
                Ok(Err(error)) => panic!("failed to read ACP stdout: {error}"),
                Err(_) => panic!("timed out waiting for ACP output"),
            };
            show("acp received", &line);
            let msg: Value = serde_json::from_str(&line)
                .unwrap_or_else(|error| panic!("invalid JSON on ACP stdout {line:?}: {error}"));
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                return msg;
            }
            if let Some(req_method) = msg.get("method").and_then(Value::as_str)
                && let Some(req_id) = msg.get("id")
            {
                let result = on_server_req(req_method, &msg["params"]);
                self.send_raw(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": result,
                }))
                .await;
            } else if msg.get("method").is_some() {
                self.notifications.push(msg);
            }
        }
    }

    pub async fn wait_for_update<P, F>(&mut self, mut predicate: P, mut on_server_req: F) -> Value
    where
        P: FnMut(&Value) -> bool,
        F: FnMut(&str, &Value) -> Value,
    {
        if let Some(pos) = self.notifications.iter().position(&mut predicate) {
            return self.notifications.remove(pos);
        }
        loop {
            let msg = self.read_message().await;
            if let Some(method) = msg.get("method").and_then(Value::as_str) {
                if let Some(req_id) = msg.get("id") {
                    let result = on_server_req(method, &msg["params"]);
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": result,
                    });
                    self.send_raw(&resp).await;
                } else if predicate(&msg) {
                    return msg;
                } else {
                    self.notifications.push(msg);
                }
            }
        }
    }

    pub async fn collect_notifications(&mut self, window: Duration) {
        let deadline = tokio::time::Instant::now() + window;
        while let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now()) {
            let line = match tokio::time::timeout(remaining, self.lines.next_line()).await {
                Ok(Ok(Some(line))) => line,
                Ok(Ok(None)) | Err(_) => break,
                Ok(Err(_)) => break,
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg.get("method").is_some() && msg.get("id").is_some() {
                self.send_raw(&json!({
                    "jsonrpc": "2.0",
                    "id": msg["id"].clone(),
                    "result": {},
                }))
                .await;
            } else if msg.get("method").is_some() {
                self.notifications.push(msg);
            }
        }
    }

    pub async fn initialize_v1(&mut self) -> Value {
        self.call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await
    }

    pub async fn initialize_v2(&mut self) -> Value {
        self.call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await
    }

    pub async fn new_session(&mut self, cwd: &Path) -> String {
        let response = self
            .call(
                "session/new",
                json!({ "cwd": cwd, "mcpServers": [] }),
                |_, _| json!({}),
            )
            .await;
        match response["result"]["sessionId"].as_str() {
            Some(id) => id.to_owned(),
            None => panic!("session/new did not return result.sessionId: {response}"),
        }
    }

    pub async fn close_session(&mut self, session_id: &str) {
        let response = self
            .call(
                "session/close",
                json!({ "sessionId": session_id }),
                |_, _| json!({}),
            )
            .await;
        assert!(
            response.get("error").is_none(),
            "session/close failed: {response}"
        );
    }

    pub async fn wait_v2_turn_end(&mut self) {
        self.wait_for_update(
            |update| {
                update["params"]["update"]["sessionUpdate"] == "state_update"
                    && update["params"]["update"]["state"] == "idle"
                    && update["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    }
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}
