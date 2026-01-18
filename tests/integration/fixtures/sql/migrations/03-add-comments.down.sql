-- Rollback: drop comments table and related objects
DROP TRIGGER IF EXISTS posts_update_timestamp ON posts;
DROP FUNCTION IF EXISTS update_post_timestamp();
DROP TABLE IF EXISTS comments;
