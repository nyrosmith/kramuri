-- Custom titles: `name` is the displayed name, `default_name` the one derived from the
-- files (follows renames even while a custom title is set; the title can be reset to it).
-- NULL = not known. Filled by the data migration `default_name`.
ALTER TABLE design ADD COLUMN default_name TEXT;
