-- Add user_timezone column to agent_jobs so background/routine jobs retain
-- the originating session's timezone context (issue #661).
ALTER TABLE agent_jobs ADD COLUMN user_timezone TEXT NOT NULL DEFAULT 'UTC';
