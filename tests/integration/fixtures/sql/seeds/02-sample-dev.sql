-- Development sample data (only runs in dev environment)
INSERT INTO users (email, name) VALUES
    ('dev1@example.com', 'Developer One'),
    ('dev2@example.com', 'Developer Two'),
    ('test@example.com', 'Test User')
ON CONFLICT (email) DO NOTHING;

INSERT INTO posts (user_id, title, body, published)
SELECT id, 'Sample Post', 'This is sample content for development.', TRUE
FROM users WHERE email = 'admin@example.com'
ON CONFLICT DO NOTHING;
