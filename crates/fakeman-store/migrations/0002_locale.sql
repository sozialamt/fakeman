-- The locale that generators use for an endpoint's fake data, as a fakeman
-- locale code such as `en` or `de_DE`. Existing endpoints keep English.
ALTER TABLE endpoints ADD COLUMN locale TEXT NOT NULL DEFAULT 'en';
