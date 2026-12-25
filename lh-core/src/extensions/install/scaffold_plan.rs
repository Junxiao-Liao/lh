use rust_i18n::t;
use std::path::Path;

use super::{
    source::validate_extension_name,
    types::{InstallError, ScaffoldFile, ScaffoldPlan, StarterExtensionSpec},
};

pub(crate) fn plan_scaffold(
    target_directory: &Path,
    explicit_name: Option<&str>,
) -> Result<ScaffoldPlan, InstallError> {
    let raw_name = match explicit_name {
        Some(name) => name.to_owned(),
        None => target_directory
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
    };
    let name = validate_extension_name(&raw_name)?;
    let manifest = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"Example extension\"\nentry = \"main.lua\"\nprimitives = []\nkinds = [\"tool\"]\n"
    );
    let entry = format!(
        "register_tool(\n    \"{name}\",\n    \"Example tool registered by {name}\",\n    {{\n        type = \"object\",\n        properties = {{\n            message = {{ type = \"string\", description = \"Message to echo back\" }},\n        }},\n    }},\n    function(args)\n        if args and args.message then\n            return args.message\n        end\n        return \"hello from {name}\"\n    end\n)\n"
    );
    Ok(ScaffoldPlan {
        name,
        directory: target_directory.to_path_buf(),
        files: vec![
            ScaffoldFile {
                relative_path: "extension.toml",
                contents: manifest,
            },
            ScaffoldFile {
                relative_path: "main.lua",
                contents: entry,
            },
        ],
    })
}

pub(crate) fn plan_starter_scaffold(
    target_directory: &Path,
    spec: &StarterExtensionSpec,
) -> Result<ScaffoldPlan, InstallError> {
    let name = validate_extension_name(spec.name.trim())?;
    let kind = spec.kind.trim();
    if !matches!(kind, "tool" | "command" | "hook") {
        return Err(InstallError::InvalidManifest {
            path: target_directory.join("extension.toml"),
            detail: t!(
                crate::extensions::strings::SCAFFOLD_INVALID_KIND,
                kind = kind
            )
            .to_string(),
        });
    }
    let version = empty_default(spec.version.trim(), "0.1.0");
    let description = empty_default(spec.description.trim(), "Custom lh extension");
    let mut primitives = Vec::new();
    for primitive in &spec.primitives {
        let value = primitive.trim();
        if value.is_empty() {
            continue;
        }
        if !matches!(
            value,
            "exec" | "fetch" | "read-file" | "write-file" | "log" | "time"
        ) {
            return Err(InstallError::InvalidManifest {
                path: target_directory.join("extension.toml"),
                detail: t!(
                    crate::extensions::strings::SCAFFOLD_UNKNOWN_PRIMITIVE,
                    value = value
                )
                .to_string(),
            });
        }
        if !primitives.iter().any(|existing| existing == value) {
            primitives.push(value.to_owned());
        }
    }
    let primitive_text = if primitives.is_empty() {
        "[]".to_owned()
    } else {
        format!(
            "[{}]",
            primitives
                .iter()
                .map(|primitive| format!("\"{}\"", escape_toml(primitive)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let manifest = format!(
        "name = \"{}\"\nversion = \"{}\"\ndescription = \"{}\"\nentry = \"main.lua\"\nprimitives = {}\nkinds = [\"{}\"]\n",
        escape_toml(&name),
        escape_toml(version),
        escape_toml(description),
        primitive_text,
        escape_toml(kind)
    );
    let entry = starter_entry(&name, kind, description);
    Ok(ScaffoldPlan {
        name,
        directory: target_directory.to_path_buf(),
        files: vec![
            ScaffoldFile {
                relative_path: "extension.toml",
                contents: manifest,
            },
            ScaffoldFile {
                relative_path: "main.lua",
                contents: entry,
            },
        ],
    })
}

fn empty_default<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.is_empty() { default } else { value }
}

fn starter_entry(name: &str, kind: &str, description: &str) -> String {
    let name = escape_lua(name);
    let description = escape_lua(description);
    match kind {
        "command" => format!(
            "register_command(\n    \"{name}\",\n    \"{description}\",\n    function(args)\n        return \"{name} is ready; edit main.lua to implement this command\"\n    end\n)\n"
        ),
        "hook" => format!(
            "register_hook(\n    \"session-start\",\n    function(event)\n        log(\"{name} session-start hook ran\")\n        return event\n    end\n)\n"
        ),
        _ => format!(
            "register_tool(\n    \"{name}\",\n    \"{description}\",\n    {{\n        type = \"object\",\n        properties = {{\n            message = {{ type = \"string\", description = \"Message to echo back\" }},\n        }},\n    }},\n    function(args)\n        if args and args.message then\n            return args.message\n        end\n        return \"hello from {name}\"\n    end\n)\n"
        ),
    }
}

fn escape_toml(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn escape_lua(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
