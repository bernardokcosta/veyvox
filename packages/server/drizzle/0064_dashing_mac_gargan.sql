ALTER TABLE `installed_games` ADD `disabled` integer DEFAULT 0 NOT NULL;--> statement-breakpoint
ALTER TABLE `installed_games` ADD `previous_version` text;--> statement-breakpoint
ALTER TABLE `installed_games` ADD `approved_permissions_json` text;--> statement-breakpoint
ALTER TABLE `installed_games` ADD `pending_update_json` text;--> statement-breakpoint
ALTER TABLE `installed_games` ADD `signing_key` text;