use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let skills_root = manifest_dir.join("skills");
    let mut out = io::stdout().lock();
    writeln!(out, "cargo:rerun-if-changed=locales")?;
    writeln!(out, "cargo:rerun-if-changed={}", skills_root.display())?;

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if skills_root.is_dir() {
        let mut subdirs: Vec<PathBuf> = fs::read_dir(&skills_root)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.is_dir()
                    && !path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            })
            .collect();
        subdirs.sort();
        for dir in subdirs {
            writeln!(out, "cargo:rerun-if-changed={}", dir.display())?;
            let skill_file = dir.join("SKILL.md");
            if skill_file.is_file() {
                writeln!(out, "cargo:rerun-if-changed={}", skill_file.display())?;
                if let Some(dir_name) = dir.file_name() {
                    entries.push((dir_name.to_string_lossy().into_owned(), skill_file));
                }
            }
        }
    }

    let mut generated = String::from("pub(super) const EMBEDDED_SKILLS: &[(&str, &str)] = &[\n");
    for (dir_name, skill_file) in entries {
        let escaped_dir = escape_str(&dir_name);
        let escaped_path = escape_str(&normalize_path(&skill_file));
        generated.push_str(&format!(
            "    (\"{escaped_dir}\", include_str!(\"{escaped_path}\")),\n"
        ));
    }
    generated.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out_dir.join("builtin_skills.rs"), generated)?;
    Ok(())
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn escape_str(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
