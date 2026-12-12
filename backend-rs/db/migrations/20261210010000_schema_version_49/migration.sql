-- Advance singleton schema_versions row to 49 for 20261210000000_access_roles_and_direct_authorities.
-- That migration may already be applied on existing databases, so it remains immutable and this
-- forward migration aligns schema_versions.version with REQUIRED_SCHEMA_VERSION (49).

UPDATE "schema_versions"
SET "version" = 49, "updated_at" = now()
WHERE "id" = 1;
