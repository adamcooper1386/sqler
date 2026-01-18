-- Drop test database and user
-- This runs against the root/postgres connection

-- Terminate active connections
SELECT pg_terminate_backend(pid)
FROM pg_stat_activity
WHERE datname = 'sqler_test_db' AND pid <> pg_backend_pid();

-- Drop database
DROP DATABASE IF EXISTS sqler_test_db;

-- Drop role
DROP ROLE IF EXISTS sqler_test;
