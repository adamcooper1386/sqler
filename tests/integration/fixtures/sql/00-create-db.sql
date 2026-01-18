-- Create test database and user for sqler integration tests
-- This runs against the root/postgres connection
CREATE USER sqler_test PASSWORD 'sqler_test';
CREATE DATABASE sqler_test_db OWNER sqler_test ENCODING = 'UTF-8';
