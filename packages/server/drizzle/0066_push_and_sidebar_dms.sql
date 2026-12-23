CREATE TABLE `push_subscriptions` (
	`endpoint` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`p256dh` text NOT NULL,
	`auth` text NOT NULL,
	`created_at` integer NOT NULL,
	`registered_at` integer NOT NULL,
	`expires_at` integer NOT NULL,
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `idx_push_subscriptions_user_id` ON `push_subscriptions` (`user_id`);--> statement-breakpoint
CREATE TABLE `sidebar_dms` (
	`user_id` text NOT NULL,
	`dm_channel_id` text NOT NULL,
	`position` integer NOT NULL,
	PRIMARY KEY(`user_id`, `dm_channel_id`),
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`dm_channel_id`) REFERENCES `dm_channels`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `idx_sidebar_dms_dm_channel_id` ON `sidebar_dms` (`dm_channel_id`);--> statement-breakpoint
ALTER TABLE `instance_settings` ADD `push_vapid_public_key` text;--> statement-breakpoint
ALTER TABLE `instance_settings` ADD `push_vapid_private_key` text;--> statement-breakpoint
CREATE INDEX `idx_messages_channel_mentions` ON `messages` (`channel_id`,CAST(id AS INTEGER)) WHERE instr(content, '@') > 0;