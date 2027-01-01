-- Whether newer versions are installed without anybody asking.
ALTER TABLE instance_settings ADD COLUMN auto_update INTEGER NOT NULL DEFAULT 1;
