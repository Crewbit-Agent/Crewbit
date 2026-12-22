CREATE TABLE template_items (
 id TEXT PRIMARY KEY, scope_project_id TEXT REFERENCES projects(id) ON DELETE RESTRICT,
 category TEXT NOT NULL, title TEXT NOT NULL, tags_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(tags_json)),
 status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','validated','deprecated')),
 pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1)),
 version_no INTEGER NOT NULL DEFAULT 1, row_version INTEGER NOT NULL DEFAULT 1,
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE INDEX template_recent ON template_items(scope_project_id,updated_at DESC,id DESC);
CREATE TABLE template_versions (
 id TEXT PRIMARY KEY, template_id TEXT NOT NULL REFERENCES template_items(id) ON DELETE RESTRICT,
 version_no INTEGER NOT NULL CHECK(version_no>0), payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
 digest TEXT NOT NULL, provenance_json TEXT NOT NULL CHECK(json_valid(provenance_json)),
 validated_at INTEGER, created_at INTEGER NOT NULL, UNIQUE(template_id,version_no)
);
CREATE TRIGGER template_immutable BEFORE UPDATE ON template_versions
BEGIN SELECT RAISE(ABORT,'immutable template version'); END;
CREATE TRIGGER template_retain BEFORE DELETE ON template_versions
BEGIN SELECT RAISE(ABORT,'immutable template version'); END;
