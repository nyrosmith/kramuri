-- Nachtrag 01 / B: optional tags from folder names. Existing tag assignments are manual.
ALTER TABLE library ADD COLUMN folder_tags INTEGER NOT NULL DEFAULT 0;
-- Normalized folder names that never become tags (pure numbers are always skipped).
ALTER TABLE library ADD COLUMN folder_tag_ignores TEXT NOT NULL DEFAULT
    '["neu","new","downloads","download","export","exports","temp","tmp","alt","old","archiv","archive","backup","backups","misc","sonstiges","diverses","other","files","dateien"]';

ALTER TABLE design_tag ADD COLUMN source TEXT NOT NULL DEFAULT 'manual'
    CHECK (source IN ('manual', 'auto_folder'));

-- Automatic tags the user removed from a design: never assigned to it again.
CREATE TABLE design_tag_tombstone (
    design_id   INTEGER NOT NULL REFERENCES design (id) ON DELETE CASCADE,
    tag         TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (design_id, tag)
);
