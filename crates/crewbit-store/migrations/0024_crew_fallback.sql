-- Explicit, Crewbit-controlled fallback intelligence for a Crew Member (#186). One Brain/Model pair today; a future
-- ordered chain can add a child table without touching these columns. brain_mode stays for legacy rows
-- (engine_managed is no longer assignable; such members must pick a Brain and Model before they can be ready).
ALTER TABLE crew_members ADD COLUMN fallback_enabled INTEGER NOT NULL DEFAULT 0 CHECK(fallback_enabled IN (0,1));
ALTER TABLE crew_members ADD COLUMN fallback_brain_integration_id TEXT REFERENCES integrations(id) ON DELETE SET NULL;
ALTER TABLE crew_members ADD COLUMN fallback_model TEXT CHECK(fallback_model IS NULL OR length(fallback_model) BETWEEN 1 AND 200);
