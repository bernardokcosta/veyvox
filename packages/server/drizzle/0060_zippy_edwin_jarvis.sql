DROP INDEX `idx_dm_messages_dm_channel_id`;--> statement-breakpoint
CREATE INDEX `idx_dm_messages_channel_history` ON `dm_messages` (`dm_channel_id`,`created_at`,`id`);--> statement-breakpoint
DROP INDEX `idx_messages_channel_id`;--> statement-breakpoint
CREATE INDEX `idx_messages_channel_history` ON `messages` (`channel_id`,`created_at`,`id`);