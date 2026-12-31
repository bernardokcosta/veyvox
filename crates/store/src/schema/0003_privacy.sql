-- What people decide about their privacy, besides being found and showing what they play.

-- Whether other players may be connected to them directly, and so learn their address.
ALTER TABLE users ADD COLUMN direct_connections INTEGER NOT NULL DEFAULT 1;
-- Whether their clients tell the server what went wrong.
ALTER TABLE users ADD COLUMN error_reports INTEGER NOT NULL DEFAULT 1;
