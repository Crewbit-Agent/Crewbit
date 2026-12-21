//! Project-scoped visual prototype pages with deterministic JSON drafts.
#![allow(clippy::missing_errors_doc, clippy::too_many_arguments)]
use crate::error::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use sqlx::sqlite::SqliteConnection;
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PrototypePage {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub slug: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrototypeDraft {
    pub page: PrototypePage,
    pub tree: serde_json::Value,
    pub revision: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PrototypeVersion {
    pub id: String,
    pub page_id: String,
    pub revision: i64,
    pub tree_json: String,
    pub digest: String,
    pub created_at: i64,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct PrototypeRepository;
fn valid_tree(tree: &serde_json::Value) -> bool {
    let Some(root) = tree.as_object() else {
        return false;
    };
    if root.len() != 2 || tree["type"] != "page" {
        return false;
    }
    let Some(nodes) = root.get("children").and_then(serde_json::Value::as_array) else {
        return false;
    };
    let mut ids = std::collections::HashSet::new();
    nodes.len() <= 256
        && tree.to_string().len() <= 262_144
        && nodes.iter().all(|node| {
            let Some(obj) = node.as_object() else {
                return false;
            };
            let Some(id) = node["id"].as_str() else {
                return false;
            };
            !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && ids.insert(id)
                && (obj.len() == 1
                    || (obj.len() == 3
                        && matches!(node["type"].as_str(), Some("heading" | "text" | "button"))
                        && node["text"]
                            .as_str()
                            .is_some_and(|t| t.len() <= 8192 && !t.contains(['<', '>']))))
        })
}
fn digest(tree: &serde_json::Value) -> String {
    let mut h = Sha256::new();
    h.update(tree.to_string().as_bytes());
    format!("{:x}", h.finalize())
}
impl PrototypeRepository {
    pub async fn create_page(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        project: &str,
        title: &str,
        slug: &str,
        tree: &serde_json::Value,
        now: i64,
    ) -> Result<PrototypeDraft> {
        if title.trim().is_empty() || slug.trim().is_empty() || !valid_tree(tree) {
            return Err(StoreError::Invalid("invalid prototype page or tree".into()));
        }
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let c = &mut *tx;
        sqlx::query("INSERT INTO prototype_pages(id,project_id,title,slug,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)").bind(id).bind(project).bind(title.trim()).bind(slug.trim()).bind(now).execute(&mut *c).await?;
        sqlx::query("INSERT INTO prototype_drafts(page_id,tree_json,revision,updated_at) VALUES(?1,?2,1,?3)").bind(id).bind(tree.to_string()).bind(now).execute(&mut *c).await?;
        let saved = self.get_draft(c, project, id).await?;
        tx.commit().await?;
        Ok(saved)
    }
    pub async fn list_pages(
        &self,
        c: &mut SqliteConnection,
        project: &str,
    ) -> Result<Vec<PrototypePage>> {
        Ok(sqlx::query_as("SELECT id,project_id,title,slug,created_at,updated_at,row_version FROM prototype_pages WHERE project_id=?1 ORDER BY updated_at DESC").bind(project).fetch_all(&mut *c).await?)
    }
    pub async fn get_draft(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        page: &str,
    ) -> Result<PrototypeDraft> {
        let p:PrototypePage=sqlx::query_as("SELECT id,project_id,title,slug,created_at,updated_at,row_version FROM prototype_pages WHERE id=?1 AND project_id=?2").bind(page).bind(project).fetch_optional(&mut *c).await?.ok_or_else(||StoreError::NotFound("prototype page".into()))?;
        let (raw, revision): (String, i64) =
            sqlx::query_as("SELECT tree_json,revision FROM prototype_drafts WHERE page_id=?1")
                .bind(page)
                .fetch_optional(&mut *c)
                .await?
                .ok_or_else(|| StoreError::NotFound("prototype draft".into()))?;
        Ok(PrototypeDraft {
            page: p,
            tree: serde_json::from_str(&raw).map_err(|e| StoreError::Invalid(e.to_string()))?,
            revision,
        })
    }
    pub async fn update_draft(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        page: &str,
        base: i64,
        tree: &serde_json::Value,
        now: i64,
    ) -> Result<PrototypeDraft> {
        if !valid_tree(tree) {
            return Err(StoreError::Invalid("unsafe prototype tree".into()));
        }
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let c = &mut *tx;
        let current:Option<(i64,)>=sqlx::query_as("SELECT revision FROM prototype_drafts d JOIN prototype_pages p ON p.id=d.page_id WHERE d.page_id=?1 AND p.project_id=?2").bind(page).bind(project).fetch_optional(&mut *c).await?;
        let Some((revision,)) = current else {
            return Err(StoreError::NotFound("prototype draft".into()));
        };
        if revision != base {
            return Err(StoreError::Conflict("prototype revision mismatch".into()));
        }
        sqlx::query("UPDATE prototype_drafts SET tree_json=?1,revision=revision+1,updated_at=?2 WHERE page_id=?3").bind(tree.to_string()).bind(now).bind(page).execute(&mut *c).await?;
        sqlx::query(
            "UPDATE prototype_pages SET updated_at=?1,row_version=row_version+1 WHERE id=?2",
        )
        .bind(now)
        .bind(page)
        .execute(&mut *c)
        .await?;
        let saved = self.get_draft(c, project, page).await?;
        tx.commit().await?;
        Ok(saved)
    }
    pub async fn snapshot(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        page: &str,
        now: i64,
    ) -> Result<PrototypeVersion> {
        self.save_revision(c, project, page, None, now).await
    }
    pub async fn save_revision(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        page: &str,
        expected: Option<i64>,
        now: i64,
    ) -> Result<PrototypeVersion> {
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let c = &mut *tx;
        let d = self.get_draft(c, project, page).await?;
        if expected.is_some_and(|r| r != d.revision) || !valid_tree(&d.tree) {
            return Err(StoreError::Conflict("prototype revision mismatch".into()));
        }
        if let Some(existing)=sqlx::query_as("SELECT id,page_id,revision,tree_json,digest,created_at FROM prototype_versions WHERE page_id=? AND revision=?").bind(page).bind(d.revision).fetch_optional(&mut *c).await?{
            tx.commit().await?;
            return Ok(existing);
        }
        let id = format!("pv_{}", uuid::Uuid::new_v4().simple());
        let raw = d.tree.to_string();
        sqlx::query("INSERT INTO prototype_versions(id,page_id,revision,tree_json,digest,created_at) VALUES(?1,?2,?3,?4,?5,?6)").bind(&id).bind(page).bind(d.revision).bind(raw).bind(digest(&d.tree)).bind(now).execute(&mut *c).await?;
        let saved=sqlx::query_as("SELECT id,page_id,revision,tree_json,digest,created_at FROM prototype_versions WHERE id=?1").bind(id).fetch_one(&mut *c).await?;
        tx.commit().await?;
        Ok(saved)
    }
    pub async fn versions(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        page: &str,
    ) -> Result<Vec<PrototypeVersion>> {
        let _: PrototypeDraft = self.get_draft(c, project, page).await?;
        Ok(sqlx::query_as("SELECT v.id,v.page_id,v.revision,v.tree_json,v.digest,v.created_at FROM prototype_versions v JOIN prototype_pages p ON p.id=v.page_id WHERE p.project_id=?1 AND v.page_id=?2 ORDER BY v.revision DESC").bind(project).bind(page).fetch_all(&mut *c).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use tempfile::tempdir;
    async fn fixture() -> (tempfile::TempDir, Store) {
        let d = tempdir().expect("dir");
        let s = Store::open(d.path().join("p.sqlite")).await.expect("store");
        sqlx::query("INSERT INTO projects (id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES ('p1','p1','P','active','ready','p1','not_configured',1,1)").execute(&s.pool).await.expect("project");
        (d, s)
    }
    #[tokio::test]
    async fn draft_round_trip_rejects_unsafe_and_checks_revision() {
        let (_d, s) = fixture().await;
        let mut c = s.pool.acquire().await.expect("conn");
        let r = PrototypeRepository;
        let tree = serde_json::json!({"type":"page","children":[]});
        let d = r
            .create_page(&mut c, "page1", "p1", "Home", "home", &tree, 1)
            .await
            .expect("create");
        assert_eq!(d.revision, 1);
        let updated = r
            .update_draft(
                &mut c,
                "p1",
                "page1",
                1,
                &serde_json::json!({"type":"page","children":[{"id":"n1"}]}),
                2,
            )
            .await
            .expect("update");
        assert_eq!(updated.revision, 2);
        let conflict = r
            .update_draft(&mut c, "p1", "page1", 1, &tree, 3)
            .await
            .expect_err("stale");
        assert!(matches!(conflict, crate::StoreError::Conflict(_)));
        let unsafe_tree = serde_json::json!({"html":"<script>alert(1)</script>"});
        assert!(matches!(
            r.update_draft(&mut c, "p1", "page1", 2, &unsafe_tree, 4)
                .await,
            Err(crate::StoreError::Invalid(_))
        ));
        let version = r
            .snapshot(&mut c, "p1", "page1", 5)
            .await
            .expect("snapshot");
        assert_eq!(version.revision, 2);
        assert!(matches!(
            r.save_revision(&mut c, "p1", "page1", Some(1), 6).await,
            Err(StoreError::Conflict(_))
        ));
        assert!(matches!(
            r.save_revision(&mut c, "other", "page1", Some(2), 7).await,
            Err(StoreError::NotFound(_))
        ));
        assert_eq!(
            version.id,
            r.save_revision(&mut c, "p1", "page1", Some(2), 8)
                .await
                .unwrap()
                .id
        );
    }
}

#[test]
fn only_unique_inert_layers_are_renderable() {
    use serde_json::json;
    for child in [
        json!({"id":"a","type":"image","src":"https://invalid.test"}),
        json!({"id":"a","type":"text","text":"<img>"}),
        json!({"id":"a","type":"button","text":"ok","style":"url(x)"}),
    ] {
        assert!(!valid_tree(&json!({"type":"page","children":[child]})));
    }
    assert!(!valid_tree(
        &json!({"type":"page","children":[{"id":"a"},{"id":"a"}]})
    ));
    assert!(valid_tree(
        &json!({"type":"page","children":[{"id":"a","type":"text","text":"Hello"}]})
    ));
}
