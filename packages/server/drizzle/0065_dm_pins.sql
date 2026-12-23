CREATE TABLE `dm_pin_notices` (
	`message_id` text PRIMARY KEY NOT NULL,
	FOREIGN KEY (`message_id`) REFERENCES `dm_messages`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE TABLE `dm_pinned_messages` (
	`id` text PRIMARY KEY NOT NULL,
	`dm_channel_id` text NOT NULL,
	`message_id` text NOT NULL,
	`pinned_by_id` text,
	`created_at` integer NOT NULL,
	FOREIGN KEY (`dm_channel_id`) REFERENCES `dm_channels`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`message_id`) REFERENCES `dm_messages`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `idx_dm_pinned_messages_channel` ON `dm_pinned_messages` (`dm_channel_id`);--> statement-breakpoint
CREATE UNIQUE INDEX `idx_dm_pinned_messages_message` ON `dm_pinned_messages` (`message_id`);--> statement-breakpoint
CREATE TABLE `pin_read_states` (
	`user_id` text NOT NULL,
	`channel_id` text,
	`dm_channel_id` text,
	`seen_at` integer NOT NULL,
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`channel_id`) REFERENCES `channels`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`dm_channel_id`) REFERENCES `dm_channels`(`id`) ON UPDATE no action ON DELETE cascade,
	CONSTRAINT "pin_read_state_target" CHECK(("pin_read_states"."channel_id" IS NULL) <> ("pin_read_states"."dm_channel_id" IS NULL))
);
--> statement-breakpoint
CREATE UNIQUE INDEX `idx_pin_read_states_channel_user` ON `pin_read_states` (`channel_id`,`user_id`);--> statement-breakpoint
CREATE UNIQUE INDEX `idx_pin_read_states_dm_channel_user` ON `pin_read_states` (`dm_channel_id`,`user_id`);