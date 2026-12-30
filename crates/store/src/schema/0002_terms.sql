-- What people have to accept before they use the server.

-- Of the server itself. The terms of Veyvox are texts of the app.
ALTER TABLE instance_settings ADD COLUMN terms_of_use TEXT;
ALTER TABLE instance_settings ADD COLUMN privacy_policy TEXT;
-- Grows with every change, so that everybody is asked again.
ALTER TABLE instance_settings ADD COLUMN terms_revision INTEGER NOT NULL DEFAULT 0;

-- The last that an account accepted.
CREATE TABLE accepted_terms (
  user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
  veyvox_version INTEGER NOT NULL,
  server_revision INTEGER NOT NULL,
  accepted_at INTEGER NOT NULL
) STRICT;
