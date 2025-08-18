-- This file should undo anything in `up.sql`
-- migrations/{timestamp}_create_user_links_and_auth/down.sql

DROP TABLE user_auth_providers;
DROP TABLE user_device_links;
