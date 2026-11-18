use rust_i18n::t;
use serde_json::Value;

use super::{
    exact::Replacement,
    mode::EditMode,
    strings::{
        EDIT_ARGUMENTS_OBJECT, EDIT_BLOCKS_STRING, EDIT_DIFF_STRING, EDIT_EDIT_OBJECT,
        EDIT_EDITS_ARRAY, EDIT_FILE_OBJECT, EDIT_FILES_ARRAY, EDIT_INPUT_STRING,
        EDIT_NEW_TEXT_STRING, EDIT_OLD_TEXT_STRING, EDIT_PATH_STRING, EDIT_SKELETON_STRING,
        EDIT_UNKNOWN_KEY,
    },
};

pub struct FileEdits {
    pub path: String,
    pub edits: Vec<Replacement>,
}

pub struct FileBlocks {
    pub path: String,
    pub blocks: String,
}

pub struct FileSkeleton {
    pub path: String,
    pub skeleton: String,
}

pub enum EditArguments {
    Exact(Vec<FileEdits>),
    SearchReplace(Vec<FileBlocks>),
    Patch(String),
    Hashline(String),
    Lazy(Vec<FileSkeleton>),
}

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    FilesArray,
    FileObject,
    PathString,
    EditsArray,
    EditObject,
    OldTextString,
    NewTextString,
    BlocksString,
    DiffString,
    InputString,
    SkeletonString,
    UnknownKey(String),
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(EDIT_ARGUMENTS_OBJECT),
            Self::FilesArray => t!(EDIT_FILES_ARRAY),
            Self::FileObject => t!(EDIT_FILE_OBJECT),
            Self::PathString => t!(EDIT_PATH_STRING),
            Self::EditsArray => t!(EDIT_EDITS_ARRAY),
            Self::EditObject => t!(EDIT_EDIT_OBJECT),
            Self::OldTextString => t!(EDIT_OLD_TEXT_STRING),
            Self::NewTextString => t!(EDIT_NEW_TEXT_STRING),
            Self::BlocksString => t!(EDIT_BLOCKS_STRING),
            Self::DiffString => t!(EDIT_DIFF_STRING),
            Self::InputString => t!(EDIT_INPUT_STRING),
            Self::SkeletonString => t!(EDIT_SKELETON_STRING),
            Self::UnknownKey(key) => t!(EDIT_UNKNOWN_KEY, key = key.as_str()),
        }
        .to_string()
    }
}

pub fn parse_arguments(mode: EditMode, arguments: &str) -> Result<EditArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    match mode {
        EditMode::Exact => {
            let files = file_entries(&object)?;
            let mut parsed = Vec::new();
            for entry in files {
                let Value::Object(entry) = entry else {
                    return Err(ArgumentError::FileObject);
                };
                let path = path_of(entry)?;
                reject_unknown(entry, &["path", "edits"])?;
                let edits = entry
                    .get("edits")
                    .and_then(Value::as_array)
                    .filter(|edits| !edits.is_empty())
                    .ok_or(ArgumentError::EditsArray)?;
                let mut replacements = Vec::new();
                for edit in edits {
                    let Value::Object(edit) = edit else {
                        return Err(ArgumentError::EditObject);
                    };
                    reject_unknown(edit, &["old_text", "new_text"])?;
                    let old_text = edit
                        .get("old_text")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .ok_or(ArgumentError::OldTextString)?;
                    let new_text = edit
                        .get("new_text")
                        .and_then(Value::as_str)
                        .ok_or(ArgumentError::NewTextString)?;
                    replacements.push(Replacement {
                        old_text: old_text.to_owned(),
                        new_text: new_text.to_owned(),
                    });
                }
                parsed.push(FileEdits {
                    path,
                    edits: replacements,
                });
            }
            Ok(EditArguments::Exact(parsed))
        }
        EditMode::SearchReplace => {
            let files = file_entries(&object)?;
            let mut parsed = Vec::new();
            for entry in files {
                let Value::Object(entry) = entry else {
                    return Err(ArgumentError::FileObject);
                };
                let path = path_of(entry)?;
                reject_unknown(entry, &["path", "blocks"])?;
                let blocks = entry
                    .get("blocks")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .ok_or(ArgumentError::BlocksString)?;
                parsed.push(FileBlocks {
                    path,
                    blocks: blocks.to_owned(),
                });
            }
            Ok(EditArguments::SearchReplace(parsed))
        }
        EditMode::Patch => {
            reject_unknown(&object, &["diff"])?;
            let diff = object
                .get("diff")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .ok_or(ArgumentError::DiffString)?;
            Ok(EditArguments::Patch(diff.to_owned()))
        }
        EditMode::Hashline => {
            reject_unknown(&object, &["input"])?;
            let input = object
                .get("input")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .ok_or(ArgumentError::InputString)?;
            Ok(EditArguments::Hashline(input.to_owned()))
        }
        EditMode::Lazy => {
            let files = file_entries(&object)?;
            let mut parsed = Vec::new();
            for entry in files {
                let Value::Object(entry) = entry else {
                    return Err(ArgumentError::FileObject);
                };
                let path = path_of(entry)?;
                reject_unknown(entry, &["path", "skeleton"])?;
                let skeleton = entry
                    .get("skeleton")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .ok_or(ArgumentError::SkeletonString)?;
                parsed.push(FileSkeleton {
                    path,
                    skeleton: skeleton.to_owned(),
                });
            }
            Ok(EditArguments::Lazy(parsed))
        }
    }
}

fn file_entries(object: &serde_json::Map<String, Value>) -> Result<&Vec<Value>, ArgumentError> {
    reject_unknown(object, &["files"])?;
    object
        .get("files")
        .and_then(Value::as_array)
        .filter(|files| !files.is_empty())
        .ok_or(ArgumentError::FilesArray)
}

fn path_of(entry: &serde_json::Map<String, Value>) -> Result<String, ArgumentError> {
    entry
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .ok_or(ArgumentError::PathString)
}

fn reject_unknown(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), ArgumentError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(ArgumentError::UnknownKey(key.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn exact_arguments_parse_files_and_replacements() {
        let arguments = parse_arguments(
            EditMode::Exact,
            r#"{"files":[{"path":"a","edits":[{"old_text":"x","new_text":"y"}]}]}"#,
        )
        .unwrap();
        let EditArguments::Exact(files) = arguments else {
            panic!("expected exact arguments");
        };
        assert_eq!(files[0].path, "a");
        assert_eq!(files[0].edits[0].old_text, "x");
    }

    #[test]
    fn each_mode_takes_its_own_payload() {
        assert!(matches!(
            parse_arguments(EditMode::Patch, r#"{"diff":"--- f\n+++ f\n"}"#).unwrap(),
            EditArguments::Patch(_)
        ));
        assert!(matches!(
            parse_arguments(EditMode::Hashline, r#"{"input":"*** Begin Patch"}"#).unwrap(),
            EditArguments::Hashline(_)
        ));
        assert!(matches!(
            parse_arguments(
                EditMode::SearchReplace,
                r#"{"files":[{"path":"a","blocks":"<<<<<<< SEARCH"}]}"#
            )
            .unwrap(),
            EditArguments::SearchReplace(_)
        ));
        assert!(matches!(
            parse_arguments(
                EditMode::Lazy,
                r#"{"files":[{"path":"a","skeleton":"// ... existing code ..."}]}"#
            )
            .unwrap(),
            EditArguments::Lazy(_)
        ));
    }

    #[test]
    fn invalid_shapes_and_unknown_keys_are_refused() {
        assert!(parse_arguments(EditMode::Exact, "not json").is_err());
        assert!(parse_arguments(EditMode::Exact, "{}").is_err());
        assert!(parse_arguments(EditMode::Exact, r#"{"files":[]}"#).is_err());
        assert!(parse_arguments(EditMode::Exact, r#"{"files":[{"path":"a"}]}"#).is_err());
        assert!(
            parse_arguments(
                EditMode::Exact,
                r#"{"files":[{"path":"a","edits":[{"old_text":"","new_text":"y"}]}]}"#
            )
            .is_err()
        );
        assert!(parse_arguments(EditMode::Patch, r#"{"diff":"x","extra":1}"#).is_err());
        assert!(
            parse_arguments(
                EditMode::Exact,
                r#"{"files":[{"path":"a","edits":[],"extra":1}]}"#
            )
            .is_err()
        );
    }
}
