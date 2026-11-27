use std::path::Path;

use super::{
    source::validate_extension_name,
    types::{InstallError, ScaffoldFile, ScaffoldPlan},
};

pub fn plan_scaffold(
    target_directory: &Path,
    explicit_name: Option<&str>,
) -> Result<ScaffoldPlan, InstallError> {
    let raw_name = match explicit_name {
        Some(name) => name.to_owned(),
        None => target_directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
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
