-- SQLx applies this migration once, in a transaction. Legacy rows stay untouched.
CREATE TABLE IF NOT EXISTS prd_version_schema (
    version_id TEXT PRIMARY KEY REFERENCES prd_versions(id) ON DELETE CASCADE,
    schema_version INTEGER NOT NULL CHECK(schema_version = 2),
    legacy_id TEXT REFERENCES prd_versions(id) ON DELETE CASCADE,
    preserved_json TEXT NOT NULL CHECK(json_valid(preserved_json) AND json_type(preserved_json) = 'object')
);
