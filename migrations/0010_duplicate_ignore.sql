-- Duplicates the user chose to ignore, by content hash. `designs` is the number of designs
-- that held the content when it was ignored: a copy in yet another design shows it again.
CREATE TABLE duplicate_ignore (
    hash        TEXT PRIMARY KEY,
    designs     INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);

-- Ignore patterns added by "remove copy" (exact file paths), so a scan can take them out
-- of the library's patterns again once the file is gone from disk.
CREATE TABLE duplicate_exclusion (
    library_id  INTEGER NOT NULL REFERENCES library (id) ON DELETE CASCADE,
    rel_path    TEXT NOT NULL,
    pattern     TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (library_id, rel_path)
);
