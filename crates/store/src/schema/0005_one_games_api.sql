-- Players are not connected to each other directly any more, and games ask for nothing that
-- they can do without.
ALTER TABLE users DROP COLUMN direct_connections;
ALTER TABLE installed_games DROP COLUMN optional_permissions_json;
ALTER TABLE installed_games DROP COLUMN permission_decisions_json;
