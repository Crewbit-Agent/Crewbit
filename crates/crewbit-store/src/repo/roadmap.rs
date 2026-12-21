//! Project-scoped roadmap milestones, Kanban tasks and cycle-safe dependencies.
#![allow(clippy::missing_errors_doc, clippy::too_many_arguments)]
use crate::error::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Milestone {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub description: Option<String>,
    pub position: i64,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct RoadmapTask {
    pub id: String,
    pub project_id: String,
    pub milestone_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub lane: String,
    pub priority: String,
    pub acceptance: serde_json::Value,
    pub status: String,
    pub external_issue_key: Option<String>,
    pub external_branch_key: Option<String>,
    pub retry_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct TaskDependency {
    pub task_id: String,
    pub depends_on_id: String,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct RoadmapRepository;
impl RoadmapRepository {
    pub async fn create_milestone(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        project: &str,
        title: &str,
        description: Option<&str>,
        position: i64,
        now: i64,
    ) -> Result<Milestone> {
        sqlx::query("INSERT INTO roadmap_milestones(id,project_id,title,description,position,status,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'planned',?6,?6)").bind(id).bind(project).bind(title).bind(description).bind(position).bind(now).execute(&mut *c).await?;
        self.milestone(c, id).await
    }
    pub async fn list_milestones(
        &self,
        c: &mut SqliteConnection,
        project: &str,
    ) -> Result<Vec<Milestone>> {
        Ok(sqlx::query_as("SELECT id,project_id,title,description,position,status,created_at,updated_at,row_version FROM roadmap_milestones WHERE project_id=?1 ORDER BY position,title").bind(project).fetch_all(&mut *c).await?)
    }
    async fn milestone(&self, c: &mut SqliteConnection, id: &str) -> Result<Milestone> {
        sqlx::query_as("SELECT id,project_id,title,description,position,status,created_at,updated_at,row_version FROM roadmap_milestones WHERE id=?1").bind(id).fetch_optional(&mut *c).await?.ok_or_else(||StoreError::NotFound("milestone".into()))
    }
    pub async fn create_task(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        project: &str,
        milestone: Option<&str>,
        title: &str,
        description: Option<&str>,
        lane: &str,
        priority: &str,
        acceptance: &serde_json::Value,
        now: i64,
    ) -> Result<RoadmapTask> {
        if ![
            "backlog",
            "planned",
            "in_progress",
            "review",
            "done",
            "blocked",
        ]
        .contains(&lane)
            || !["low", "medium", "high", "critical"].contains(&priority)
        {
            return Err(StoreError::Invalid("invalid task lane or priority".into()));
        }
        if let Some(mid) = milestone {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM roadmap_milestones WHERE id=? AND project_id=?")
                    .bind(mid)
                    .bind(project)
                    .fetch_optional(&mut *c)
                    .await?;
            if exists.is_none() {
                return Err(StoreError::NotFound("milestone".into()));
            }
        }
        let a =
            serde_json::to_string(acceptance).map_err(|e| StoreError::Invalid(e.to_string()))?;
        sqlx::query("INSERT INTO roadmap_tasks(id,project_id,milestone_id,title,description,lane,priority,acceptance_json,status,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'draft',?9,?9)").bind(id).bind(project).bind(milestone).bind(title).bind(description).bind(lane).bind(priority).bind(a).bind(now).execute(&mut *c).await?;
        self.task(c, id).await
    }
    pub async fn list_tasks(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        lane: Option<&str>,
    ) -> Result<Vec<RoadmapTask>> {
        let rows = if let Some(l) = lane {
            sqlx::query_as("SELECT id,project_id,milestone_id,title,description,lane,priority,acceptance_json,status,external_issue_key,external_branch_key,retry_count,created_at,updated_at,row_version FROM roadmap_tasks WHERE project_id=?1 AND lane=?2 ORDER BY updated_at DESC").bind(project).bind(l).fetch_all(&mut *c).await?
        } else {
            sqlx::query_as("SELECT id,project_id,milestone_id,title,description,lane,priority,acceptance_json,status,external_issue_key,external_branch_key,retry_count,created_at,updated_at,row_version FROM roadmap_tasks WHERE project_id=?1 ORDER BY updated_at DESC").bind(project).fetch_all(&mut *c).await?
        };
        Ok(rows.into_iter().map(Self::map_task).collect())
    }
    async fn task(&self, c: &mut SqliteConnection, id: &str) -> Result<RoadmapTask> {
        let r:TaskRow=sqlx::query_as("SELECT id,project_id,milestone_id,title,description,lane,priority,acceptance_json,status,external_issue_key,external_branch_key,retry_count,created_at,updated_at,row_version FROM roadmap_tasks WHERE id=?1").bind(id).fetch_optional(&mut *c).await?.ok_or_else(||StoreError::NotFound("task".into()))?;
        Ok(Self::map_task(r))
    }
    fn map_task(r: TaskRow) -> RoadmapTask {
        RoadmapTask {
            id: r.id,
            project_id: r.project_id,
            milestone_id: r.milestone_id,
            title: r.title,
            description: r.description,
            lane: r.lane,
            priority: r.priority,
            acceptance: serde_json::from_str(&r.acceptance_json).unwrap_or_default(),
            status: r.status,
            external_issue_key: r.external_issue_key,
            external_branch_key: r.external_branch_key,
            retry_count: r.retry_count,
            created_at: r.created_at,
            updated_at: r.updated_at,
            row_version: r.row_version,
        }
    }
    pub async fn edit_draft(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        id: &str,
        version: i64,
        title: &str,
        description: Option<&str>,
        priority: &str,
        acceptance: &serde_json::Value,
        now: i64,
    ) -> Result<RoadmapTask> {
        if !["low", "medium", "high", "critical"].contains(&priority)
            || title.trim().is_empty()
            || title.len() > 300
            || !acceptance.is_array()
        {
            return Err(StoreError::Invalid("invalid draft".into()));
        }
        let result=sqlx::query("UPDATE roadmap_tasks SET title=?,description=?,priority=?,acceptance_json=?,updated_at=?,row_version=row_version+1 WHERE project_id=? AND id=? AND row_version=? AND status='draft' AND lane IN ('planned','backlog') AND external_issue_key IS NULL AND external_branch_key IS NULL AND NOT EXISTS (SELECT 1 FROM scm_pull_requests WHERE task_id=roadmap_tasks.id)")
            .bind(title.trim()).bind(description).bind(priority).bind(acceptance.to_string()).bind(now).bind(project).bind(id).bind(version).execute(&mut *c).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Conflict("draft changed or unavailable".into()));
        }
        sqlx::query("INSERT INTO task_revisions(id,task_id,reason,base_row_version,state,created_at) VALUES(?,?,'local_draft_edit',?,'applied',?)").bind(uuid::Uuid::new_v4().to_string()).bind(id).bind(version).bind(now).execute(&mut *c).await?;
        self.task(c, id).await
    }
    pub async fn history(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        id: &str,
    ) -> Result<serde_json::Value> {
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE project_id=? AND id=?")
                .bind(project)
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("task".into()));
        }
        let revisions:Vec<(String,String,i64,String,i64)>=sqlx::query_as("SELECT r.id,r.reason,r.base_row_version,r.state,r.created_at FROM task_revisions r JOIN roadmap_tasks t ON t.id=r.task_id WHERE t.project_id=? AND t.id=? ORDER BY r.created_at DESC,r.id DESC").bind(project).bind(id).fetch_all(&mut *c).await?;
        let pulls:Vec<(String,String,String,i64)>=sqlx::query_as("SELECT head_sha,state,branch_name,updated_at FROM scm_pull_requests WHERE project_id=? AND task_id=? ORDER BY updated_at DESC,id DESC").bind(project).bind(id).fetch_all(&mut *c).await?;
        Ok(serde_json::json!({
            "revisions":revisions.into_iter().map(|(id,reason,version,state,time)|serde_json::json!({"id":id,"reason":reason,"version":version,"state":state,"time":time})).collect::<Vec<_>>(),
            "pulls":pulls.into_iter().map(|(head,state,branch,time)|serde_json::json!({"head":head,"state":state,"branch":branch,"time":time})).collect::<Vec<_>>()
        }))
    }
    pub async fn add_dependency(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        task: &str,
        depends: &str,
    ) -> Result<()> {
        use sqlx::Connection;
        let mut tx = c.begin().await?;
        let c = &mut *tx;
        if task == depends {
            return Err(StoreError::Conflict("task cannot depend on itself".into()));
        }
        let exists:Option<(String,)>=sqlx::query_as("SELECT id FROM roadmap_tasks WHERE id IN (?1,?2) AND project_id=?3 GROUP BY project_id HAVING COUNT(*)=2").bind(task).bind(depends).bind(project).fetch_optional(&mut *c).await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("task dependency".into()));
        }
        let cycle:Option<(i64,)>=sqlx::query_as("WITH RECURSIVE reach(id) AS (SELECT depends_on_id FROM task_dependencies WHERE task_id=?1 UNION SELECT d.depends_on_id FROM task_dependencies d JOIN reach r ON d.task_id=r.id) SELECT 1 FROM reach WHERE id=?2 LIMIT 1").bind(depends).bind(task).fetch_optional(&mut *c).await?;
        if cycle.is_some() {
            return Err(StoreError::Conflict("dependency cycle rejected".into()));
        }
        sqlx::query("INSERT OR IGNORE INTO task_dependencies(task_id,depends_on_id) VALUES(?1,?2)")
            .bind(task)
            .bind(depends)
            .execute(&mut *c)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn dependencies(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        task: &str,
    ) -> Result<Vec<TaskDependency>> {
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE id=? AND project_id=?")
                .bind(task)
                .bind(project)
                .fetch_optional(&mut *c)
                .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("task".into()));
        }
        Ok(
            sqlx::query_as("SELECT task_id,depends_on_id FROM task_dependencies JOIN roadmap_tasks ON id=depends_on_id WHERE task_id=?1 AND project_id=?2")
                .bind(task).bind(project)
                .fetch_all(&mut *c)
                .await?,
        )
    }
    pub async fn provision_key(
        &self,
        c: &mut SqliteConnection,
        project: &str,
        key: &str,
        kind: &str,
        now: i64,
    ) -> Result<bool> {
        let r=sqlx::query("INSERT OR IGNORE INTO provision_operations(id,project_id,kind,operation_key,state,created_at,updated_at) VALUES(?1,?2,?3,?4,'pending',?5,?5)").bind(uuid::Uuid::new_v4().to_string()).bind(project).bind(kind).bind(key).bind(now).execute(&mut *c).await?;
        Ok(r.rows_affected() == 1)
    }
}
#[derive(Debug, sqlx::FromRow)]
struct TaskRow {
    id: String,
    project_id: String,
    milestone_id: Option<String>,
    title: String,
    description: Option<String>,
    lane: String,
    priority: String,
    acceptance_json: String,
    status: String,
    external_issue_key: Option<String>,
    external_branch_key: Option<String>,
    retry_count: i64,
    created_at: i64,
    updated_at: i64,
    row_version: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use tempfile::tempdir;

    async fn fixture() -> (tempfile::TempDir, Store) {
        let dir = tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("roadmap.sqlite"))
            .await
            .expect("store");
        sqlx::query("INSERT INTO projects (id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES ('p1','p1','Project','active','ready','p1','not_configured',1,1)")
            .execute(&store.pool).await.expect("project");
        (dir, store)
    }

    #[tokio::test]
    async fn dependency_cycle_is_rejected_and_provision_is_idempotent() {
        let (_dir, store) = fixture().await;
        let repo = RoadmapRepository;
        let mut conn = store.pool.acquire().await.expect("connection");
        let acceptance = serde_json::json!(["works"]);
        repo.create_task(
            &mut conn,
            "a",
            "p1",
            None,
            "A",
            None,
            "backlog",
            "medium",
            &acceptance,
            1,
        )
        .await
        .expect("task a");
        repo.create_task(
            &mut conn,
            "b",
            "p1",
            None,
            "B",
            None,
            "backlog",
            "medium",
            &acceptance,
            1,
        )
        .await
        .expect("task b");
        repo.add_dependency(&mut conn, "p1", "b", "a")
            .await
            .expect("first edge");
        assert!(matches!(
            repo.dependencies(&mut conn, "other", "b").await,
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            repo.add_dependency(&mut conn, "other", "b", "a").await,
            Err(StoreError::NotFound(_))
        ));
        assert_eq!(
            repo.dependencies(&mut conn, "p1", "b")
                .await
                .expect("edges")
                .len(),
            1
        );
        let cycle = repo
            .add_dependency(&mut conn, "p1", "a", "b")
            .await
            .expect_err("cycle");
        assert!(matches!(cycle, crate::StoreError::Conflict(message) if message.contains("cycle")));
        assert!(
            repo.provision_key(&mut conn, "p1", "issue-1", "issue", 1)
                .await
                .expect("provision one")
        );
        assert!(
            !repo
                .provision_key(&mut conn, "p1", "issue-1", "issue", 2)
                .await
                .expect("provision retry")
        );
    }
}
