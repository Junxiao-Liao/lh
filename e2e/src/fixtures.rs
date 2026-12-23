use std::{fs, path::PathBuf, process::Command};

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

    pub fn install_extension(&self, extension_source: &std::path::Path, remove_name: Option<&str>) {
        if let Some(name) = remove_name {
            let _ = Command::new(crate::lh_bin())
                .args(["remove", name])
                .current_dir(&self.root)
                .env("HOME", &self.home)
                .output();
        }
        let install = Command::new(crate::lh_bin())
            .args([
                "install",
                extension_source.to_str().unwrap_or_else(|| {
                    panic!(
                        "extension path is not UTF-8: {}",
                        extension_source.display()
                    )
                }),
            ])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap_or_else(|error| panic!("failed to run lh install: {error}"));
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

    pub fn install_provider(
        &self,
        extension_name: &str,
        provider_id: &str,
        base_url: &str,
        models_toml: &str,
        catalog_path: Option<&str>,
    ) {
        let catalog_url = catalog_path
            .map(|path| format!("catalog_url = \"{base_url}{path}\"\n"))
            .unwrap_or_default();
        let extension_toml = format!(
            "name = \"{extension_name}\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"{provider_id}\"\nbase_url = \"{base_url}\"\n{catalog_url}format = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n{models_toml}"
        );
        let source = self.write_extension(&format!("{extension_name}-ext"), &extension_toml, "");
        self.install_extension(&source, None);
    }

    pub async fn configure_model(&self, model: &str) {
        self.configure_key_async("model", model).await;
    }

    pub async fn configure_key_async(&self, key: &str, value: &str) {
        lh_core::api::project_state::ensure_state_tree(&self.root)
            .unwrap_or_else(|error| panic!("failed to initialize state tree: {error}"));
        let project = lh_core::bootstrap::open_project_database(&self.root);
        let user = lh_core::bootstrap::open_user_database(&self.home);
        let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
            .await
            .unwrap_or_else(|error| panic!("failed to open configuration writer: {error}"));
        writer
            .set(
                key,
                value,
                lh_core::api::config::WriteScope::Project,
                lh_core::api::storage::TimestampMs(1),
            )
            .await
            .unwrap_or_else(|error| panic!("failed to write configuration key {key}: {error}"));
    }

    pub fn configure_key(&self, key: &str, value: &str) {
        let runtime = tokio::runtime::Runtime::new()
            .unwrap_or_else(|error| panic!("failed to create fixture runtime: {error}"));
        runtime.block_on(self.configure_key_async(key, value));
    }

    pub fn configure_model_blocking(&self, model: &str) {
        self.configure_key("model", model);
    }

    pub fn suppress_official_extensions(&self) {
        let data_dir = self.home.join(".local/share/lh");
        fs::create_dir_all(&data_dir)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", data_dir.display()));
        let names = [
            "openrouter",
            "openai",
            "anthropic",
            "gemini",
            "web_fetch",
            "web_search",
        ];
        let entries = names
            .iter()
            .map(|name| format!("\"{name}\":{{\"version\":\"test\",\"content_hash\":null}}"))
            .collect::<Vec<_>>()
            .join(",");
        fs::write(
            data_dir.join(".official-extensions-seeded"),
            format!("{{\"extensions\":{{{entries}}}}}\n"),
        )
        .unwrap_or_else(|error| panic!("failed to suppress official extensions: {error}"));
    }

    pub fn project_config_value(&self, key: &str) -> Option<String> {
        let runtime = tokio::runtime::Runtime::new()
            .unwrap_or_else(|error| panic!("failed to create fixture runtime: {error}"));
        runtime.block_on(async {
            lh_core::api::project_state::ensure_state_tree(&self.root)
                .unwrap_or_else(|error| panic!("failed to initialize state tree: {error}"));
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                .await
                .unwrap_or_else(|error| panic!("failed to open configuration writer: {error}"));
            writer.configuration().resolved_text(key).map(str::to_owned)
        })
    }
}

impl Drop for TestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

pub type AcpFixture = TestFixture;
pub type CoreFixture = TestFixture;
pub type ExecFixture = TestFixture;
