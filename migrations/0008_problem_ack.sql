-- Acknowledged problems of files ("known, not important"). Valid only for the stored
-- reason: when the file fails differently (or is fixed and fails again), it shows again.
CREATE TABLE problem_ack (
    file_id  INTEGER NOT NULL REFERENCES file (id) ON DELETE CASCADE,
    kind     TEXT NOT NULL CHECK (kind IN ('read', 'preview')),
    reason   TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (file_id, kind)
);
