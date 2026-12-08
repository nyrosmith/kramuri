-- Nachtrag 01 / C3: automatic design names follow renames of their name-giving file or
-- folder. Filled by the data migration `name_is_auto` (needs the grouping rules): true
-- when the current name equals the name derived from one of the design's files.
ALTER TABLE design ADD COLUMN name_is_auto INTEGER NOT NULL DEFAULT 0;
