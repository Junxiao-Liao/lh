CREATE TABLE message_entry (
    ordinal INTEGER PRIMARY KEY CHECK (ordinal > 0),
    parent_ordinal INTEGER REFERENCES message_entry(ordinal) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('user_message', 'assistant_message', 'tool_call', 'tool_result', 'turn_boundary', 'compaction_summary')),
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    created_at_ms INTEGER NOT NULL,
    CHECK (parent_ordinal IS NULL OR parent_ordinal < ordinal)
) STRICT;

CREATE TRIGGER message_entry_no_update BEFORE UPDATE ON message_entry
BEGIN SELECT RAISE(ABORT, 'message entries are append-only'); END;
CREATE TRIGGER message_entry_no_delete BEFORE DELETE ON message_entry
BEGIN SELECT RAISE(ABORT, 'message entries are append-only'); END;

CREATE TABLE session_metadata (
    session_id TEXT PRIMARY KEY NOT NULL,
    title TEXT,
    active_leaf INTEGER REFERENCES message_entry(ordinal) ON DELETE RESTRICT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX session_metadata_singleton ON session_metadata ((1));

CREATE TABLE durable_input (
    admission_seq INTEGER PRIMARY KEY CHECK (admission_seq > 0),
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    admitted_at_ms INTEGER NOT NULL,
    delivered_to INTEGER REFERENCES message_entry(ordinal) ON DELETE RESTRICT,
    delivered_at_ms INTEGER,
    CHECK ((delivered_to IS NULL) = (delivered_at_ms IS NULL))
) STRICT;

CREATE TABLE live_context (
    context_seq INTEGER PRIMARY KEY CHECK (context_seq > 0),
    start_entry INTEGER NOT NULL REFERENCES message_entry(ordinal) ON DELETE RESTRICT,
    reason TEXT NOT NULL CHECK (reason IN ('creation', 'compaction')),
    started_at_ms INTEGER NOT NULL,
    completed_at_ms INTEGER
) STRICT;

CREATE TABLE output_file (
    output_file_id TEXT PRIMARY KEY NOT NULL,
    path TEXT NOT NULL UNIQUE CHECK (length(path) > 0),
    byte_count INTEGER NOT NULL CHECK (byte_count >= 0),
    created_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE session_grant (
    grant_id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('command', 'path', 'egress')),
    program TEXT,
    argument_prefix TEXT,
    path_scope TEXT,
    host TEXT,
    created_at_ms INTEGER NOT NULL,
    CHECK (
        (kind = 'command' AND program IS NOT NULL AND length(program) > 0
            AND argument_prefix IS NOT NULL AND path_scope IS NOT NULL
            AND length(path_scope) > 0 AND host IS NULL)
        OR (kind = 'path' AND program IS NULL AND argument_prefix IS NULL
            AND path_scope IS NOT NULL AND length(path_scope) > 0 AND host IS NULL)
        OR (kind = 'egress' AND program IS NULL AND argument_prefix IS NULL
            AND path_scope IS NULL AND host IS NOT NULL AND length(host) > 0)
    )
) STRICT;
CREATE UNIQUE INDEX session_grant_natural_key ON session_grant (
    kind,
    IFNULL(program, ''),
    IFNULL(argument_prefix, ''),
    IFNULL(path_scope, ''),
    IFNULL(host, '')
);

CREATE TABLE approval_decision (
    decision_seq INTEGER PRIMARY KEY,
    call_entry INTEGER NOT NULL REFERENCES message_entry(ordinal) ON DELETE RESTRICT,
    action_kind TEXT NOT NULL CHECK (action_kind IN ('command', 'path', 'egress')),
    resource TEXT NOT NULL CHECK (length(resource) > 0),
    verdict TEXT NOT NULL CHECK (verdict IN (
        'static_allow', 'stored_grant', 'reviewer_allow',
        'reviewer_ask', 'reviewer_deny', 'unavailable', 'malformed'
    )),
    reason TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('allowed', 'denied')),
    grant_scope TEXT CHECK (grant_scope IN ('once', 'session', 'project')),
    created_at_ms INTEGER NOT NULL,
    CHECK (grant_scope IS NULL OR outcome = 'allowed')
) STRICT;
CREATE INDEX approval_decision_call_entry ON approval_decision (call_entry);
CREATE TRIGGER approval_decision_no_update BEFORE UPDATE ON approval_decision
BEGIN SELECT RAISE(ABORT, 'approval decisions are append-only'); END;
CREATE TRIGGER approval_decision_no_delete BEFORE DELETE ON approval_decision
BEGIN SELECT RAISE(ABORT, 'approval decisions are append-only'); END;
