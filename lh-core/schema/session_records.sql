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
