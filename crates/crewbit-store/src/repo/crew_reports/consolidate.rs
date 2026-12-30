//! Manager and executive reports: deterministic aggregation of the stored individual reports.

use super::{CONSOLIDATE_CAP, CrewReportRepository, Report, SELECT};
use crate::error::Result;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, HashSet};

impl CrewReportRepository {
    /// Manager consolidation (`manager`) or the executive report (`None`: everything, broken down by the members who
    /// report to the owner). Deterministic aggregation of stored reports; each report is read once.
    ///
    /// # Errors
    /// Query errors.
    pub async fn consolidated(
        pool: &SqlitePool,
        manager: Option<&str>,
        project: Option<&str>,
        since: i64,
    ) -> Result<Value> {
        let q = format!(
            "{SELECT} WHERE created_at>=?1 AND (?2 IS NULL OR project_id=?2)
               AND (?3 IS NULL OR author_crew_id=?3 OR id IN (SELECT report_id FROM crew_report_audience WHERE crew_id=?3 AND created_at>=?1))
             ORDER BY created_at DESC, id DESC LIMIT ?4"
        );
        let mut rows: Vec<Report> = sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .bind(since)
            .bind(project)
            .bind(manager)
            .bind(CONSOLIDATE_CAP + 1)
            .fetch_all(pool)
            .await?;
        let truncated = rows.len() > usize::try_from(CONSOLIDATE_CAP).unwrap_or(usize::MAX);
        rows.truncate(usize::try_from(CONSOLIDATE_CAP).unwrap_or(usize::MAX));
        let live: Vec<(String, String)> =
            sqlx::query_as("SELECT id,status FROM roadmap_tasks WHERE status='running'")
                .fetch_all(pool)
                .await?;
        let running: HashSet<&str> = live.iter().map(|x| x.0.as_str()).collect();
        let resolved: HashSet<String> = sqlx::query_scalar(
            "SELECT execution_id FROM crew_incident_reviews WHERE state='resolved'",
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
        let Aggregate {
            members,
            lists,
            total,
        } = aggregate(&rows, manager.is_none(), &running, &resolved);
        // Pending decisions are read from the requests themselves, not from reports.
        let authors: HashSet<&str> = rows.iter().map(|r| r.author_crew_id.as_str()).collect();
        let pending: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT q.id,q.recruiter_crew_id,m.name,q.profile_json FROM recruitment_requests q JOIN crew_members m ON m.id=q.recruiter_crew_id
             WHERE q.status='pending' AND (?1 IS NULL OR q.project_id=?1) ORDER BY q.created_at DESC LIMIT 100",
        )
        .bind(project)
        .fetch_all(pool)
        .await?;
        let approvals: Vec<Value> = pending
            .into_iter()
            .filter(|p| manager.is_none_or(|x| p.1 == x || authors.contains(p.1.as_str())))
            .map(|(id, _, who, profile)| {
                let v: Value = serde_json::from_str(&profile).unwrap_or_default();
                json!({"request_id": id, "requested_by": who, "proposed_name": v["name"]})
            })
            .collect();
        let names: BTreeMap<String, String> =
            sqlx::query_as::<_, (String, String)>("SELECT id,name FROM crew_members")
                .fetch_all(pool)
                .await?
                .into_iter()
                .collect();
        let by_member: Vec<Value> = members
            .into_iter()
            .map(|(id, m)| {
                let mut v = m.to_json();
                v["crew_id"] = json!(id);
                v["name"] = json!(names.get(&id));
                v
            })
            .collect();
        let sources: Vec<&str> = rows.iter().take(100).map(|r| r.id.as_str()).collect();
        let mut totals = total.to_json();
        totals["completed_tasks"] = json!(lists.completed.len());
        totals["pending_approvals"] = json!(approvals.len());
        Ok(json!({
            "kind": if manager.is_some() { "manager" } else { "executive" },
            "manager_crew_id": manager,
            "project_id": project,
            "since": since,
            "has_data": !rows.is_empty() || !approvals.is_empty(),
            "truncated": truncated,
            "totals": totals,
            "members": by_member,
            "completed": cap(lists.completed),
            "in_progress": cap(lists.in_progress),
            "unfinished": cap(lists.unfinished),
            "blocked": cap(lists.blocked),
            "blockers": cap(lists.blockers),
            "recovery": cap(lists.recovery),
            "claims": cap(lists.claims),
            "pending_approvals": approvals,
            "source_report_ids": sources,
        }))
    }
}

struct Aggregate {
    members: BTreeMap<String, Member>,
    lists: Lists,
    total: Member,
}

/// Counts each report once; only execution reports carry usage, and the newest report about a Task places it.
fn aggregate(
    rows: &[Report],
    executive: bool,
    running: &HashSet<&str>,
    resolved: &HashSet<String>,
) -> Aggregate {
    let mut members: BTreeMap<String, Member> = BTreeMap::new();
    let mut seen_task: HashSet<String> = HashSet::new();
    let mut lists = Lists::default();
    let mut total = Member::default();
    for r in rows {
        let body = r.body();
        let group = if executive {
            &r.root_crew_id
        } else {
            &r.author_crew_id
        };
        let m = members.entry(group.clone()).or_default();
        m.reports += 1;
        total.reports += 1;
        if r.source == "execution" {
            let failed = matches!(
                body["outcome"]["state"].as_str(),
                Some("failed" | "interrupted")
            );
            for x in [&mut *m, &mut total] {
                x.executions += 1;
                x.failures += i64::from(failed);
                x.add_usage(&body["usage"]);
            }
            let id = r.execution_id.clone().unwrap_or_default();
            if failed && !resolved.contains(&id) {
                lists.recovery.push(json!({"report_id": r.id, "execution_id": id, "author": r.author_name, "code": body["outcome"]["code"]}));
            }
        }
        if r.source == "submitted" {
            lists.claims.push(json!({"report_id": r.id, "author": r.author_name, "title": r.title, "severity": r.severity}));
        }
        // the newest report about a Task says where it stands
        let Some(task) = r
            .task_id
            .as_ref()
            .filter(|_| matches!(r.source.as_str(), "execution" | "task"))
        else {
            continue;
        };
        if !seen_task.insert(task.clone()) {
            continue;
        }
        let item = json!({"report_id": r.id, "task_id": task, "title": r.title, "author": r.author_name, "next_action": body["next_action"]});
        let continuation = body["continuation"].as_str().unwrap_or("");
        let count = |k: &str| body[k].as_array().map_or(0, Vec::len);
        total.verified += count("verified");
        total.claimed += count("unverified_claims");
        m.verified += count("verified");
        m.claimed += count("unverified_claims");
        if continuation == "complete" {
            m.completed += 1;
            lists.completed.push(item);
            continue;
        }
        for b in body["blockers"].as_array().into_iter().flatten() {
            lists.blockers.push(
                json!({"report_id": r.id, "task_id": task, "author": r.author_name, "text": b}),
            );
        }
        if continuation == "blocked" || continuation == "recovery_required" {
            lists.blocked.push(item);
        } else if running.contains(task.as_str()) {
            lists.in_progress.push(item);
        } else {
            lists.unfinished.push(item);
        }
    }
    Aggregate {
        members,
        lists,
        total,
    }
}

fn cap(mut v: Vec<Value>) -> Vec<Value> {
    v.truncate(50);
    v
}

#[derive(Default)]
struct Lists {
    completed: Vec<Value>,
    in_progress: Vec<Value>,
    unfinished: Vec<Value>,
    blocked: Vec<Value>,
    blockers: Vec<Value>,
    recovery: Vec<Value>,
    claims: Vec<Value>,
}

#[derive(Default)]
struct Member {
    reports: usize,
    executions: i64,
    failures: i64,
    completed: usize,
    verified: usize,
    claimed: usize,
    requests: i64,
    input_tokens: i64,
    output_tokens: i64,
    not_measured: i64,
}

impl Member {
    fn add_usage(&mut self, u: &Value) {
        let n = |k: &str| u[k].as_i64().unwrap_or(0);
        self.requests += n("requests");
        self.input_tokens += n("input_tokens");
        self.output_tokens += n("output_tokens");
        self.not_measured += i64::from(u["basis"].as_str() != Some("measured"));
    }
    fn to_json(&self) -> Value {
        json!({
            "reports": self.reports, "executions": self.executions, "failures": self.failures,
            "completed_tasks": self.completed, "verified_steps": self.verified, "claimed_steps": self.claimed,
            "requests": self.requests, "input_tokens": self.input_tokens, "output_tokens": self.output_tokens,
            "executions_not_fully_measured": self.not_measured, "cost": Value::Null,
        })
    }
}
