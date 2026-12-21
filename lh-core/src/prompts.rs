pub fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = template.to_owned();
    for (key, value) in values {
        rendered = rendered.replace(&format!("{{{{{key}}}}}"), value);
    }
    rendered
}

pub fn prompt_text(file: &str) -> &str {
    file.strip_suffix('\n').unwrap_or(file)
}

pub fn section<'a>(file: &'a str, name: &str) -> &'a str {
    let header = format!("# {name}");
    let mut inside = false;
    let mut start = 0;
    let mut offset = 0;
    for line in file.split_inclusive('\n') {
        let bare = line.strip_suffix('\n').unwrap_or(line);
        if bare.starts_with("# ") {
            if inside {
                return file[start..offset].trim_matches('\n');
            }
            if bare == header {
                inside = true;
                start = offset + line.len();
            }
        }
        offset += line.len();
    }
    if inside {
        return file[start..].trim_matches('\n');
    }
    unreachable!("embedded prompt file is missing its {name} section")
}
