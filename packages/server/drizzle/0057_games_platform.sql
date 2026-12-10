CREATE TABLE `game_player_stats` (
	`game_id` text NOT NULL,
	`space_id` text NOT NULL,
	`user_id` text NOT NULL,
	`total_xp` integer DEFAULT 0 NOT NULL,
	`wins` integer DEFAULT 0 NOT NULL,
	`completed_rounds` integer DEFAULT 0 NOT NULL,
	PRIMARY KEY(`game_id`, `space_id`, `user_id`),
	FOREIGN KEY (`space_id`) REFERENCES `spaces`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade,
	CONSTRAINT "game_stats_nonnegative" CHECK("game_player_stats"."total_xp" >= 0 AND "game_player_stats"."wins" >= 0 AND "game_player_stats"."completed_rounds" >= "game_player_stats"."wins")
);
--> statement-breakpoint
CREATE INDEX `idx_game_stats_ranking` ON `game_player_stats` (`game_id`,`space_id`,`total_xp`,`wins`,`user_id`);--> statement-breakpoint
CREATE INDEX `idx_game_stats_user` ON `game_player_stats` (`user_id`);--> statement-breakpoint
CREATE TABLE `game_round_participants` (
	`game_id` text NOT NULL,
	`round_id` text NOT NULL,
	`user_id` text NOT NULL,
	`place` integer,
	`team` integer,
	`score` integer,
	`xp` integer NOT NULL,
	`outcome` text NOT NULL,
	PRIMARY KEY(`game_id`, `round_id`, `user_id`),
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`game_id`,`round_id`) REFERENCES `game_round_results`(`game_id`,`round_id`) ON UPDATE no action ON DELETE cascade,
	CONSTRAINT "game_participant_valid" CHECK("game_round_participants"."xp" >= 0 AND ("game_round_participants"."place" IS NULL OR "game_round_participants"."place" >= 1))
);
--> statement-breakpoint
CREATE INDEX `idx_game_participants_user` ON `game_round_participants` (`user_id`);--> statement-breakpoint
CREATE TABLE `game_round_results` (
	`game_id` text NOT NULL,
	`round_id` text NOT NULL,
	`space_id` text NOT NULL,
	`channel_id` text,
	`finished_at` integer NOT NULL,
	`scoring_version` integer NOT NULL,
	PRIMARY KEY(`game_id`, `round_id`),
	FOREIGN KEY (`space_id`) REFERENCES `spaces`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`channel_id`) REFERENCES `channels`(`id`) ON UPDATE no action ON DELETE set null
);
--> statement-breakpoint
CREATE INDEX `idx_game_results_game_space` ON `game_round_results` (`game_id`,`space_id`);--> statement-breakpoint
CREATE TABLE `installed_games` (
	`id` text PRIMARY KEY NOT NULL,
	`manifest_url` text NOT NULL,
	`name` text NOT NULL,
	`version` text NOT NULL,
	`description` text DEFAULT '' NOT NULL,
	`author` text DEFAULT '' NOT NULL,
	`license` text DEFAULT '' NOT NULL,
	`homepage` text,
	`min_players` integer DEFAULT 1 NOT NULL,
	`max_players` integer DEFAULT 16 NOT NULL,
	`icon_path` text,
	`cover_path` text,
	`capabilities_json` text DEFAULT '{}' NOT NULL,
	`bundle_sha256` text DEFAULT '' NOT NULL,
	`auto_update` integer DEFAULT 1 NOT NULL,
	`enabled_by_default` integer DEFAULT 1 NOT NULL,
	`status` text DEFAULT 'installing' NOT NULL,
	`last_error` text,
	`manifest_etag` text,
	`installed_at` integer NOT NULL,
	`updated_at` integer NOT NULL,
	`last_checked_at` integer
);
--> statement-breakpoint
CREATE UNIQUE INDEX `installed_games_manifest_url_unique` ON `installed_games` (`manifest_url`);--> statement-breakpoint
CREATE TABLE `space_enabled_games` (
	`space_id` text NOT NULL,
	`game_id` text NOT NULL,
	`enabled` integer NOT NULL,
	`updated_at` integer NOT NULL,
	PRIMARY KEY(`space_id`, `game_id`),
	FOREIGN KEY (`space_id`) REFERENCES `spaces`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`game_id`) REFERENCES `installed_games`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `idx_space_enabled_games_game` ON `space_enabled_games` (`game_id`);--> statement-breakpoint
ALTER TABLE `instance_settings` ADD `default_games_seeded` integer DEFAULT 0 NOT NULL;--> statement-breakpoint
INSERT OR IGNORE INTO `game_round_results` (`game_id`, `round_id`, `space_id`, `channel_id`, `finished_at`, `scoring_version`)
SELECT 'juno', `round_id`, `space_id`, `channel_id`, `finished_at`, `scoring_version` FROM `juno_round_results`;--> statement-breakpoint
INSERT OR IGNORE INTO `game_round_participants` (`game_id`, `round_id`, `user_id`, `place`, `team`, `score`, `xp`, `outcome`)
SELECT 'juno', `round_id`, `user_id`, `place`, `team`, `card_count`, `xp`, `outcome` FROM `juno_round_participants`;--> statement-breakpoint
INSERT OR IGNORE INTO `game_player_stats` (`game_id`, `space_id`, `user_id`, `total_xp`, `wins`, `completed_rounds`)
SELECT 'juno', `space_id`, `user_id`, `total_xp`, `wins`, `completed_rounds` FROM `juno_player_stats`;