-- Production defaults (only runs in prod environment)
INSERT INTO users (email, name) VALUES
    ('support@example.com', 'Support Team')
ON CONFLICT (email) DO NOTHING;
