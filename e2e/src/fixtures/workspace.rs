use crate::failure_details::{ShownChild, ShownCommand};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use lh_core::api::project_state::{ProjectStatePaths, UserStateRoots, resolve_user_state_roots};
use serde_json::json;

use crate::{
    acp_client::AcpClient,
    pty::{Pty, SpawnOptions, wait_for},
};

pub const DEFAULT_ENABLED_OFFICIAL: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "alibaba",
    "alibaba-cn",
    "baseten",
    "cerebras",
    "chutes",
    "deepinfra",
    "deepseek",
    "fireworks-ai",
    "groq",
    "huggingface",
    "minimax",
    "minimax-cn",
    "mistral",
    "moonshotai",
    "moonshotai-cn",
    "nebius",
    "novita-ai",
    "nvidia",
    "ollama-cloud",
    "opencode",
    "sambanova",
    "siliconflow",
    "siliconflow-cn",
    "stepfun",
    "tencent-tokenhub",
    "togetherai",
    "vercel",
    "volcengine",
    "xai",
    "xiaomi",
    "zai",
    "zai-coding-plan",
    "zhipuai",
    "mcp",
    "web_fetch",
    "web_read",
    "web_search",
];

pub const OPT_IN_OFFICIAL: &[&str] = &[
    "search_tavily",
    "search_exa",
    "search_brave",
    "search_serper",
    "search_firecrawl",
    "search_linkup",
    "search_parallel",
    "search_perplexity",
    "search_you",
    "search_deepseek",
    "fetch_deepseek",
    "search_searxng",
    "search_openserp",
    "search_ddgs",
    "fetch_trafilatura",
    "fetch_scrapling",
    "fetch_crawl4ai",
    "fetch_firecrawl",
    "web_searxncrawl",
    "web_searcharvester",
];

pub const OFFICIAL_EXTENSION_NAMES: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "alibaba",
    "alibaba-cn",
    "baseten",
    "cerebras",
    "chutes",
    "deepinfra",
    "deepseek",
    "fireworks-ai",
    "groq",
    "huggingface",
    "minimax",
    "minimax-cn",
    "mistral",
    "moonshotai",
    "moonshotai-cn",
    "nebius",
    "novita-ai",
    "nvidia",
    "ollama-cloud",
    "opencode",
    "sambanova",
    "siliconflow",
    "siliconflow-cn",
    "stepfun",
    "tencent-tokenhub",
    "togetherai",
    "vercel",
    "volcengine",
    "xai",
    "xiaomi",
    "zai",
    "zai-coding-plan",
    "zhipuai",
    "mcp",
    "web_fetch",
    "web_read",
    "web_search",
    "search_tavily",
    "search_exa",
    "search_brave",
    "search_serper",
    "search_firecrawl",
    "search_linkup",
    "search_parallel",
    "search_perplexity",
    "search_you",
    "search_deepseek",
    "fetch_deepseek",
    "search_searxng",
    "search_openserp",
    "search_ddgs",
    "fetch_trafilatura",
    "fetch_scrapling",
    "fetch_crawl4ai",
    "fetch_firecrawl",
    "web_searxncrawl",
    "web_searcharvester",
];

const REMOVED_ENV_VARS: &[&str] = &[
    "LH_DATA_DIR",
    "LH_CONFIG_DIR",
    "LH_CACHE_DIR",
    "LH_STATE_DIR",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
];

pub fn user_state_roots_for_home(home: &Path) -> UserStateRoots {
    let local_app_data = home.join("AppData").join("Local");
    let roaming_app_data = home.join("AppData").join("Roaming");
    resolve_user_state_roots(home, |key| match key {
        "HOME" | "USERPROFILE" => Some(home.as_os_str().to_os_string()),
        "LOCALAPPDATA" => Some(local_app_data.as_os_str().to_os_string()),
        "APPDATA" => Some(roaming_app_data.as_os_str().to_os_string()),
        _ => None,
    })
}

pub fn isolated_env_removals() -> Vec<String> {
    REMOVED_ENV_VARS
        .iter()
        .map(|key| (*key).to_owned())
        .collect()
}

pub fn isolated_env_pairs(home: &Path) -> Vec<(&'static str, String)> {
    vec![
        ("HOME", path_utf8(home).to_owned()),
        ("USERPROFILE", path_utf8(home).to_owned()),
        (
            "LOCALAPPDATA",
            path_utf8(&home.join("AppData").join("Local")).to_owned(),
        ),
        (
            "APPDATA",
            path_utf8(&home.join("AppData").join("Roaming")).to_owned(),
        ),
    ]
}

pub fn apply_isolated_env_std(command: &mut Command, home: &Path) {
    for key in REMOVED_ENV_VARS {
        command.env_remove(key);
    }
    for (key, value) in isolated_env_pairs(home) {
        command.env(key, value);
    }
}

pub fn apply_isolated_env_tokio(command: &mut tokio::process::Command, home: &Path) {
    for key in REMOVED_ENV_VARS {
        command.env_remove(key);
    }
    for (key, value) in isolated_env_pairs(home) {
        command.env(key, value);
    }
}

pub struct TestFixture {
    pub base: PathBuf,
    pub root: PathBuf,
    pub home: PathBuf,
}

impl TestFixture {
    pub fn new(tag: &str) -> Self {
        Self::new_with_agents(tag, "# test project\n")
    }

    pub fn new_with_agents(tag: &str, agents: &str) -> Self {
        let base = crate::unique_temp_path(&format!("lh-e2e-{tag}"));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", root.display()));
        fs::create_dir_all(&home)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", home.display()));
        fs::write(root.join("AGENTS.md"), agents)
            .unwrap_or_else(|error| panic!("failed to write AGENTS.md: {error}"));
        Self { base, root, home }
    }

    pub fn roots(&self) -> UserStateRoots {
        user_state_roots_for_home(&self.home)
    }

    pub fn project_paths(&self) -> ProjectStatePaths {
        self.roots().project(&self.root)
    }

    pub fn project_paths_for(&self, workspace_root: &Path) -> ProjectStatePaths {
        self.roots().project(workspace_root)
    }

    pub fn project_config_db(&self) -> PathBuf {
        self.project_paths().config_database()
    }

    pub fn global_config_db(&self) -> PathBuf {
        self.roots().global_config_db()
    }

    pub fn auth_db(&self) -> PathBuf {
        self.roots().auth_db()
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.project_paths().sessions_directory()
    }

    pub fn session_dir(&self, id: &str) -> PathBuf {
        self.project_paths().session_directory(id)
    }

    pub fn session_output_dir(&self, id: &str) -> PathBuf {
        self.project_paths().session_output_directory(id)
    }

    pub fn deep_research_dir(&self) -> PathBuf {
        self.project_paths().deep_research_directory()
    }

    pub fn memory_dir(&self) -> PathBuf {
        self.project_paths().memory_directory()
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.roots().exports_dir()
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(crate::lh_bin());
        command.args(args).current_dir(&self.root);
        apply_isolated_env_std(&mut command, &self.home);
        command
    }

    pub fn run_lh(&self, args: &[&str]) -> Output {
        self.command(args)
            .shown_output()
            .unwrap_or_else(|error| panic!("failed to run lh {args:?}: {error}"))
    }

    pub fn run_lh_with_input(&self, args: &[&str], input: &str) -> Output {
        let send_input_and_wait = || {
            let mut child = self
                .command(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes())?;
            }
            child.shown_wait_with_output()
        };
        send_input_and_wait().unwrap_or_else(|error| panic!("failed to run lh {args:?}: {error}"))
    }

    pub fn run_exec(&self, args: &[&str]) -> Output {
        let mut command = self.command(&[]);
        command
            .arg("exec")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = command
            .shown_output()
            .unwrap_or_else(|error| panic!("failed to run lh exec {args:?}: {error}"));
        assert!(
            output.status.success(),
            "exec {args:?} failed: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    pub fn run_exec_raw(
        &self,
        args: &[&str],
        stdin_data: Option<&str>,
        envs: &[(&str, &str)],
    ) -> Output {
        let mut command = self.command(&[]);
        command.arg("exec").args(args);
        for (key, value) in envs {
            command.env(key, value);
        }
        if stdin_data.is_some() {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .unwrap_or_else(|error| panic!("failed to spawn lh exec: {error}"));
        if let Some(data) = stdin_data
            && let Some(mut stdin) = child.stdin.take()
        {
            use std::io::Write as _;
            stdin
                .write_all(data.as_bytes())
                .unwrap_or_else(|error| panic!("failed to write exec stdin: {error}"));
        }
        child
            .shown_wait_with_output()
            .unwrap_or_else(|error| panic!("failed to wait for lh exec: {error}"))
    }

    pub fn spawn_tui(&self, cols: u16, rows: u16) -> Pty {
        self.spawn_tui_with_args(&[], &[], cols, rows)
    }

    pub fn spawn_tui_with_args(
        &self,
        args: &[&str],
        extra_envs: &[(&str, &str)],
        cols: u16,
        rows: u16,
    ) -> Pty {
        let owned = isolated_env_pairs(&self.home);
        let mut envs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        envs.push(("TERM", "xterm-256color"));
        envs.extend_from_slice(extra_envs);
        Pty::spawn_with_options(
            crate::lh_bin(),
            args,
            &envs,
            &self.root,
            SpawnOptions {
                cols,
                rows,
                remove_envs: isolated_env_removals(),
                crash_log_path: Some(self.roots().crash_log()),
            },
        )
        .unwrap_or_else(|error| panic!("failed to spawn lh PTY: {error}"))
    }

    pub fn open_workspace(&self) -> Pty {
        let mut pty = self.spawn_tui(100, 32);
        wait_for(&mut pty, "Quick Start");
        pty
    }

    pub async fn spawn_acp(&self) -> AcpClient {
        AcpClient::spawn(&self.root, &self.home).await
    }

    pub fn install_extension(&self, extension_source: &Path, remove_name: Option<&str>) {
        if let Some(name) = remove_name {
            let _ = self.run_lh(&["remove", name]);
        }
        let install = self.run_lh(&["install", path_utf8(extension_source)]);
        assert!(
            install.status.success(),
            "install {} failed: {}",
            extension_source.display(),
            String::from_utf8_lossy(&install.stderr)
        );
    }

    pub fn write_extension(
        &self,
        directory_name: &str,
        extension_toml: &str,
        main_lua: &str,
    ) -> PathBuf {
        let source = self.base.join(directory_name);
        fs::create_dir_all(&source)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", source.display()));
        fs::write(source.join("extension.toml"), extension_toml)
            .unwrap_or_else(|error| panic!("failed to write extension.toml: {error}"));
        fs::write(source.join("main.lua"), main_lua)
            .unwrap_or_else(|error| panic!("failed to write main.lua: {error}"));
        source
    }

    pub fn install_mock_provider(&self, base_url: &str) {
        self.install_provider(
            "mockprov",
            "mock",
            base_url,
            "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\n[[provider.models]]\nid = \"m2\"\ncontext_window = 32768\ninput_image = false\n",
            None,
        );
    }

    pub fn install_no_auth_provider_with_model_count_and_url_thinking(
        &self,
        model_count: usize,
        base_url: &str,
        thinking: bool,
    ) {
        let thinking_lines = if thinking {
            "thinking_levels = [\"low\", \"medium\", \"high\"]\nthinking_style = \"effort\"\n"
        } else {
            ""
        };
        let models = (1..=model_count)
            .map(|index| {
                format!(
                    "[[provider.models]]\nid = \"m{index}\"\ncontext_window = 32768\ninput_image = false\n{thinking_lines}"
                )
            })
            .collect::<String>();
        self.install_provider("mockpty", "mock", base_url, &models, None);
    }

    pub fn install_mock_web_tools(&self) {
        let source = self.write_extension(
            "mock-web-ext",
            "name = \"mockweb\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
            r#"local schema = { type = "object" }
register_tool("mock_search", "Mock search", schema, function(args)
    return { scope = "web", exhaustive = false, results = {} }
end, "web_search")
register_tool("mock_fetch", "Mock fetch", schema, function(args)
    return { final_url = args.url or "", status = 200, content_type = "text/plain", complete = true, text = "" }
end, "web_fetch")
"#,
        );
        self.install_extension(&source, Some("mockweb"));
    }

    pub fn install_provider(
        &self,
        extension_name: &str,
        provider_id: &str,
        base_url: &str,
        models_toml: &str,
        catalog_path: Option<&str>,
    ) {
        let catalog_url =
            catalog_path.map_or_default(|path| format!("catalog_url = \"{base_url}{path}\"\n"));
        let extension_toml = format!(
            "name = \"{extension_name}\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"{provider_id}\"\nbase_url = \"{base_url}\"\n{catalog_url}format = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n{models_toml}"
        );
        let source = self.write_extension(&format!("{extension_name}-ext"), &extension_toml, "");
        self.install_extension(&source, Some(extension_name));
    }

    pub fn suppress_official_extensions(&self) {
        let global_dir = self.roots().global_dir();
        fs::create_dir_all(&global_dir)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", global_dir.display()));
        let version = crate::lh_version();
        let mut extensions = serde_json::Map::new();
        for name in OFFICIAL_EXTENSION_NAMES {
            extensions.insert(
                (*name).to_owned(),
                json!({
                    "version": version,
                    "content_hash": null,
                }),
            );
        }
        let state = json!({
            "synced_version": version,
            "extensions": extensions,
        });
        let state_file = self.roots().official_extensions_state_file();
        fs::write(&state_file, format!("{state}\n"))
            .unwrap_or_else(|error| panic!("failed to suppress official extensions: {error}"));
    }

    pub fn configured_mock(&self) {
        self.suppress_official_extensions();
        self.install_mock_provider("http://127.0.0.1:9");
        self.configure_model_blocking("mock/m1");
    }

    pub fn configured_mock_server(&self, base_url: &str) {
        self.suppress_official_extensions();
        self.install_mock_provider(base_url);
        self.configure_model_blocking("mock/m1");
    }
}

impl Drop for TestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn path_utf8(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("path is not UTF-8: {}", path.display()))
}
