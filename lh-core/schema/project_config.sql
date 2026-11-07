CREATE TABLE project_grant (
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
CREATE UNIQUE INDEX project_grant_natural_key ON project_grant (
    kind,
    IFNULL(program, ''),
    IFNULL(argument_prefix, ''),
    IFNULL(path_scope, ''),
    IFNULL(host, '')
);
