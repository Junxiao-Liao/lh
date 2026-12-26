#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "update_install/cli_progress.rs"]
mod cli_progress;
#[path = "update_install/extension_sources.rs"]
mod extension_sources;
#[path = "update_install/install_sh.rs"]
mod install_sh;
#[cfg(unix)]
#[path = "update_install/interrupt.rs"]
mod interrupt;
#[path = "update_install/official_refresh.rs"]
mod official_refresh;
#[path = "update_install/version_update.rs"]
mod version_update;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use lh_core::api::project_state::UserStateRoots;
use lh_e2e::fixtures::{
    apply_isolated_env_std, isolated_env_pairs, isolated_env_removals, user_state_roots_for_home,
};
use lh_e2e::pty::{Pty, SpawnOptions};
use sha2::{Digest, Sha256};

pub(crate) struct UpdateFixture {
    pub(crate) base: PathBuf,
    pub(crate) home: PathBuf,
    pub(crate) bin_dir: PathBuf,
}

impl UpdateFixture {
    pub(crate) fn new(tag: &str) -> Self {
        let base = lh_e2e::unique_temp_path(&format!("lh-update-e2e-{tag}"));
        let home = base.join("home");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();
        Self {
            base,
            home,
            bin_dir,
        }
    }

    pub(crate) fn roots(&self) -> UserStateRoots {
        user_state_roots_for_home(&self.home)
    }

    pub(crate) fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(lh_e2e::lh_bin());
        command.args(args);
        apply_isolated_env_std(&mut command, &self.home);
        command
    }

    pub(crate) fn spawn_in_terminal(
        &self,
        cols: u16,
        args: &[&str],
        environment: &[(&str, &str)],
    ) -> Pty {
        let isolated = isolated_env_pairs(&self.home);
        let mut variables: Vec<(&str, &str)> = isolated
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        variables.push(("TERM", "xterm-256color"));
        variables.extend(environment);
        Pty::spawn_with_options(
            lh_e2e::lh_bin(),
            args,
            &variables,
            &self.base,
            SpawnOptions {
                cols,
                rows: 24,
                remove_envs: isolated_env_removals(),
                crash_log_path: Some(self.roots().crash_log()),
            },
        )
        .unwrap()
    }

    pub(crate) fn seed_user_state(&self) -> Vec<PathBuf> {
        let roots = self.roots();
        let config_db = roots.global_config_db();
        let auth_db = roots.auth_db();
        let sandbox_sentinel = roots.sandbox_cache_dir().join("guest-image.sentinel");
        for path in [&config_db, &auth_db, &sandbox_sentinel] {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, b"preserve-me").unwrap();
        }
        vec![config_db, auth_db, sandbox_sentinel]
    }

    pub(crate) fn assert_user_state_preserved(&self, files: &[PathBuf]) {
        for file in files {
            assert_eq!(
                fs::read(file).unwrap(),
                b"preserve-me",
                "user state file {} was altered or removed",
                file.display()
            );
        }
    }
}

impl Drop for UpdateFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[cfg(unix)]
pub(crate) fn assert_no_live_line(screen: &str) {
    let is_live_line = |line: &str| {
        line.contains('%') || line.contains(|glyph| ('\u{2800}'..='\u{28ff}').contains(&glyph))
    };
    assert!(!screen.lines().any(is_live_line), "{screen}");
}

pub(crate) fn current_asset_name() -> String {
    let variant = lh_e2e::current_variant();
    if cfg!(target_os = "linux") {
        format!("lh-{variant}-x86_64-unknown-linux-gnu.tar.gz")
    } else if cfg!(target_os = "macos") {
        format!("lh-{variant}-aarch64-apple-darwin.tar.gz")
    } else if cfg!(target_os = "windows") {
        format!("lh-{variant}-x86_64-pc-windows-msvc.zip")
    } else {
        panic!("unsupported test platform")
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in &digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn build_archive(payload: &[u8], _temp_dir: &Path) -> Vec<u8> {
    if cfg!(windows) {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer
            .start_file("lh.exe", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(payload).unwrap();
        return writer.finish().unwrap().into_inner();
    }
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        let mut header = tar::Header::new_gnu();
        header.set_size(payload.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, "lh", payload).unwrap();
        builder.finish().unwrap();
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

pub(crate) fn target_binary_name() -> &'static str {
    if cfg!(windows) { "lh.exe" } else { "lh" }
}
