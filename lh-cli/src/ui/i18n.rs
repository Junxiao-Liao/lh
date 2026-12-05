use rust_i18n::t;

pub fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub fn tr_replace(key: &str, replacements: &[(&str, &str)]) -> String {
    let mut text = tr(key);
    for (needle, value) in replacements {
        text = text.replace(needle, value);
    }
    text
}
