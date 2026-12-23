use std::fs;

use super::workspace_root;

#[test]
fn tool_definition_files_cover_registered_tools() {
    let root = workspace_root();
    let tools_dir = root.join("lh-core/prompts/tools");
    let mut files = Vec::new();
    for entry in fs::read_dir(&tools_dir).expect("readable prompts/tools directory") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|ext| ext == "toml") {
            files.push(
                path.file_stem()
                    .expect("file stem")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    files.sort();
    let expected: Vec<String> = [
        "ask",
        "bash",
        "deep_research",
        "dynamic_workflow",
        "edit",
        "mcp_call",
        "mcp_run",
        "mcp_search",
        "memory",
        "plan",
        "read",
        "skill",
        "subagent",
        "write",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(files, expected, "prompts/tools coverage drifted");

    for stem in &files {
        let content = fs::read_to_string(tools_dir.join(format!("{stem}.toml"))).expect("toml");
        let parsed: toml::Value = toml::from_str(&content).expect("valid tool definition TOML");
        let table = parsed.as_table().expect("top-level table");
        let has_description = table
            .get("description")
            .and_then(toml::Value::as_str)
            .is_some_and(|text| !text.trim().is_empty());
        let mode_descriptions = table
            .get("modes")
            .and_then(toml::Value::as_table)
            .map(|modes| {
                modes.values().all(|mode| {
                    mode.as_table()
                        .and_then(|mode| mode.get("description"))
                        .and_then(toml::Value::as_str)
                        .is_some_and(|text| !text.trim().is_empty())
                })
            })
            .unwrap_or(false);
        assert!(
            has_description || mode_descriptions,
            "{stem}.toml must carry a non-empty tool or per-mode description"
        );
    }
}
