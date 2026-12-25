pub(super) const UNKNOWN_EDIT_MODE: &str = "tools.edit.unknown_mode";
pub(super) const EDIT_ARGUMENTS_OBJECT: &str = "tools.edit.arguments_object";
pub(super) const EDIT_FILES_ARRAY: &str = "tools.edit.files_array";
pub(super) const EDIT_FILE_OBJECT: &str = "tools.edit.file_object";
pub(super) const EDIT_PATH_STRING: &str = "tools.edit.path_string";
pub(super) const EDIT_EDITS_ARRAY: &str = "tools.edit.edits_array";
pub(super) const EDIT_EDIT_OBJECT: &str = "tools.edit.edit_object";
pub(super) const EDIT_OLD_TEXT_STRING: &str = "tools.edit.old_text_string";
pub(super) const EDIT_NEW_TEXT_STRING: &str = "tools.edit.new_text_string";
pub(super) const EDIT_BLOCKS_STRING: &str = "tools.edit.blocks_string";
pub(super) const EDIT_DIFF_STRING: &str = "tools.edit.diff_string";
pub(super) const EDIT_INPUT_STRING: &str = "tools.edit.input_string";
pub(super) const EDIT_SKELETON_STRING: &str = "tools.edit.skeleton_string";
pub(super) const EDIT_UNKNOWN_KEY: &str = "tools.edit.unknown_key";
pub(super) const EDIT_NOT_FOUND: &str = "tools.edit.not_found";
pub(super) const EDIT_DUPLICATE: &str = "tools.edit.duplicate";
pub(super) const EDIT_OVERLAP: &str = "tools.edit.overlap";
pub(super) const EDIT_NO_CHANGE: &str = "tools.edit.no_change";
pub(super) const EDIT_MISSING_FILE: &str = "tools.edit.missing_file";
pub(super) const EDIT_STALE: &str = "tools.edit.stale";
pub(super) const EDIT_STALE_DELETED: &str = "tools.edit.stale_deleted";
pub(super) const EDIT_SPAN_RANGE: &str = "tools.edit.span_range";
pub(super) const EDIT_SPAN_RANGE_FALLBACK: &str = "tools.edit.span_range_fallback";
pub(super) const EDIT_BLOCK_PARSE: &str = "tools.edit.block_parse";
pub(super) const EDIT_BLOCK_SEARCH_EXPECTED: &str = "tools.edit.block_search_expected";
pub(super) const EDIT_BLOCK_MARKER_IN_SEARCH: &str = "tools.edit.block_marker_in_search";
pub(super) const EDIT_BLOCK_WITHOUT_SEPARATOR: &str = "tools.edit.block_without_separator";
pub(super) const EDIT_BLOCK_MARKER_IN_REPLACE: &str = "tools.edit.block_marker_in_replace";
pub(super) const EDIT_BLOCK_WITHOUT_REPLACE_MARKER: &str =
    "tools.edit.block_without_replace_marker";
pub(super) const EDIT_BLOCK_SEARCH_EMPTY: &str = "tools.edit.block_search_empty";
pub(super) const EDIT_BLOCK_NONE_FOUND: &str = "tools.edit.block_none_found";
pub(super) const EDIT_DIFF_PARSE: &str = "tools.edit.diff_parse";
pub(super) const EDIT_DIFF_CONTEXT: &str = "tools.edit.diff_context";
pub(super) const EDIT_DIFF_AMBIGUOUS: &str = "tools.edit.diff_ambiguous";
pub(super) const EDIT_DIFF_HEADER_WITHOUT_PAIR: &str = "tools.edit.diff_header_without_pair";
pub(super) const EDIT_DIFF_NEW_FILE_HEADER_EXPECTED: &str =
    "tools.edit.diff_new_file_header_expected";
pub(super) const EDIT_DIFF_HUNK_OUTSIDE_SECTION: &str = "tools.edit.diff_hunk_outside_section";
pub(super) const EDIT_DIFF_LINE_EXPECTED: &str = "tools.edit.diff_line_expected";
pub(super) const EDIT_DIFF_HEADER_OR_HUNK_EXPECTED: &str =
    "tools.edit.diff_header_or_hunk_expected";
pub(super) const EDIT_DIFF_WITHOUT_SECTIONS: &str = "tools.edit.diff_without_sections";
pub(super) const EDIT_DIFF_SECTION_WITHOUT_HUNKS: &str = "tools.edit.diff_section_without_hunks";
pub(super) const EDIT_DIFF_HUNK_HEADER_MALFORMED: &str = "tools.edit.diff_hunk_header_malformed";
pub(super) const EDIT_DIFF_HUNK_HEADER_WITHOUT_RANGE: &str =
    "tools.edit.diff_hunk_header_without_range";
pub(super) const EDIT_DIFF_HUNK_START_NOT_A_NUMBER: &str =
    "tools.edit.diff_hunk_start_not_a_number";
pub(super) const EDIT_APPLY_FAILED: &str = "tools.edit.apply_failed";
pub(super) const EDIT_APPLY_EMPTY: &str = "tools.edit.apply_empty";
pub(super) const EDIT_APPLY_MODEL_INVALID: &str = "tools.edit.apply_model_invalid";
pub(super) const EDIT_APPLY_EFFORT_INVALID: &str = "tools.edit.apply_effort_invalid";
pub(super) const HASHLINE_PARSE: &str = "tools.edit.hashline.parse";
pub(super) const HASHLINE_MISSING_TAG: &str = "tools.edit.hashline.missing_tag";
pub(super) const HASHLINE_STALE_TAG: &str = "tools.edit.hashline.stale_tag";
pub(super) const HASHLINE_UNSEEN: &str = "tools.edit.hashline.unseen";
pub(super) const HASHLINE_OVERLAP: &str = "tools.edit.hashline.overlap";
pub(super) const HASHLINE_RANGE: &str = "tools.edit.hashline.range";
pub(super) const HASHLINE_NO_SNAPSHOT: &str = "tools.edit.hashline.no_snapshot";
pub(super) const HASHLINE_NO_CHANGE: &str = "tools.edit.hashline.no_change";
pub(super) const HASHLINE_BEGIN_EXPECTED: &str = "tools.edit.hashline.begin_expected";
pub(super) const HASHLINE_SECTION_HEADER_EXPECTED: &str =
    "tools.edit.hashline.section_header_expected";
pub(super) const HASHLINE_MINUS_ROWS: &str = "tools.edit.hashline.minus_rows";
pub(super) const HASHLINE_OPERATION_OR_HEADER_EXPECTED: &str =
    "tools.edit.hashline.operation_or_header_expected";
pub(super) const HASHLINE_END_EXPECTED: &str = "tools.edit.hashline.end_expected";
pub(super) const HASHLINE_OPERATION_OUTSIDE_SECTION: &str =
    "tools.edit.hashline.operation_outside_section";
pub(super) const HASHLINE_CUT_WITH_PAYLOAD: &str = "tools.edit.hashline.cut_with_payload";
pub(super) const HASHLINE_WITHOUT_SECTIONS: &str = "tools.edit.hashline.without_sections";
pub(super) const HASHLINE_SECTION_WITHOUT_OPERATIONS: &str =
    "tools.edit.hashline.section_without_operations";
pub(super) const HASHLINE_DUPLICATE_SECTION: &str = "tools.edit.hashline.duplicate_section";
pub(super) const HASHLINE_SECTION_PATH_EMPTY: &str = "tools.edit.hashline.section_path_empty";
pub(super) const HASHLINE_ANCHOR_EXPECTED: &str = "tools.edit.hashline.anchor_expected";
pub(super) const HASHLINE_PUT_WITHOUT_COLON: &str = "tools.edit.hashline.put_without_colon";
pub(super) const HASHLINE_OPERATION_EXPECTED: &str = "tools.edit.hashline.operation_expected";
pub(super) const HASHLINE_RANGE_INVERTED: &str = "tools.edit.hashline.range_inverted";
pub(super) const HASHLINE_RANGE_TOO_LONG: &str = "tools.edit.hashline.range_too_long";
pub(super) const HASHLINE_LINE_NUMBER_EXPECTED: &str = "tools.edit.hashline.line_number_expected";
pub(super) const HASHLINE_LINE_NUMBER_TOO_LARGE: &str = "tools.edit.hashline.line_number_too_large";
