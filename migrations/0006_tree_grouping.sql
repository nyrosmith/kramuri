-- Grouping "tree" (a folder with files forms one design together with its subfolders).
-- Stored as grouping = 'folder' plus this flag, since the CHECK constraints of 0001 only
-- allow 'stem'/'folder' and cannot be changed without rebuilding the tables.
ALTER TABLE library ADD COLUMN grouping_subfolders INTEGER NOT NULL DEFAULT 0;
ALTER TABLE library_folder_grouping ADD COLUMN subfolders INTEGER NOT NULL DEFAULT 0;
