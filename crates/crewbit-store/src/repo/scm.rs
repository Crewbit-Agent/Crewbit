//! Project-scoped SCM verification metadata and development PR requests.
#![allow(clippy::missing_errors_doc, clippy::too_many_arguments)]
use crate::error::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ScmConnection {
    pub id: String,
    pub project_id: String,
    pub repository_id: Option<i64>,
    pub repository_owner: String,
    pub repository_name: String,
    pub actor_login: String,
    pub actor_id: Option<i64>,
    pub default_branch: String,
    pub integration_branch: String,
    pub policy_verified: i64,
    pub capabilities: serde_json::Value,
    pub observed_head_sha: Option<String>,
    pub verified_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AttributionPreferences {
    pub project_id: String,
    pub enabled: i64,
    pub consent_revision: String,
    pub identity_state: String,
    pub identity_name: Option<String>,
    pub identity_email: Option<String>,
    pub identity_login: Option<String>,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ScmPullRequest {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub issue_key: String,
    pub branch_name: String,
    pub base_branch: String,
    pub head_sha: String,
    pub state: String,
    pub external_number: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct ScmRepository;
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DeliveryObservation {
    pub external_id: String,
    pub title: String,
    pub branch: String,
    pub head_sha: String,
    pub state: String,
    pub observed_at: i64,
}

impl ScmRepository {
    pub async fn delivery(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        kind: &str,
    ) -> Result<Vec<DeliveryObservation>> {
        Ok(sqlx::query_as(
            "SELECT o.external_id,o.title,o.branch,o.head_sha,o.state,o.observed_at
 FROM scm_connections c JOIN scm_delivery_observations o
 ON o.connection_id=c.id AND o.connection_revision=c.row_version AND o.repository_id=c.repository_id
 WHERE c.project_id=?1 AND o.kind=?2 ORDER BY o.observed_at DESC,o.external_id DESC LIMIT 100",
        )
        .bind(project)
        .bind(kind)
        .fetch_all(c)
        .await?)
    }

    pub async fn connection(
        &self,
        c: &mut SqliteConnection,
        project: &str,
    ) -> Result<Option<ScmConnection>> {
        Ok(sqlx::query_as("SELECT id,project_id,repository_id,repository_owner,repository_name,actor_login,actor_id,default_branch,integration_branch,policy_verified,capabilities_json AS capabilities,observed_head_sha,verified_at,created_at,updated_at,row_version FROM scm_connections WHERE project_id=?1").bind(project).fetch_optional(&mut *c).await?)
    }
    pub async fn upsert_connection(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        project: &str,
        owner: &str,
        name: &str,
        actor: &str,
        default_branch: &str,
        policy_verified: bool,
        now: i64,
    ) -> Result<ScmConnection> {
        if owner.is_empty() || name.is_empty() || actor.is_empty() || default_branch.is_empty() {
            return Err(StoreError::Invalid(
                "SCM identity fields are required".into(),
            ));
        }
        sqlx::query("INSERT INTO scm_connections(id,project_id,repository_owner,repository_name,actor_login,default_branch,integration_branch,policy_verified,verified_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,'development',?7,?8,?8,?8) ON CONFLICT(project_id) DO UPDATE SET repository_owner=excluded.repository_owner,repository_name=excluded.repository_name,actor_login=excluded.actor_login,default_branch=excluded.default_branch,policy_verified=excluded.policy_verified,verified_at=excluded.verified_at,updated_at=excluded.updated_at,row_version=row_version+1").bind(id).bind(project).bind(owner).bind(name).bind(actor).bind(default_branch).bind(i64::from(policy_verified)).bind(now).execute(&mut *c).await?;
        self.connection(c, project)
            .await?
            .ok_or_else(|| StoreError::NotFound("SCM connection".into()))
    }
    pub async fn attribution(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        now: i64,
    ) -> Result<AttributionPreferences> {
        sqlx::query(
            "INSERT OR IGNORE INTO attribution_preferences(project_id,updated_at) VALUES(?1,?2)",
        )
        .bind(project)
        .bind(now)
        .execute(&mut *c)
        .await?;
        Ok(sqlx::query_as("SELECT project_id,enabled,consent_revision,identity_state,identity_name,identity_email,identity_login,updated_at,row_version FROM attribution_preferences WHERE project_id=?1").bind(project).fetch_one(&mut *c).await?)
    }
    pub async fn set_attribution(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        enabled: bool,
        consent: &str,
        now: i64,
    ) -> Result<AttributionPreferences> {
        if consent.trim().is_empty() {
            return Err(StoreError::Invalid("consent revision is required".into()));
        }
        sqlx::query("INSERT INTO attribution_preferences(project_id,enabled,consent_revision,identity_state,updated_at) VALUES(?1,?2,?3,'pending',?4) ON CONFLICT(project_id) DO UPDATE SET enabled=excluded.enabled,consent_revision=excluded.consent_revision,updated_at=excluded.updated_at,row_version=row_version+1").bind(project).bind(i64::from(enabled)).bind(consent).bind(now).execute(&mut *c).await?;
        self.attribution(c, project, now).await
    }
    /// Latest local requests, excluding legacy links to another project's task.
    pub async fn recent_requests(
        &self,
        c: &mut SqliteConnection,
        project: &str,
    ) -> Result<Vec<ScmPullRequest>> {
        Ok(sqlx::query_as("SELECT id,project_id,task_id,issue_key,branch_name,base_branch,head_sha,state,external_number,created_at,updated_at
         FROM scm_pull_requests AS r WHERE project_id=?1 AND (task_id IS NULL OR EXISTS
         (SELECT 1 FROM roadmap_tasks t WHERE t.id=r.task_id AND t.project_id=r.project_id))
         ORDER BY created_at DESC,id DESC LIMIT 100").bind(project).fetch_all(&mut *c).await?)
    }

    pub async fn request_pr(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        project: &str,
        task: Option<&str>,
        issue: &str,
        branch: &str,
        base: &str,
        sha: &str,
        now: i64,
    ) -> Result<ScmPullRequest> {
        if base != "development"
            || !branch.starts_with("issue/")
            || sha.len() < 7
            || issue.trim().is_empty()
        {
            return Err(StoreError::Invalid(
                "PR must target development with an issue branch and head SHA".into(),
            ));
        }
        let inserted=sqlx::query("INSERT INTO scm_pull_requests(id,project_id,task_id,issue_key,branch_name,base_branch,head_sha,state,created_at,updated_at)
        SELECT ?1,?2,?3,?4,?5,'development',?6,'requested',?7,?7
        WHERE ?3 IS NULL OR EXISTS(SELECT 1 FROM roadmap_tasks WHERE id=?3 AND project_id=?2)
        ON CONFLICT(project_id,issue_key,head_sha) DO NOTHING")
        .bind(id).bind(project).bind(task).bind(issue).bind(branch).bind(sha).bind(now).execute(&mut *c).await?;
        if inserted.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "duplicate request or unavailable task".into(),
            ));
        }
        Ok(sqlx::query_as("SELECT id,project_id,task_id,issue_key,branch_name,base_branch,head_sha,state,external_number,created_at,updated_at FROM scm_pull_requests WHERE id=?1 AND project_id=?2").bind(id).bind(project).fetch_one(&mut *c).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use tempfile::tempdir;
    async fn fixture() -> (tempfile::TempDir, Store) {
        let dir = tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("scm.sqlite"))
            .await
            .expect("store");
        sqlx::query("INSERT INTO projects (id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES ('p1','p1','Project','active','ready','p1','not_configured',1,1)").execute(&store.pool).await.expect("project");
        (dir, store)
    }
    #[tokio::test]
    async fn request_scope_and_duplicate_protection() {
        let (_dir, store) = fixture().await;
        let mut c = store.pool.acquire().await.unwrap();
        sqlx::query("INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES ('p2','p2','Other','active','ready','p2','not_configured',1,1)").execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,lane,priority,status,created_at,updated_at) VALUES('t','p2','Task','backlog','low','draft',1,1)").execute(&mut *c).await.unwrap();
        for (id, project, ok) in [
            ("foreign", "p1", false),
            ("valid", "p2", true),
            ("duplicate", "p2", false),
        ] {
            let result = ScmRepository
                .request_pr(
                    &mut c,
                    id,
                    project,
                    Some("t"),
                    "10",
                    "issue/10-test",
                    "development",
                    "12345678",
                    1,
                )
                .await;
            assert_eq!(result.is_ok(), ok);
        }
        assert!(
            ScmRepository
                .recent_requests(&mut c, "p1")
                .await
                .unwrap()
                .is_empty()
        );
        let rows = ScmRepository.recent_requests(&mut c, "p2").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "valid");
    }
    #[tokio::test]
    async fn rejects_non_development_pr_and_keeps_attribution_opt_in() {
        let (_dir, store) = fixture().await;
        let mut c = store.pool.acquire().await.expect("conn");
        let repo = ScmRepository;
        let err = repo
            .request_pr(
                &mut c,
                "pr1",
                "p1",
                None,
                "10",
                "issue/10-roadmap",
                "main",
                "abcdef123",
                1,
            )
            .await
            .expect_err("main target");
        assert!(
            matches!(err,crate::StoreError::Invalid(message) if message.contains("development"))
        );
        let connected = repo
            .upsert_connection(
                &mut c,
                "scm1",
                "p1",
                "Crewbit-Agent",
                "crewbit",
                "actor",
                "main",
                true,
                1,
            )
            .await
            .expect("connection");
        assert_eq!(connected.integration_branch, "development");
        let prefs = repo.attribution(&mut c, "p1", 1).await.expect("prefs");
        assert_eq!(prefs.enabled, 0);
        let updated = repo
            .set_attribution(&mut c, "p1", true, "consent-1", 2)
            .await
            .expect("opt in");
        assert_eq!(updated.enabled, 1);
    }
}
