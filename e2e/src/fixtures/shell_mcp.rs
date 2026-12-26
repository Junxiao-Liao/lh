use std::{fs, path::PathBuf};

use super::workspace::TestFixture;

const SHELL_SERVER: &str = r#"#!/bin/sh
log="$1"
answer() {
  printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"%s"}]}}\n' "$id" "$1"
}
echo started >> "$log"
ON_START
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"shell","version":"1.0"}}}\n' "$id"
      ;;
    *'"method":"tools/list"'*)
      echo listed >> "$log"
      tools=work
      ON_LIST
      listed=$(for tool in $tools; do printf '{"name":"%s","description":"Do some work","inputSchema":{"type":"object"}},' "$tool"; done)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[%s]}}\n' "$id" "${listed%,}"
      ;;
    *'"method":"tools/call"'*)
      echo called >> "$log"
      ON_CALL
      ;;
    *) printf '%s\n' "$line" >> "$log" ;;
  esac
done
"#;

pub struct ShellMcpServer<'a> {
    pub on_start: &'a str,
    pub on_list: &'a str,
    pub on_call: &'a str,
}

impl Default for ShellMcpServer<'_> {
    fn default() -> Self {
        Self {
            on_start: "",
            on_list: "",
            on_call: "answer done",
        }
    }
}

pub struct ShellMcpLog {
    path: PathBuf,
}

impl ShellMcpLog {
    pub fn lines(&self) -> Vec<String> {
        fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn count(&self, event: &str) -> usize {
        self.lines().iter().filter(|line| *line == event).count()
    }
}

impl TestFixture {
    pub fn add_shell_mcp_server(
        &self,
        name: &str,
        options: &[&str],
        server: &ShellMcpServer<'_>,
    ) -> ShellMcpLog {
        let script = self.base.join(format!("{name}.sh"));
        let log = ShellMcpLog {
            path: self.base.join(format!("{name}.log")),
        };
        let text = SHELL_SERVER
            .replace("ON_START", server.on_start)
            .replace("ON_LIST", server.on_list)
            .replace("ON_CALL", server.on_call);
        fs::write(&script, text)
            .unwrap_or_else(|error| panic!("failed to write {}: {error}", script.display()));
        let (script, log_path) = (script.display().to_string(), log.path.display().to_string());
        let command = ["--", "sh", script.as_str(), log_path.as_str()];
        self.add_mcp_server(name, &[options, &command].concat());
        log
    }
}
