-- Nachtrag 01 / A: folder paths become searchable in their own column (ranked below
-- name, tags and file names). FTS tables only hold derived data; they are recreated and
-- rebuilt from the main tables on the next start.
DROP TABLE design_fts;
DROP TABLE design_trigram;

CREATE VIRTUAL TABLE design_fts USING fts5 (
    name, description, tags, filenames, folders, content,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3 4'
);

CREATE VIRTUAL TABLE design_trigram USING fts5 (
    name, filenames, folders,
    tokenize = 'trigram remove_diacritics 1'
);

INSERT INTO instance_setting (key, value) VALUES ('search_rebuild', '1')
    ON CONFLICT (key) DO UPDATE SET value = '1';
