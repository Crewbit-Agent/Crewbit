//! Persistence of Crew-assisted Project creation (#226).
//!
//! The Project and its PRD are written by the same services as manual creation; this module only records the link and the state of the optional repository step.

use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

#[derive(Debug, Clone, Serialize)]
pub struct Provisioning {
    pub session_id: String,
    pub project_id: String,
    pub brief_revision: i64,
    pub plan_digest: String,
    pub crew_id: String,
    pub crew_name: String,
    pub skills: Value,
    pub starting_point: Value,
    pub provenance: Value,
    pub repo_action: String,
    pub repo_integration_id: Option<String>,
    pub repo_full_name: Option<String>,
    pub repo_private: bool,
    pub repo_state: String,
    pub repo_error: Option<String>,
    pub repo_facts: Value,
    pub created_at: i64,
    pub updated_at: i64,
    /// Derived from `repo_state`: the local Project and PRD always exist once a row exists.
    pub status: &'static str,
}

#[derive(sqlx::FromRow)]
struct Row {
    session_id: String,
    project_id: String,
    brief_revision: i64,
    plan_digest: String,
    crew_id: String,
    crew_name: String,
    skills_json: String,
    starting_point_json: String,
    provenance_json: String,
    repo_action: String,
    repo_integration_id: Option<String>,
    repo_full_name: Option<String>,
    repo_private: bool,
    repo_state: String,
    repo_error: Option<String>,
    repo_facts_json: String,
    created_at: i64,
    updated_at: i64,
}

fn status_of(repo_state: &str) -> &'static str {
    match repo_state {
        "pending" => "repository_pending",
        "running" => "configuring_repository",
        "failed" => "failed",
        "unknown" => "interrupted",
        "review" => "owner_review_required",
        _ => "completed",
    }
}

impl From<Row> for Provisioning {
    fn from(r: Row) -> Self {
        let json = |s: &str| serde_json::from_str(s).unwrap_or(Value::Null);
        Self {
            status: status_of(&r.repo_state),
            skills: json(&r.skills_json),
            starting_point: json(&r.starting_point_json),
            provenance: json(&r.provenance_json),
            repo_facts: json(&r.repo_facts_json),
            session_id: r.session_id,
            project_id: r.project_id,
            brief_revision: r.brief_revision,
            plan_digest: r.plan_digest,
            crew_id: r.crew_id,
            crew_name: r.crew_name,
            repo_action: r.repo_action,
            repo_integration_id: r.repo_integration_id,
            repo_full_name: r.repo_full_name,
            repo_private: r.repo_private,
            repo_state: r.repo_state,
            repo_error: r.repo_error,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT session_id,project_id,brief_revision,plan_digest,crew_id,crew_name,skills_json,
             starting_point_json,provenance_json,repo_action,repo_integration_id,repo_full_name,repo_private,
             repo_state,repo_error,repo_facts_json,created_at,updated_at FROM project_provisionings ",
            $tail
        )
    };
}

pub struct NewProvisioning<'a> {
    pub session_id: &'a str,
    pub project_id: &'a str,
    pub owner_id: &'a str,
    pub brief_revision: i64,
    pub plan_digest: &'a str,
    pub crew_id: &'a str,
    pub crew_name: &'a str,
    pub skills: &'a Value,
    pub starting_point: &'a Value,
    pub provenance: &'a Value,
    pub repo_action: &'a str,
    pub repo_integration_id: Option<&'a str>,
    pub repo_full_name: Option<&'a str>,
    pub repo_private: bool,
    pub now: i64,
}

pub struct ProvisioningRepository;

impl ProvisioningRepository {
    /// # Errors
    /// Query errors.
    pub async fn by_session(
        conn: &mut SqliteConnection,
        session: &str,
    ) -> Result<Option<Provisioning>> {
        let row: Option<Row> = sqlx::query_as(select!("WHERE session_id=?"))
            .bind(session)
            .fetch_optional(conn)
            .await?;
        Ok(row.map(Into::into))
    }

    /// # Errors
    /// Query errors.
    pub async fn by_project(pool: &SqlitePool, project: &str) -> Result<Option<Provisioning>> {
        let row: Option<Row> = sqlx::query_as(select!("WHERE project_id=?"))
            .bind(project)
            .fetch_optional(pool)
            .await?;
        Ok(row.map(Into::into))
    }

    /// Inside the caller's transaction, with the Project and its PRD.
    ///
    /// # Errors
    /// Constraint (a second Project for the same draft) or query errors.
    pub async fn insert(conn: &mut SqliteConnection, n: &NewProvisioning<'_>) -> Result<()> {
        let state = if n.repo_action == "none" {
            "none"
        } else {
            "pending"
        };
        sqlx::query("INSERT INTO project_provisionings(session_id,project_id,owner_id,brief_revision,plan_digest,crew_id,crew_name,skills_json,starting_point_json,provenance_json,repo_action,repo_integration_id,repo_full_name,repo_private,repo_state,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(n.session_id).bind(n.project_id).bind(n.owner_id).bind(n.brief_revision).bind(n.plan_digest)
            .bind(n.crew_id).bind(n.crew_name).bind(n.skills.to_string()).bind(n.starting_point.to_string())
            .bind(n.provenance.to_string()).bind(n.repo_action).bind(n.repo_integration_id).bind(n.repo_full_name)
            .bind(n.repo_private).bind(state).bind(n.now).bind(n.now)
            .execute(conn).await?;
        Ok(())
    }

    /// Compare-and-set of the repository step: the single winner of a concurrent request proceeds.
    ///
    /// # Errors
    /// `Conflict("REPOSITORY_STATE_CHANGED")` or a query error.
    pub async fn transition(
        pool: &SqlitePool,
        session: &str,
        from: &str,
        to: &str,
        error: Option<&str>,
        facts: Option<&Value>,
        now: i64,
    ) -> Result<()> {
        let done = sqlx::query(
            "UPDATE project_provisionings SET repo_state=?1,repo_error=?2,repo_facts_json=COALESCE(?3,repo_facts_json),
             updated_at=?4 WHERE session_id=?5 AND repo_state=?6",
        )
        .bind(to)
        .bind(error)
        .bind(facts.map(Value::to_string))
        .bind(now)
        .bind(session)
        .bind(from)
        .execute(pool)
        .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict("REPOSITORY_STATE_CHANGED".into()));
        }
        Ok(())
    }

    /// An owner-chosen existing repository replaces a failed or unresolved target.
    ///
    /// # Errors
    /// Query errors.
    pub async fn retarget(pool: &SqlitePool, session: &str, full_name: &str) -> Result<()> {
        sqlx::query("UPDATE project_provisionings SET repo_full_name=? WHERE session_id=?")
            .bind(full_name)
            .bind(session)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// A repository step cannot survive the process that ran it; its external outcome is unknown until reconciled.
    ///
    /// # Errors
    /// Query errors.
    pub async fn interrupt_open(pool: &SqlitePool) -> Result<u64> {
        Ok(sqlx::query(
            "UPDATE project_provisionings SET repo_state='unknown',repo_error='INTERRUPTED' WHERE repo_state='running'",
        )
        .execute(pool)
        .await?
        .rows_affected())
    }
}
