use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct MockOutputCommand {
    directory: PathBuf,
    pub command: String,
}

impl MockOutputCommand {
    pub fn write(directory: &Path, printed: &str, saved: Option<&str>) -> Self {
        fs::create_dir_all(directory)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", directory.display()));
        write_file(&directory.join("printed.txt"), printed);
        if let Some(saved) = saved {
            write_file(&directory.join("saved.txt"), saved);
        }
        let command = write_script(directory);
        Self {
            directory: directory.to_path_buf(),
            command,
        }
    }

    pub fn arguments(&self) -> Vec<String> {
        let path = self.directory.join("arguments.txt");
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()))
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[cfg(unix)]
fn write_script(directory: &Path) -> String {
    let script = directory.join("mock_command.sh");
    write_file(
        &script,
        r#"directory=$(dirname "$0")
printf '%s\n' "$@" > "$directory/arguments.txt"
for argument in "$@"; do
  case "$argument" in
    http*) ;;
    *.json|*.md) [ -f "$directory/saved.txt" ] && cp "$directory/saved.txt" "$argument" ;;
  esac
done
cat "$directory/printed.txt"
"#,
    );
    format!("sh {}", script.display())
}

#[cfg(windows)]
fn write_script(directory: &Path) -> String {
    let script = directory.join("mock_command.ps1");
    write_file(
        &script,
        r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
[System.IO.File]::WriteAllLines("$PSScriptRoot\arguments.txt", [string[]]$args)
$saved = "$PSScriptRoot\saved.txt"
foreach ($argument in $args) {
  if ($argument -notmatch '^http' -and $argument -match '\.(json|md)$' -and [System.IO.File]::Exists($saved)) {
    [System.IO.File]::Copy($saved, $argument, $true)
  }
}
[Console]::Out.Write([System.IO.File]::ReadAllText("$PSScriptRoot\printed.txt"))
"#,
    );
    format!(
        "powershell -NoProfile -ExecutionPolicy Bypass -File {}",
        script.display()
    )
}

fn write_file(path: &Path, content: &str) {
    fs::write(path, content)
        .unwrap_or_else(|error| panic!("failed to write {}: {error}", path.display()));
}
