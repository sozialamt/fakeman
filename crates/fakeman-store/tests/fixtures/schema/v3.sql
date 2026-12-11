-- Representative rows for a database at schema version 3, applied on top of
-- migrations 0001..=0003. Every table that exists at this version gets rows.
INSERT INTO endpoints (id, name, method, url, body_format, run_count, delay_ms, sort_order, created_at, updated_at, locale) VALUES
  (3, 'Create user', 'POST', 'https://api.example.test/users', 'json', 5, 250, 1, '2026-01-01T00:00:00.000Z', '2026-01-02T00:00:00.000Z', 'de_DE'),
  (8, 'Login form', 'PUT', 'http://localhost:8080/login', 'form', 1, 0, 0, '2026-01-03T00:00:00.000Z', '2026-01-03T00:00:00.000Z', 'en');

INSERT INTO fields (endpoint_id, position, name, generator_key, params_json, enabled) VALUES
  (3, 0, 'firstname', 'person.firstName', '{}', 1),
  (3, 1, 'address.city', 'location.city', '{}', 1),
  (3, 2, 'age', 'number.int', '{"min":18,"max":99}', 0),
  (8, 0, 'username', 'internet.userName', '{}', 1);

INSERT INTO headers (endpoint_id, position, key, value, enabled) VALUES
  (3, 0, 'Authorization', 'Bearer fixture', 1),
  (3, 1, 'X-Disabled', 'nope', 0),
  (8, 0, 'Accept', '*/*', 1);

INSERT INTO query_params (endpoint_id, position, name, generator_key, params_json, enabled) VALUES
  (3, 0, 'page', 'static.text', '{"value":"2"}', 1),
  (3, 1, 'q', 'lorem.word', '{}', 0),
  (8, 0, 'redirect', 'static.text', '{"value":""}', 1);
