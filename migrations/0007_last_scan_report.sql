-- Result of the last scan (counts of new/changed/moved/missing files, duration) as JSON,
-- shown on the library card. NULL until the next scan.
ALTER TABLE library ADD COLUMN last_scan_report TEXT;
