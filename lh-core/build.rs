use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(error) => panic!("CARGO_MANIFEST_DIR missing: {error}"),
    };
    let skills_root = manifest_dir.join("skills");
    println!("cargo:rerun-if-changed={}", skills_root.display());

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if skills_root.is_dir() {
        let read = match fs::read_dir(&skills_root) {
            Ok(read) => read,
            Err(error) => panic!("failed to read skills directory: {error}"),
        };
        let mut subdirs: Vec<PathBuf> = read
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
            println!("cargo:rerun-if-changed={}", dir.display());
            let skill_file = dir.join("SKILL.md");
            if skill_file.is_file() {
                println!("cargo:rerun-if-changed={}", skill_file.display());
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

    let out_dir = match env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(error) => panic!("OUT_DIR missing: {error}"),
    };
    if let Err(error) = fs::write(out_dir.join("builtin_skills.rs"), generated) {
        panic!("failed to write builtin_skills.rs: {error}");
    }
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn escape_str(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
