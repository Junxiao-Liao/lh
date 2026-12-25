pub(super) const MANIFEST_INVALID_TOML: &str = "extensions.manifest_invalid_toml";
pub(super) const MANIFEST_EMPTY_FIELD: &str = "extensions.manifest_empty_field";
pub(super) const MANIFEST_ENTRY_REQUIRED: &str = "extensions.manifest_entry_required";
pub(super) const MANIFEST_UNKNOWN_PRIMITIVE: &str = "extensions.manifest_unknown_primitive";
pub(super) const MANIFEST_UNKNOWN_KIND: &str = "extensions.manifest_unknown_kind";
pub(super) const MANIFEST_INVALID_PROVIDER: &str = "extensions.manifest_invalid_provider";
pub(super) const MANIFEST_INVALID_CONFIG_KEY: &str = "extensions.manifest_invalid_config_key";
pub(super) const MANIFEST_INVALID_SECRET: &str = "extensions.manifest_invalid_secret";

pub(super) const ENTRY_MISSING: &str = "extensions.entry_missing";
pub(super) const PROJECT_PROVIDER: &str = "extensions.project_provider";
pub(super) const TRUST_REQUIRED: &str = "extensions.trust_required";
pub(super) const TRUST_STORE: &str = "extensions.trust_store";
pub(super) const DISCOVERY_READ: &str = "extensions.discovery_read";
pub(super) const LOAD_FAILED: &str = "extensions.load_failed";
pub(super) const REGISTRATION_UNDECLARED: &str = "extensions.registration_undeclared";
pub(super) const TOOL_INVALID_JSON: &str = "extensions.tool_invalid_json";

pub(super) const INSTALL_INVALID_NAME: &str = "extensions.install.invalid_name";
pub(super) const INSTALL_INVALID_SOURCE: &str = "extensions.install.invalid_source";
pub(super) const INSTALL_TARGET_EXISTS: &str = "extensions.install.target_exists";
pub(super) const INSTALL_ALREADY_INSTALLED: &str = "extensions.install.already_installed";
pub(super) const INSTALL_SOURCE_NOT_FOUND: &str = "extensions.install.source_not_found";
pub(super) const INSTALL_NOT_A_DIRECTORY: &str = "extensions.install.not_a_directory";
pub(super) const INSTALL_SYMLINK_FORBIDDEN: &str = "extensions.install.symlink_forbidden";
pub(super) const INSTALL_INVALID_MANIFEST: &str = "extensions.install.invalid_manifest";
pub(super) const INSTALL_PROJECT_PROVIDER: &str = "extensions.install.project_provider";
pub(super) const INSTALL_ENTRY_MISSING: &str = "extensions.install.entry_missing";
pub(super) const INSTALL_ENTRY_ESCAPES: &str = "extensions.install.entry_escapes";
pub(super) const INSTALL_GIT_FAILED: &str = "extensions.install.git_failed";
pub(super) const INSTALL_INTERRUPTED: &str = "extensions.install.interrupted";
pub(super) const INSTALL_NOT_INSTALLED: &str = "extensions.install.not_installed";
pub(super) const INSTALL_OVERRIDE_EXISTS: &str = "extensions.install.override_exists";
pub(super) const INSTALL_OVERRIDE_NOT_FOUND: &str = "extensions.install.override_not_found";
pub(super) const INSTALL_NO_PROVENANCE: &str = "extensions.install.no_provenance";
pub(super) const INSTALL_EXTENSION_NOT_FOUND: &str = "extensions.install.extension_not_found";
pub(super) const INSTALL_VERIFY_FAILED: &str = "extensions.install.verify_failed";
pub(super) const INSTALL_IO: &str = "extensions.install.io";
pub(super) const INSTALL_DATABASE: &str = "extensions.install.database";
pub(super) const INSTALL_TRUST: &str = "extensions.install.trust";
pub(super) const INSTALL_OPERATION_LIST: &str = "extensions.install.operation.list";
pub(super) const INSTALL_OPERATION_RECORD: &str = "extensions.install.operation.record";
pub(super) const INSTALL_OPERATION_REMOVE: &str = "extensions.install.operation.remove";

pub(super) const EFFECT_UNDECLARED: &str = "extensions.effect_undeclared";
pub(super) const EFFECT_UNAVAILABLE: &str = "extensions.effect_unavailable";
pub(super) const EFFECT_DENIED: &str = "extensions.effect_denied";
pub(super) const EFFECT_FAILED: &str = "extensions.effect_failed";

pub(super) const RUNTIME_DISABLED: &str = "extensions.runtime_disabled";
pub(super) const RUNTIME_BUDGET: &str = "extensions.runtime_budget";
pub(super) const RUNTIME_CANCELLED: &str = "extensions.runtime_cancelled";
pub(super) const RUNTIME_MEMORY: &str = "extensions.runtime_memory";
pub(super) const RUNTIME_HANDLER: &str = "extensions.runtime_handler";
pub(super) const RUNTIME_CRASHED: &str = "extensions.runtime_crashed";

pub(super) const INSTALL_OP_CREATE_EXTENSIONS_DIRECTORY: &str =
    "extensions.install.operation.create_extensions_directory";
pub(super) const INSTALL_OP_INSTALL_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.install_extension_directory";
pub(super) const INSTALL_OP_CHECK_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.check_extension_directory";
pub(super) const INSTALL_OP_REMOVE_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.remove_extension_directory";
pub(super) const INSTALL_OP_CREATE_TARGET_EXTENSIONS_DIRECTORY: &str =
    "extensions.install.operation.create_target_extensions_directory";
pub(super) const INSTALL_OP_CREATE_COPIED_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.create_copied_extension_directory";
pub(super) const INSTALL_OP_READ_DIFF_DIRECTORY: &str =
    "extensions.install.operation.read_diff_directory";
pub(super) const INSTALL_OP_INSPECT_DIFF_FILE: &str =
    "extensions.install.operation.inspect_diff_file";
pub(super) const INSTALL_OP_READ_DIFF_FILE: &str = "extensions.install.operation.read_diff_file";
pub(super) const INSTALL_OP_CREATE_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.create_extension_directory";
pub(super) const INSTALL_OP_WRITE_SCAFFOLD_FILE: &str =
    "extensions.install.operation.write_scaffold_file";
pub(super) const INSTALL_OP_UPDATE_MANIFEST_NAME: &str =
    "extensions.install.operation.update_manifest_name";
pub(super) const INSTALL_OP_CREATE_STAGING_DIRECTORY: &str =
    "extensions.install.operation.create_staging_directory";
pub(super) const INSTALL_OP_READ_SOURCE_DIRECTORY: &str =
    "extensions.install.operation.read_source_directory";
pub(super) const INSTALL_OP_READ_SOURCE_ENTRY: &str =
    "extensions.install.operation.read_source_entry";
pub(super) const INSTALL_OP_INSPECT_SOURCE_ENTRY: &str =
    "extensions.install.operation.inspect_source_entry";
pub(super) const INSTALL_OP_COPY_EXTENSION_FILE: &str =
    "extensions.install.operation.copy_extension_file";
pub(super) const INSTALL_OP_STAGE_LOCAL_SOURCE: &str =
    "extensions.install.operation.stage_local_source";
pub(super) const INSTALL_OP_REMOVE_GIT_METADATA: &str =
    "extensions.install.operation.remove_git_metadata";
pub(super) const INSTALL_OP_BACKUP_BEFORE_SYNC: &str =
    "extensions.install.operation.backup_before_sync";
pub(super) const INSTALL_OP_SWAP_SYNCED_DIRECTORY: &str =
    "extensions.install.operation.swap_synced_directory";
pub(super) const INSTALL_OP_REMOVE_OVERRIDE_DIRECTORY: &str =
    "extensions.install.operation.remove_override_directory";
pub(super) const INSTALL_OP_READ_VERIFY_ENTRY: &str =
    "extensions.install.operation.read_verify_entry";
pub(super) const INSTALL_OP_VERIFY_EXTENSION_DIRECTORY: &str =
    "extensions.install.operation.verify_extension_directory";
pub(super) const INSTALL_DIFF_BINARY: &str = "extensions.install.diff_binary";
pub(super) const LAYER_USER: &str = "extensions.layer_user";
pub(super) const LAYER_USER_OVERRIDE: &str = "extensions.layer_user_override";
pub(super) const LAYER_PROJECT: &str = "extensions.layer_project";
pub(super) const LAYER_PROJECT_OVERRIDE: &str = "extensions.layer_project_override";
pub(super) const LAYER_EXPLICIT: &str = "extensions.layer_explicit";
pub(super) const CONFIG_INVALID_STRING: &str = "extensions.config_invalid_string";
pub(super) const CONFIG_INVALID_BOOL: &str = "extensions.config_invalid_bool";
pub(super) const CONFIG_INVALID_INTEGER: &str = "extensions.config_invalid_integer";
pub(super) const CONFIG_INVALID_FLOAT: &str = "extensions.config_invalid_float";
pub(super) const CONFIG_INVALID_URL: &str = "extensions.config_invalid_url";
pub(super) const CONFIG_INVALID_COMMAND: &str = "extensions.config_invalid_command";
pub(super) const CONFIG_INVALID_ENUM: &str = "extensions.config_invalid_enum";
pub(super) const CONFIG_REQUIRED_MISSING: &str = "extensions.config_required_missing";
pub(super) const CONFIG_INTEGER_BELOW_MIN: &str = "extensions.config_integer_below_min";
pub(super) const CONFIG_INTEGER_ABOVE_MAX: &str = "extensions.config_integer_above_max";
pub(super) const SECRET_REQUIRED_MISSING: &str = "extensions.secret_required_missing";
pub(super) const STATE_READ: &str = "extensions.state_read";
pub(super) const STATE_WRITE: &str = "extensions.state_write";
pub(super) const STATE_DELETE: &str = "extensions.state_delete";
pub(super) const VALIDATION_ENUM_OPTIONS_REQUIRED: &str =
    "extensions.validation_enum_options_required";
pub(super) const VALIDATION_ENUM_OPTION_EMPTY: &str = "extensions.validation_enum_option_empty";
pub(super) const VALIDATION_INTEGER_RANGE_INVALID: &str =
    "extensions.validation_integer_range_invalid";
pub(super) const EFFECT_DISPATCH_CLOSED: &str = "extensions.effect_dispatch_closed";
pub(super) const UNKNOWN_HOOK: &str = "extensions.unknown_hook";
pub(super) const REGISTER_TOOL_ROLE_TYPE: &str = "extensions.register_tool_role_type";
pub(super) const UNKNOWN_TOOL_ROLE: &str = "extensions.unknown_tool_role";
pub(super) const REGISTER_TOOL_ENABLED_WHEN_TYPE: &str =
    "extensions.register_tool_enabled_when_type";
pub(super) const REGISTER_TOOL_ENABLED_WHEN_KEY: &str = "extensions.register_tool_enabled_when_key";
pub(super) const UNKNOWN_EVENT: &str = "extensions.unknown_event";
pub(super) const NO_HANDLER: &str = "extensions.no_handler";
pub(super) const SCAFFOLD_DESCRIPTION: &str = "extensions.scaffold_description";
pub(super) const SCAFFOLD_INVALID_KIND: &str = "extensions.scaffold_invalid_kind";
pub(super) const SCAFFOLD_UNKNOWN_PRIMITIVE: &str = "extensions.scaffold_unknown_primitive";
pub(super) const VALIDATION_ID_EMPTY: &str = "extensions.validation_id_empty";
pub(super) const VALIDATION_BASE_URL_EMPTY: &str = "extensions.validation_base_url_empty";
pub(super) const VALIDATION_FORMAT_EMPTY: &str = "extensions.validation_format_empty";
pub(super) const VALIDATION_CATALOG_URL_EMPTY: &str = "extensions.validation_catalog_url_empty";
pub(super) const VALIDATION_CATALOG_READER_EMPTY: &str =
    "extensions.validation_catalog_reader_empty";
pub(super) const VALIDATION_AUTH_REQUIRED: &str = "extensions.validation_auth_required";
pub(super) const VALIDATION_AUTH_HEADER_EMPTY: &str = "extensions.validation_auth_header_empty";
pub(super) const VALIDATION_AUTH_ENV_VAR_EMPTY: &str = "extensions.validation_auth_env_var_empty";
pub(super) const VALIDATION_LOGIN_FLOW_EMPTY: &str = "extensions.validation_login_flow_empty";
pub(super) const VALIDATION_UNKNOWN_AUTH_KIND: &str = "extensions.validation_unknown_auth_kind";
pub(super) const VALIDATION_EXTRA_HEADER_NAME_EMPTY: &str =
    "extensions.validation_extra_header_name_empty";
pub(super) const VALIDATION_UNKNOWN_FORMAT: &str = "extensions.validation_unknown_format";
pub(super) const VALIDATION_MODEL_ID_EMPTY: &str = "extensions.validation_model_id_empty";
pub(super) const VALIDATION_UNKNOWN_THINKING_STYLE: &str =
    "extensions.validation_unknown_thinking_style";
pub(super) const VALIDATION_FORMAT_PATTERN_EMPTY: &str =
    "extensions.validation_format_pattern_empty";
pub(super) const VALIDATION_NAME_CHARSET: &str = "extensions.validation_name_charset";
pub(super) const VALIDATION_UNSUPPORTED_CONFIG_TYPE: &str =
    "extensions.validation_unsupported_config_type";
pub(super) const VALIDATION_SECRET_NAME_CHARSET: &str = "extensions.validation_secret_name_charset";
pub(super) const VALIDATION_SECRET_ENV_VAR_EMPTY: &str =
    "extensions.validation_secret_env_var_empty";
pub(super) const VALIDATION_SECRET_HOSTS_REQUIRED: &str =
    "extensions.validation_secret_hosts_required";
pub(super) const VALIDATION_SECRET_INVALID_HOST: &str = "extensions.validation_secret_invalid_host";
pub(super) const CATALOG_READER_PRIMITIVE_FORBIDDEN: &str =
    "extensions.catalog_reader_primitive_forbidden";
pub(super) const CATALOG_READER_RETURN_TYPE: &str = "extensions.catalog_reader_return_type";
pub(super) const EFFECT_GET_CONFIG_TYPE: &str = "extensions.effect_get_config_type";
pub(super) const EFFECT_UNDECLARED_CONFIG_KEY: &str = "extensions.effect_undeclared_config_key";
pub(super) const EFFECT_EXEC_TYPE: &str = "extensions.effect_exec_type";
pub(super) const EFFECT_EXEC_OUTPUT_FILE: &str = "extensions.effect_exec_output_file";
pub(super) const EFFECT_WRITE_FILE_CONTENT: &str = "extensions.effect_write_file_content";
pub(super) const EFFECT_WRITE_FILE_STALE: &str = "extensions.effect_write_file_stale";
pub(super) const EFFECT_LOG_MESSAGE: &str = "extensions.effect_log_message";
pub(super) const EFFECT_PATH_REQUIRED: &str = "extensions.effect_path_required";
pub(super) const FETCH_URL_REQUIRED: &str = "extensions.fetch_url_required";
pub(super) const FETCH_INTERRUPTED: &str = "extensions.fetch_interrupted";
pub(super) const FETCH_DENIED: &str = "extensions.fetch_denied";
pub(super) const FETCH_MAX_REDIRECTS: &str = "extensions.fetch_max_redirects";
pub(super) const FETCH_UNSUPPORTED_METHOD: &str = "extensions.fetch_unsupported_method";
pub(super) const FETCH_TRANSPORT_ERROR: &str = "extensions.fetch_transport_error";
pub(super) const FETCH_READ_ERROR: &str = "extensions.fetch_read_error";
pub(super) const FETCH_SPOOL_WRITE_ERROR: &str = "extensions.fetch_spool_write_error";
pub(super) const FETCH_SPOOL_CREATE_ERROR: &str = "extensions.fetch_spool_create_error";
pub(super) const FETCH_HEADER_TYPE: &str = "extensions.fetch_header_type";
pub(super) const FETCH_SCHEME_MISSING: &str = "extensions.fetch_scheme_missing";
pub(super) const FETCH_SCHEME_UNSUPPORTED: &str = "extensions.fetch_scheme_unsupported";
pub(super) const FETCH_INVALID_IPV6: &str = "extensions.fetch_invalid_ipv6";
pub(super) const FETCH_HOST_MISSING: &str = "extensions.fetch_host_missing";
pub(super) const FETCH_INVALID_BASE_URL: &str = "extensions.fetch_invalid_base_url";
pub(super) const SECRET_UNDECLARED: &str = "extensions.secret_undeclared";
pub(super) const SECRET_HOST_DENIED: &str = "extensions.secret_host_denied";
pub(super) const SECRET_NOT_CONFIGURED: &str = "extensions.secret_not_configured";
pub(super) const SECRET_UNCLOSED_PLACEHOLDER: &str = "extensions.secret_unclosed_placeholder";
pub(super) const CATALOG_ENTRY_NO_ID: &str = "extensions.catalog_entry_no_id";
pub(super) const TRUST_SUBJECT: &str = "extensions.trust_subject";
pub(super) const TRUST_ADDS: &str = "extensions.trust_adds";
pub(super) const TRUST_USES: &str = "extensions.trust_uses";
