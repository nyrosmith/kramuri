-- API tokens for external tools (`/api/v1`). Only the blake3 hash of a token is stored.
CREATE TABLE api_token (
    id            INTEGER PRIMARY KEY,
    name          TEXT NOT NULL,
    token_hash    TEXT NOT NULL UNIQUE,
    created_at    INTEGER NOT NULL,
    last_used_at  INTEGER
);

-- Link between a design and the project of an external tool, so sending the same
-- project again updates the design instead of creating a new one.
CREATE TABLE design_source (
    design_id    INTEGER NOT NULL REFERENCES design (id) ON DELETE CASCADE,
    app          TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (app, external_id)
);

CREATE INDEX design_source_design ON design_source (design_id);

-- Files that belong to an import (replaced on the next import of the same project).
-- Files added by the user to such a design are not listed and stay.
CREATE TABLE import_file (
    file_id      INTEGER PRIMARY KEY REFERENCES file (id) ON DELETE CASCADE,
    app          TEXT NOT NULL,
    external_id  TEXT NOT NULL
);
