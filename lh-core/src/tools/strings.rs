pub(super) const UNKNOWN_TOOL: &str = "tools.unknown_tool";
pub(super) const LOST_RESULT: &str = "tools.lost_result";
pub(super) const START_FAILED: &str = "tools.start_failed";

pub(super) const BINARY_TARGET: &str = "tools.files.binary_target";
pub(super) const WHOLE_FILE_UNREAD: &str = "tools.files.whole_file_unread";
pub(super) const WRITE_FAILED: &str = "tools.files.write_failed";
pub(super) const PATH_FAILED: &str = "tools.files.path_failed";
pub(super) const IS_DIRECTORY: &str = "tools.files.is_directory";
pub(super) const SPECIAL_FILE: &str = "tools.files.special_file";

pub(super) const TEXT_INSTEAD_OF_ARRAY: &str = "tools.text_instead_of_array";
pub(super) const BASH_ARGUMENTS_OBJECT: &str = "tools.bash.arguments_object";
pub(super) const BASH_COMMAND_STRING: &str = "tools.bash.command_string";
pub(super) const BASH_TIMEOUT_SECONDS: &str = "tools.bash.timeout_seconds";
pub(super) const BASH_DISPOSITION_VALUE: &str = "tools.bash.disposition_value";
pub(super) const BASH_ACTION_VALUE: &str = "tools.bash.action_value";
pub(super) const BASH_DESCRIPTION_STRING: &str = "tools.bash.description_string";
pub(super) const BASH_LIMIT_HINT: &str = "tools.bash.limit_hint";
pub(super) const BASH_TASK_ID_STRING: &str = "tools.bash.task_id_string";
pub(super) const BASH_CURSOR_NUMBER: &str = "tools.bash.cursor_number";
pub(super) const BASH_UNKNOWN_KEYS: &str = "tools.bash.unknown_keys";
pub(super) const TASK_FAILED: &str = "tools.bash.task_failed";
pub(super) const BASH_TASK_STARTED: &str = "tasks.started";
pub(super) const BASH_MONITOR_STARTED: &str = "tasks.monitor_started";
pub(super) const BASH_TASK_QUEUED: &str = "tasks.queued";
pub(super) const BASH_TASK_DETACHED: &str = "tasks.detached";
pub(super) const BASH_QUERY_EMPTY: &str = "tasks.query_empty";
pub(super) const BASH_QUERY_OPERATION: &str = "tools.bash.query_operation";
pub(super) const PWSH_MISSING_GUIDANCE: &str = "tools.bash.pwsh_missing_guidance";
#[cfg(windows)]
pub(super) const PWSH_UNSUPPORTED_VERSION: &str = "tools.bash.pwsh_unsupported_version";
#[cfg(windows)]
pub(super) const PWSH_PROBE_FAILED: &str = "tools.bash.pwsh_probe_failed";

pub(super) const PLAN_ARGUMENTS_OBJECT: &str = "tools.plan.arguments_object";
pub(super) const PLAN_ENTRIES_ARRAY: &str = "tools.plan.entries_array";
pub(super) const PLAN_ENTRY_OBJECT: &str = "tools.plan.entry_object";
pub(super) const PLAN_CONTENT_STRING: &str = "tools.plan.content_string";
pub(super) const PLAN_STATUS_VALUE: &str = "tools.plan.status_value";
pub(super) const PLAN_PRIORITY_VALUE: &str = "tools.plan.priority_value";
pub(super) const PLAN_UNKNOWN_KEY: &str = "tools.plan.unknown_key";
pub(super) const PLAN_UPDATED: &str = "tools.plan.updated";
pub(super) const PLAN_WRITE_FAILED: &str = "tools.plan.write_failed";
pub(super) const ASK_ARGUMENTS_OBJECT: &str = "tools.ask.arguments_object";
pub(super) const ASK_UNKNOWN_KEY: &str = "tools.ask.unknown_key";
pub(super) const ASK_QUESTION_STRING: &str = "tools.ask.question_string";
pub(super) const ASK_HEADER_STRING: &str = "tools.ask.header_string";
pub(super) const ASK_QUESTIONS_ARRAY: &str = "tools.ask.questions_array";
pub(super) const ASK_DUPLICATE_QUESTION: &str = "tools.ask.duplicate_question";
pub(super) const ASK_DUPLICATE_OPTION: &str = "tools.ask.duplicate_option";
pub(super) const ASK_OPTIONS_ARRAY: &str = "tools.ask.options_array";
pub(super) const ASK_OPTION_ITEM: &str = "tools.ask.option_item";
pub(super) const ASK_ALLOW_FREEFORM_BOOL: &str = "tools.ask.allow_freeform_bool";
pub(super) const ASK_ALLOW_MULTIPLE_BOOL: &str = "tools.ask.allow_multiple_bool";
pub(super) const ASK_MULTIPLE_REQUIRES_OPTIONS: &str = "tools.ask.multiple_requires_options";
pub(super) const ASK_EMPTY_SELECTION: &str = "tools.ask.empty_selection";
pub(super) const ASK_DECLINED: &str = "tools.ask.declined";
pub(super) const ASK_CANCELLED: &str = "tools.ask.cancelled";

#[cfg(windows)]
pub(super) const PWSH_UNEXPECTED_VERSION_OUTPUT: &str = "tools.bash.pwsh_unexpected_version_output";
#[cfg(windows)]
pub(super) const EXIT_STATUS: &str = "tools.bash.exit_status";
#[cfg(unix)]
pub(crate) const KIND_NAMED_PIPE: &str = "tools.files.kind_named_pipe";
#[cfg(unix)]
pub(crate) const KIND_SOCKET: &str = "tools.files.kind_socket";
#[cfg(unix)]
pub(crate) const KIND_CHARACTER_DEVICE: &str = "tools.files.kind_character_device";
#[cfg(unix)]
pub(crate) const KIND_BLOCK_DEVICE: &str = "tools.files.kind_block_device";
pub(crate) const KIND_SPECIAL_FILE: &str = "tools.files.kind_special_file";
pub(crate) const TASK_NOTIFICATION_PAYLOAD: &str = "tasks.notification_payload";
pub(crate) const ASK_NO_QUESTION_SURFACE: &str = "ask.no_question_surface";
