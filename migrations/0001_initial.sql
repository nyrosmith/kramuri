-- Kramuri initial schema.
-- From v0.1.0 on, migrations are forward-only and must never drop user data
-- (tags, collections, favorites, metadata, manual assignments).

CREATE TABLE app_user (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

-- The MVP is single-user; user 1 always exists.
INSERT INTO app_user (id, name, created_at) VALUES (1, 'default', CAST(strftime('%s', 'now') AS INTEGER));

CREATE TABLE library (
    id               INTEGER PRIMARY KEY,
    name             TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('external', 'managed')),
    root_path        TEXT NOT NULL,
    grouping         TEXT NOT NULL DEFAULT 'stem' CHECK (grouping IN ('stem', 'folder')),
    ignore_patterns  TEXT NOT NULL DEFAULT '[]',   -- JSON array of glob patterns
    status           TEXT NOT NULL DEFAULT 'online' CHECK (status IN ('online', 'offline')),
    -- Initialization phase: registered -> inventory -> hashing -> processing -> ready
    init_phase       TEXT NOT NULL DEFAULT 'registered',
    last_scan_at     INTEGER,
    last_error       TEXT,
    created_at       INTEGER NOT NULL
);

-- Only one managed library per instance.
CREATE UNIQUE INDEX library_single_managed ON library (kind) WHERE kind = 'managed';

-- Per-subfolder override of the grouping strategy ('' = library root).
CREATE TABLE library_folder_grouping (
    library_id  INTEGER NOT NULL REFERENCES library (id) ON DELETE CASCADE,
    folder      TEXT NOT NULL,
    grouping    TEXT NOT NULL CHECK (grouping IN ('stem', 'folder')),
    PRIMARY KEY (library_id, folder)
);

CREATE TABLE design (
    id             INTEGER PRIMARY KEY,
    name           TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    source         TEXT NOT NULL DEFAULT '',
    license        TEXT NOT NULL DEFAULT '',
    cover_file_id  INTEGER,
    name_manual    INTEGER NOT NULL DEFAULT 0,   -- 1 once the user edited the name
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

CREATE TABLE file (
    id             INTEGER PRIMARY KEY,
    design_id      INTEGER NOT NULL REFERENCES design (id),
    library_id     INTEGER NOT NULL REFERENCES library (id),
    rel_path       TEXT NOT NULL,        -- '/'-separated, relative to the library root
    size           INTEGER NOT NULL,
    mtime          INTEGER NOT NULL,     -- unix seconds
    hash           TEXT,                 -- blake3 hex, NULL until hashed
    file_type      TEXT NOT NULL,
    category       TEXT NOT NULL,
    metadata       TEXT NOT NULL DEFAULT '{}',
    search_text    TEXT NOT NULL DEFAULT '',
    error          TEXT,                 -- last read/hash error; cleared when the file changes
    status         TEXT NOT NULL DEFAULT 'present' CHECK (status IN ('present', 'missing')),
    missing_since  INTEGER,
    -- 'auto': grouped by strategy; 'manual': user assignment, never touched by rescans.
    assignment     TEXT NOT NULL DEFAULT 'auto' CHECK (assignment IN ('auto', 'manual')),
    group_key      TEXT NOT NULL,
    created_at     INTEGER NOT NULL,
    UNIQUE (library_id, rel_path)
);

CREATE INDEX file_design ON file (design_id);
CREATE INDEX file_hash ON file (hash);
CREATE INDEX file_group ON file (library_id, group_key);
CREATE INDEX file_status ON file (status);

CREATE TABLE preview (
    file_id     INTEGER PRIMARY KEY REFERENCES file (id) ON DELETE CASCADE,
    status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'ready', 'failed', 'unsupported')),
    reason      TEXT,
    path        TEXT,                    -- relative to <data>/previews
    origin      TEXT CHECK (origin IN ('server', 'client')),
    updated_at  INTEGER NOT NULL
);

CREATE INDEX preview_status ON preview (status);

CREATE TABLE tag (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL UNIQUE
);

CREATE TABLE design_tag (
    design_id  INTEGER NOT NULL REFERENCES design (id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tag (id) ON DELETE CASCADE,
    PRIMARY KEY (design_id, tag_id)
);

CREATE INDEX design_tag_tag ON design_tag (tag_id);

CREATE TABLE favorite (
    user_id     INTEGER NOT NULL REFERENCES app_user (id) ON DELETE CASCADE,
    design_id   INTEGER NOT NULL REFERENCES design (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (user_id, design_id)
);

CREATE TABLE collection (
    id              INTEGER PRIMARY KEY,
    user_id         INTEGER NOT NULL REFERENCES app_user (id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    cover_design_id INTEGER REFERENCES design (id) ON DELETE SET NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE collection_item (
    collection_id  INTEGER NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    design_id      INTEGER NOT NULL REFERENCES design (id) ON DELETE CASCADE,
    position       INTEGER NOT NULL,
    added_at       INTEGER NOT NULL,
    PRIMARY KEY (collection_id, design_id)
);

CREATE INDEX collection_item_design ON collection_item (design_id);

-- Key/value settings per user (theme, custom CSS, language).
CREATE TABLE user_setting (
    user_id  INTEGER NOT NULL REFERENCES app_user (id) ON DELETE CASCADE,
    key      TEXT NOT NULL,
    value    TEXT NOT NULL,
    PRIMARY KEY (user_id, key)
);

-- Instance-wide settings (e.g. password hash).
CREATE TABLE instance_setting (
    key    TEXT PRIMARY KEY,
    value  TEXT NOT NULL
);

CREATE TABLE session (
    token_hash  TEXT PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES app_user (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL
);

-- Full-text index (maintained by the application, one row per design).
-- rowid = design id.
CREATE VIRTUAL TABLE design_fts USING fts5 (
    name, description, tags, filenames, content,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3 4'
);

-- Trigram index for substrings/compounds in names and file names. rowid = design id.
CREATE VIRTUAL TABLE design_trigram USING fts5 (
    name, filenames,
    tokenize = 'trigram remove_diacritics 1'
);
