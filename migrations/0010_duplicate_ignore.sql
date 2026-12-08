-- Duplicates the user chose to ignore, by content hash. `designs` is the number of designs
-- that held the content when it was ignored: a copy in yet another design shows it again.
CREATE TABLE duplicate_ignore (
    hash        TEXT PRIMARY KEY,
    designs     INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);
