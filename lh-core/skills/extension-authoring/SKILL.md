---
name: extension-authoring
description: Create, modify, and verify lh extensions.
---

# Extension Authoring for lh

Use this guide whenever creating, modifying, troubleshooting, or explaining an `lh` extension.

## Where extensions live and precedence

Extensions are directories containing `extension.toml` and a Lua entry file (typically `main.lua`).
Discovery loads the highest-precedence valid copy per extension `name` (lower-priority copies with the same name are shadowed, never double-loaded):

1. Explicit development paths (`lh -e <path>`)
2. Project overrides (`<LH_DATA_DIR>/projects/<key>/extensions-overrides/<name>/`)
3. Project installed (`<LH_DATA_DIR>/projects/<key>/extensions/<name>/`)
4. Legacy workspace read-only overrides (`<workspace>/.agents/extensions-overrides/<name>/`)
5. Legacy workspace read-only extensions (`<workspace>/.agents/extensions/<name>/`)
6. Global overrides (`<LH_DATA_DIR>/global/extensions-overrides/<name>/`)
7. Global installed (`<LH_DATA_DIR>/global/extensions/<name>/`)

`lh` never creates or writes to `<workspace>/.agents/`. Any user-authored extensions under `<workspace>/.agents/` are discovered read-only with content-hashed SHA-256 trust stored in `<LH_DATA_DIR>/projects/<key>/config.db`.

## Modifying an existing extension (copy-and-edit process)

Never edit an upstream/online-installed extension directly inside `extensions/<name>/` if it has install provenance — doing so would be overwritten by `lh ext sync`.

Instead:
- Run `lh ext copy <name>` via `bash` (add `-l` for project scope). This copies the extension into `extensions-overrides/<name>/`, which shadows the original while leaving `extensions/<name>/` untouched and cleanly syncable via `lh ext sync`.
- Pass `--as <new-name>` to `lh ext copy` if the user wants an independent fork under a new name rather than an override.
- Use `lh ext diff <name>` to compare an override against its upstream original, and `lh ext revert <name>` to drop the override and return to the synced original.

## Creating a new extension

- Run `lh ext new <name>` via `bash` (add `-l` for project scope) to scaffold `extension.toml` + `main.lua`, or write the directory and files directly with the `write` tool.
- To edit files in an existing extension, use the ordinary `read`, `edit`, and `write` tools on the extension directory path shown by `lh list` or `lh ext inspect <name>`.
- Scope note: in KVM-sandboxed builds, `<LH_DATA_DIR>` is outside the guest VM so harness state and extensions stay protected; use `lh ext` on the host to create or modify managed extensions.

## Manifest schema (`extension.toml`)

```toml
name = "my-ext"
version = "0.1.0"
description = "Short description of what the extension does"
entry = "main.lua"
primitives = ["fetch"]
kinds = ["tool"]

[[config]]
name = "endpoint"
type = "string" # string | bool | integer | float
default = "https://api.example.com"
description = "Optional custom endpoint"

[[secrets]]
name = "api_key"
hosts = ["api.example.com"] # required non-empty exact host or "*.domain" allowlist
env_var = "MY_EXT_API_KEY"  # optional override; default is LH_SECRET_<EXT>_<NAME>
description = "API key for Example service"
```

### Valid `primitives`
- `"exec"`: run one host command behind command approval
- `"fetch"`: host-mediated HTTP(S) request with per-hop egress approval, secret substitution, and oversized body spooling
- `"read-file"`, `"write-file"`: host file access behind path approval
- `"log"`: append one diagnostic line to stderr (never enters model context)
- `"time"`: read current epoch milliseconds

### Valid `kinds`
- `"tool"`: `register_tool(name, description, json_schema, handler[, options])`
- `"command"`: `register_command(name, description, handler)`
- `"hook"`: `register_hook(event_name, handler)`
- `"catalog-reader"`: `register_catalog_reader(name, handler)`

### Optional `[provider]` declaration (USER SCOPE ONLY)

Project extensions (`<LH_DATA_DIR>/projects/<key>/extensions*` and read-only `<workspace>/.agents/extensions*`) are forbidden from declaring `[provider]`.

```toml
[provider]
id = "ollama"
base_url = "http://127.0.0.1:11434/v1"
format = "chat-completions" # default: chat-completions | responses | messages | gemini
# Optional per-model family overrides, matched by exact id or prefix glob:
# [[provider.format_rules]]
# pattern = "openai/gpt-5*"
# format = "responses"
# Optional remote catalog:
# catalog_url = "https://api.example.com/v1/models"
# catalog_reader = "openai-list"

[provider.auth]
kind = "none" # none | api-key | login
# For kind = "api-key": optional header, prefix, env_var
# For kind = "login": required flow = "openai-subscription"

[provider.extra_headers]
X-Title = "lh"

[[provider.models]]
id = "qwen3:32b"
display_name = "Qwen 3 32B"
context_window = 32768
output_limit = 8192
thinking_levels = ["low", "medium", "high"]
thinking_style = "effort" # effort | budget
input_image = false
# Optional wire format override for this model:
# format = "responses"
```

## Lua 5.4 runtime and bound API

- Sandboxed Lua 5.4: only `base`, `coroutine`, `table`, `string`, `math`, `utf8`.
- `os`, `io`, `package`, `debug`, `print`, `dofile`, `loadfile`, `math.random`, `math.randomseed` are absent.
- Limits: 10 million instructions per dispatch, 8 MiB RAM cap per extension state.
- `json.decode(text)` and `json.encode(value)` are always bound. `json.decode` raises on invalid JSON, turns `null` into `nil`, and replaces an unpaired `\uD800`-`\uDFFF` escape with U+FFFD. `json.encode` writes an empty table as `[]`. Do not hand-write a JSON parser or string escaper in Lua.
- Persistent globals/closures keep in-memory state across events (`session_start` initializes, `session_end` cleans up).
- Declared primitives are bound in snake_case (`read_file`, `write_file`, `exec`, `fetch`, `log`, `time`). Undeclared primitives do not exist.
- If `[[config]]` is declared, `get_config(local_key_name)` is bound (the harness namespaces keys as `ext.<extension_name>.<key>`).
- Effects only work inside active tool handlers (hooks and catalog readers fail closed if they call effects).

### Registration calls (run once at load)
- `register_tool(name, description, schema_table, function(args) ... end[, options])`
  - Optional `options`: a role string, or a table such as `{ role = "web_search", enabled_when = { enable_search = true } }`.
  - `role`: `"general"` (default), `"web_search"` or `"web_fetch"`.
  - `enabled_when`: declared config key names with the value each must have. While any of them differs, the tool is left out of the session, the `/config` pages and Deep Research. Changing the key in `/config` applies at once; after `lh ext config` run `/reload`.
  - Return string -> completed tool output; `nil` -> empty output; table/number/bool -> JSON serialized; `error("msg")` -> failed tool result (extension stays enabled).
- `register_command(name, description, function(args) ... end)`
- `register_hook(name, function(payload) ... end)`
  - Events: `"session_start"`, `"session_end"`, `"turn_start"`, `"turn_end"`, `"before_tool_call"` (return string to deny, `nil`/`true` to allow), `"after_tool_result"`.
- `register_catalog_reader(name, function(body) ... end)`
  - Return array of `{ id, display_name, context_window, output_limit, thinking_levels, thinking_style, input_image, format }`; `format` is optional and overrides the provider default for that model.

### `exec(command)` primitive
- `exec("shell command")` runs one shell command; `exec({ program = "tool", args = { ... }, timeout_secs = 45, cwd = "..." })` runs a program directly without a shell (at most 120 seconds).
- Returns `{ exit_code, output }`. `output` is the end of the combined stdout and stderr, so do not parse it as data.
- For a program that writes its result to a file, set `output_file_extension = "json"` (or `"md"`, ...) and put `{{output_file}}` where the path belongs in `args`. The host passes a temporary path (the approval prompt shows the placeholder), returns up to 1 MiB of the file as `output_file_content` with `output_file_truncated`, and removes the file. `output_file_content` is `nil` when the program did not write the file.

### `fetch(options)` primitive
- Call with `fetch({ url = "...", method = "GET"|"POST"|..., headers = { ... }, body = "...", max_bytes = 524288, timeout_seconds = 30, max_redirects = 5 })` (or `fetch("https://...")`).
- Secret substitution: put `{{secret:NAME}}` in `url` or `headers` values. The host resolves it from `auth.db` (`ext:<extension_name>`) or env var ONLY when the target host matches the secret's `hosts` allowlist. Lua never sees raw secrets, and cross-host redirects strip sensitive headers.
- Returns `{ status, final_url, content_type, headers, body, truncated, bytes_read, output_file }` (`output_file` is present when an oversized body was streamed to disk spool).

## Deep Research web-tool JSON contracts

Tools tagged with role `"web_search"` or `"web_fetch"` are auto-discovered by `deep_research` when `deep_research.search_tools` / `deep_research.fetch_tools` are unset. Editors show their calls as searches and page visits, and see the method and address of each `fetch` request they are asked to allow.

### `"web_search"` contract
- Input schema properties: `query` (string, required), `limit` (integer, optional), `scope` (string, optional).
- Return JSON string (or Lua table) with:
  `{ results = { { url = "https://...", title = "...", snippet = "...", content = "...", published_at = "..." } }, scope = "web", exhaustive = false }`
- Only `results` is required, and each hit needs `url`, `title` and `snippet`. `scope` defaults to `"web"` and `exhaustive` to `false`.
- Put full page text, when the backend returns it with the hits, in `content`: Deep Research keeps it as evidence without fetching the page again. No other key is read.

### `"web_fetch"` contract
- Input schema properties: `url` (string, required), `max_bytes` (integer, optional).
- Return JSON string (or Lua table) with:
  `{ final_url = "https://...", text = "...", title = "...", status = 200, content_type = "text/markdown", complete = true }`
- Only `final_url` and `text` are required. `status` defaults to `200`, `content_type` to `"text/markdown"` and `complete` to `true`; report the real page status when the backend knows it, because Deep Research tries the next fetch tool when the status is not 2xx or `text` is empty.

## Mandatory verification and activation checklist

1. After creating or editing ANY extension, ALWAYS run `lh ext verify <name-or-path>` via `bash` (add `-l` for project scope).
2. `lh ext verify` parses `extension.toml`, checks entry paths and project-provider rules, and dry-loads the Lua entry in a zero-effect sandbox, reporting exact `file:line` errors and discovered registrations.
3. If verification fails, fix the issue and re-run `lh ext verify` until it succeeds.
4. Use `lh ext inspect <name>` to review scope, provenance, files, and manifest when troubleshooting an installed extension.
5. Once verified, tell the user the extension path, what was registered, any required config keys (`ext.<name>.<key>`) or secrets (`ext:<name>` / env var), and remind them to run `/reload` in the TUI (or start a new session) for changes to take effect.
