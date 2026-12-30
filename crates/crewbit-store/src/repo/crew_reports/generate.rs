//! Turns persisted source rows into individual reports: executions, verified Tasks, finished working periods and
//! recruitment requests. Every function is idempotent through `dedupe_key`.

use super::{BATCH, LIST_ITEMS, MAX_DEPTH, clip, policy_on};
use crate::error::Result;
use serde_json::{Map, Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, HashSet};

struct Route {
    kind: &'static str,
    crew_id: Option<String>,
    name: Option<String>,
    routing: &'static str,
    chain: Vec<String>,
}

pub(super) struct Draft {
    pub(super) dedupe: String,
    pub(super) source: &'static str,
    pub(super) report_type: &'static str,
    pub(super) severity: &'static str,
    pub(super) author: String,
    pub(super) author_name: String,
    pub(super) project_id: Option<String>,
    pub(super) task_id: Option<String>,
    pub(super) execution_id: Option<String>,
    pub(super) source_ref: Option<String>,
    pub(super) progress_revision: Option<i64>,
    pub(super) period: Option<(i64, i64)>,
    pub(super) title: String,
    pub(super) body: Value,
    pub(super) escalation: Option<&'static str>,
    pub(super) created_at: i64,
}

/// The recipient is the author's configured direct manager, read now; the managers above form the audience.
async fn route(c: &mut SqliteConnection, author: &str, approval: bool) -> Result<Route> {
    let mut chain: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([author.to_owned()]);
    let mut cur = author.to_owned();
    while chain.len() < MAX_DEPTH {
        let next: Option<Option<String>> =
            sqlx::query_scalar("SELECT manager_id FROM crew_members WHERE id=?")
                .bind(&cur)
                .fetch_optional(&mut *c)
                .await?;
        let Some(m) = next.flatten() else { break };
        if !seen.insert(m.clone()) {
            break;
        }
        chain.push(m.clone());
        cur = m;
    }
    let owner = |routing, chain| Route {
        kind: "owner",
        crew_id: None,
        name: None,
        routing,
        chain,
    };
    // a human decision always goes to the owner, whatever the hierarchy says
    let Some(manager) = chain.first().cloned().filter(|_| !approval) else {
        return Ok(owner("owner", chain));
    };
    let m: Option<(String, bool)> = sqlx::query_as(
        "SELECT name, enabled=1 AND archived_at IS NULL FROM crew_members WHERE id=?",
    )
    .bind(&manager)
    .fetch_optional(&mut *c)
    .await?;
    let Some((name, available)) = m else {
        return Ok(owner("owner", chain));
    };
    if !available && policy_on(c, author).await?.manager_unavailable == "owner" {
        return Ok(owner("manager_unavailable_escalated", chain));
    }
    Ok(Route {
        kind: "crew",
        crew_id: Some(manager),
        name: Some(name),
        routing: if available {
            "direct_manager"
        } else {
            "manager_unavailable_held"
        },
        chain,
    })
}

/// Stores one report and its audience. Returns the id only when the report is new.
pub(super) async fn insert(pool: &SqlitePool, d: Draft) -> Result<Option<String>> {
    let mut conn = pool.acquire().await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    let r = route(&mut tx, &d.author, d.report_type == "approval_request").await?;
    let id = format!("rpt_{}", uuid::Uuid::new_v4().simple());
    let root = r.chain.last().cloned().unwrap_or_else(|| d.author.clone());
    let mut body = d.body.to_string();
    if body.len() > 32_000 {
        body = json!({"truncated": true, "outcome": d.body["outcome"], "usage": d.body["usage"], "continuation": d.body["continuation"]}).to_string();
    }
    let done = sqlx::query(
        "INSERT INTO crew_reports(id,dedupe_key,source,report_type,severity,author_crew_id,author_name,recipient_kind,recipient_crew_id,recipient_name,routing,root_crew_id,project_id,task_id,execution_id,source_ref,progress_revision,period_start,period_end,title,body_json,escalation,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?23)
         ON CONFLICT(dedupe_key) DO NOTHING",
    )
    .bind(&id)
    .bind(&d.dedupe)
    .bind(d.source)
    .bind(d.report_type)
    .bind(d.severity)
    .bind(&d.author)
    .bind(&d.author_name)
    .bind(r.kind)
    .bind(&r.crew_id)
    .bind(&r.name)
    .bind(r.routing)
    .bind(&root)
    .bind(&d.project_id)
    .bind(&d.task_id)
    .bind(&d.execution_id)
    .bind(&d.source_ref)
    .bind(d.progress_revision)
    .bind(d.period.map(|p| p.0))
    .bind(d.period.map(|p| p.1))
    .bind(clip(&d.title, 200))
    .bind(body)
    .bind(d.escalation)
    .bind(d.created_at)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(None);
    }
    for m in &r.chain {
        sqlx::query("INSERT OR IGNORE INTO crew_report_audience(report_id,crew_id,created_at) VALUES(?,?,?)")
            .bind(&id)
            .bind(m)
            .bind(d.created_at)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Some(id))
}

async fn task_facts(c: &mut SqliteConnection, task_id: &str) -> Result<(String, Value)> {
    let t: Option<(String, Option<String>, String)> =
        sqlx::query_as("SELECT title,description,acceptance_json FROM roadmap_tasks WHERE id=?")
            .bind(task_id)
            .fetch_optional(&mut *c)
            .await?;
    let Some((title, desc, acc)) = t else {
        return Ok((String::new(), Value::Null));
    };
    let facts = json!({
        "title": clip(&title, 200),
        "objective": desc.map(|d| clip(&d, 600)),
        "acceptance": serde_json::from_str::<Vec<Value>>(&acc).unwrap_or_default().into_iter().take(LIST_ITEMS).collect::<Vec<_>>(),
    });
    Ok((title, facts))
}

/// Splits a progress snapshot into verified work, unverified claims and what remains.
fn progress_facts(snap: &Value, body: &mut Map<String, Value>) {
    let steps = snap["steps"].as_array().cloned().unwrap_or_default();
    let pick = |states: &[&str]| -> Vec<Value> {
        steps
            .iter()
            .filter(|s| states.contains(&s["state"].as_str().unwrap_or("")))
            .take(LIST_ITEMS)
            .map(|s| s["title"].clone())
            .collect()
    };
    let evidence: Vec<Value> = steps
        .iter()
        .flat_map(|s| s["evidence"].as_array().cloned().unwrap_or_default())
        .take(LIST_ITEMS)
        .map(|e| json!({"kind": e["kind"], "reference": e["reference"], "verified": e["verified"]}))
        .collect();
    body.insert("verified".into(), json!(pick(&["verified"])));
    body.insert("unverified_claims".into(), json!(pick(&["claimed"])));
    body.insert(
        "remaining".into(),
        json!(pick(&["pending", "stale", "invalidated"])),
    );
    body.insert("evidence".into(), json!(evidence));
    for k in ["next_action", "blockers", "decisions", "continuation"] {
        body.insert(k.into(), snap[k].clone());
    }
    body.insert(
        "artifacts".into(),
        json!(snap["artifacts"].as_array().map_or_default(|a| {
            a.iter()
                .take(LIST_ITEMS)
                .map(|x| x["path"].clone())
                .collect::<Vec<_>>()
        })),
    );
    body.insert("repository".into(), snap["repo"].clone());
    body.insert("checkpoint_revision".into(), snap["revision"].clone());
}

#[derive(sqlx::FromRow)]
struct ExecRow {
    id: String,
    crew_id: String,
    crew_name: String,
    project_id: String,
    task_ref: Option<String>,
    state: String,
    outcome_code: Option<String>,
    side_effects: String,
    provider_requests: i64,
    input_tokens: i64,
    output_tokens: i64,
    usage_basis: String,
    fallback_used: bool,
    started_at: Option<i64>,
    finished_at: i64,
}

struct Kind {
    report_type: &'static str,
    severity: &'static str,
    escalation: Option<&'static str>,
}

/// What an execution's outcome is, from its state, outcome code and the checkpoint it ended with.
fn classify(e: &ExecRow, continuation: &str) -> Kind {
    let failed = matches!(e.state.as_str(), "failed" | "interrupted");
    let code = e.outcome_code.as_deref().unwrap_or("");
    let budget = code.contains("BUDGET") || code.contains("LIMIT");
    let blocked = failed || matches!(continuation, "blocked" | "recovery_required");
    Kind {
        report_type: if blocked {
            "blocker"
        } else if e.task_ref.is_none() {
            // no Task: the execution itself is the working session
            "shift_end"
        } else {
            "progress"
        },
        severity: if failed {
            "error"
        } else if blocked || budget {
            "warning"
        } else {
            "info"
        },
        escalation: if failed && e.side_effects == "possible" {
            Some("ambiguous_side_effects")
        } else if budget {
            Some("budget_exhausted")
        } else if failed && (code.contains("DENIED") || code.contains("AUTH")) {
            Some("authorization_failure")
        } else if e.state == "interrupted" || continuation == "recovery_required" {
            Some("recovery_review")
        } else {
            None
        },
    }
}

pub(super) async fn execution_reports(
    pool: &SqlitePool,
    since: i64,
    await_settlement: bool,
) -> Result<Vec<String>> {
    // A Task execution is reported once its progress has been settled, so the report carries the checkpoint it ended
    // with (a Task that no longer exists is reported without one).
    let rows: Vec<ExecRow> = sqlx::query_as(
        "SELECT e.id,e.crew_id,e.crew_name,e.project_id,e.task_ref,e.state,e.outcome_code,e.side_effects,e.provider_requests,
                e.input_tokens,e.output_tokens,e.usage_basis,e.fallback_used,e.started_at,e.finished_at
         FROM crew_executions e
         WHERE e.finished_at >= ?1 AND e.state IN ('completed','failed','cancelled','interrupted')
           AND NOT EXISTS (SELECT 1 FROM crew_reports r WHERE r.dedupe_key = 'exec:' || e.id)
           AND (?3 = 0 OR e.task_ref IS NULL
                OR NOT EXISTS (SELECT 1 FROM roadmap_tasks t WHERE t.id = e.task_ref)
                OR EXISTS (SELECT 1 FROM task_progress_revisions p WHERE p.execution_id = e.id AND p.boundary IN ('execution_end','budget')))
         ORDER BY e.finished_at LIMIT ?2",
    )
    .bind(since)
    .bind(BATCH)
    .bind(await_settlement)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for e in rows {
        let mut c = pool.acquire().await?;
        let mut body = Map::new();
        let mut title = format!("Execution {}", e.state);
        let mut revision = None;
        let mut snap = Value::Null;
        if let Some(t) = &e.task_ref {
            let (name, facts) = task_facts(&mut c, t).await?;
            if !name.is_empty() {
                title = clip(&name, 160);
            }
            body.insert("task".into(), facts);
            let s: Option<(i64, String)> = sqlx::query_as(
                "SELECT revision,snapshot_json FROM task_progress_revisions WHERE execution_id=? AND boundary IN ('execution_end','budget') ORDER BY revision DESC LIMIT 1",
            )
            .bind(&e.id)
            .fetch_optional(&mut *c)
            .await?;
            if let Some((r, j)) = s {
                revision = Some(r);
                snap = serde_json::from_str(&j).unwrap_or_default();
                progress_facts(&snap, &mut body);
            }
        }
        drop(c);
        let kind = classify(&e, snap["continuation"].as_str().unwrap_or(""));
        body.insert(
            "outcome".into(),
            json!({"state": e.state, "code": e.outcome_code, "side_effects": e.side_effects, "fallback_used": e.fallback_used}),
        );
        body.insert(
            "duration_ms".into(),
            json!(e.started_at.map(|s| (e.finished_at - s).max(0))),
        );
        body.insert(
            "usage".into(),
            json!({"requests": e.provider_requests, "input_tokens": e.input_tokens, "output_tokens": e.output_tokens, "basis": e.usage_basis}),
        );
        // there is no reliable price for a Crew execution: unknown is never zero
        body.insert("cost".into(), Value::Null);
        let id = insert(
            pool,
            Draft {
                dedupe: format!("exec:{}", e.id),
                source: "execution",
                report_type: kind.report_type,
                severity: kind.severity,
                author: e.crew_id,
                author_name: e.crew_name,
                project_id: Some(e.project_id),
                task_id: e.task_ref,
                execution_id: Some(e.id),
                source_ref: None,
                progress_revision: revision,
                period: e.started_at.map(|s| (s, e.finished_at)),
                title,
                body: Value::Object(body),
                escalation: kind.escalation,
                created_at: e.finished_at,
            },
        )
        .await?;
        out.extend(id);
    }
    Ok(out)
}

/// A Task whose every step is verified: one completion report per set of requirements, with the Task's own total usage.
pub(super) async fn completion_reports(pool: &SqlitePool, since: i64) -> Result<Vec<String>> {
    let rows: Vec<(String, String, String, i64, String, i64, String)> = sqlx::query_as(
        "SELECT p.task_id,p.project_id,m.id,p.revision,p.requirements_digest,p.updated_at,m.name
         FROM task_progress p JOIN crew_members m ON m.id = COALESCE(p.crew_id,
             (SELECT crew_id FROM crew_executions WHERE task_ref = p.task_id ORDER BY created_at DESC LIMIT 1),
             (SELECT assignee_crew_id FROM roadmap_tasks WHERE id = p.task_id))
         WHERE p.continuation = 'complete' AND p.updated_at >= ?1
           AND NOT EXISTS (SELECT 1 FROM crew_reports r WHERE r.dedupe_key = 'done:' || p.task_id || ':' || p.requirements_digest)
         ORDER BY p.updated_at LIMIT ?2",
    )
    .bind(since)
    .bind(BATCH)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for (task, project, crew, revision, digest, at, name) in rows {
        let mut c = pool.acquire().await?;
        let mut body = Map::new();
        let (title, facts) = task_facts(&mut c, &task).await?;
        body.insert("task".into(), facts);
        let snap: Option<String> = sqlx::query_scalar(
            "SELECT snapshot_json FROM task_progress_revisions WHERE task_id=? AND revision=?",
        )
        .bind(&task)
        .bind(revision)
        .fetch_optional(&mut *c)
        .await?;
        if let Some(j) = snap {
            progress_facts(&serde_json::from_str(&j).unwrap_or_default(), &mut body);
        }
        let execs: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM crew_executions WHERE task_ref=? ORDER BY created_at DESC LIMIT 30",
        )
        .bind(&task)
        .fetch_all(&mut *c)
        .await?;
        let usage: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*),COALESCE(SUM(provider_requests),0),COALESCE(SUM(input_tokens),0),COALESCE(SUM(output_tokens),0),
                    COALESCE(SUM(usage_basis<>'measured'),0) FROM crew_executions WHERE task_ref=?",
        )
        .bind(&task)
        .fetch_one(&mut *c)
        .await?;
        drop(c);
        body.insert("executions".into(), json!(execs));
        body.insert(
            "task_usage".into(),
            json!({"executions": usage.0, "requests": usage.1, "input_tokens": usage.2, "output_tokens": usage.3, "not_fully_measured": usage.4}),
        );
        body.insert("cost".into(), Value::Null);
        let id = insert(
            pool,
            Draft {
                dedupe: format!("done:{task}:{digest}"),
                source: "task",
                report_type: "completion",
                severity: "info",
                author: crew,
                author_name: name,
                project_id: Some(project),
                task_id: Some(task),
                execution_id: None,
                source_ref: None,
                progress_revision: Some(revision),
                period: None,
                title: if title.is_empty() {
                    "Task completed".into()
                } else {
                    title
                },
                body: Value::Object(body),
                escalation: None,
                created_at: at,
            },
        )
        .await?;
        out.extend(id);
    }
    Ok(out)
}

/// A finished working period with automatic work. Lists the executions; their usage stays counted once, in their own
/// reports.
pub(super) async fn period_reports(pool: &SqlitePool, since: i64, now: i64) -> Result<Vec<String>> {
    let rows: Vec<(String, i64, i64, String)> = sqlx::query_as(
        "SELECT DISTINCT l.crew_id,l.period_start,l.period_end,m.name
         FROM crew_budget_ledger l JOIN crew_members m ON m.id = l.crew_id
         JOIN crew_dispatch_intents i ON i.id = l.intent_id
         WHERE l.period_end <= ?1 AND l.period_end >= ?2 AND i.execution_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM crew_reports r WHERE r.dedupe_key = 'shift:' || l.crew_id || ':' || l.period_start)
           AND NOT EXISTS (SELECT 1 FROM crew_dispatch_intents p WHERE p.crew_id = l.crew_id AND p.state IN ('pending','dispatched') AND p.settled_at IS NULL)
         ORDER BY l.period_end LIMIT ?3",
    )
    .bind(now)
    .bind(since)
    .bind(BATCH)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for (crew, start, end, name) in rows {
        let execs: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT e.id,e.task_ref,e.state,e.project_id FROM crew_executions e
             JOIN crew_dispatch_intents i ON i.execution_id = e.id
             JOIN crew_budget_ledger l ON l.intent_id = i.id
             WHERE l.crew_id=? AND l.period_start=? ORDER BY e.created_at LIMIT 100",
        )
        .bind(&crew)
        .bind(start)
        .fetch_all(pool)
        .await?;
        let projects: HashSet<&str> = execs.iter().map(|e| e.3.as_str()).collect();
        let project = (projects.len() == 1).then(|| execs[0].3.clone());
        let mut tasks: BTreeMap<String, Value> = BTreeMap::new();
        let mut c = pool.acquire().await?;
        for (_, task, _, _) in &execs {
            let Some(t) = task else { continue };
            let p: Option<(String, Option<String>, i64)> = sqlx::query_as(
                "SELECT continuation,next_action,checkpoint_revision FROM task_progress WHERE task_id=?",
            )
            .bind(t)
            .fetch_optional(&mut *c)
            .await?;
            let (title, _) = task_facts(&mut c, t).await?;
            tasks.insert(t.clone(), json!({"task_id": t, "title": title, "continuation": p.as_ref().map(|p| &p.0), "next_action": p.as_ref().and_then(|p| p.1.as_ref()), "checkpoint_revision": p.as_ref().map(|p| p.2)}));
        }
        drop(c);
        let body = json!({
            "executions": execs.iter().map(|e| json!({"id": e.0, "task_id": e.1, "state": e.2})).collect::<Vec<_>>(),
            "tasks": tasks.into_values().collect::<Vec<_>>(),
        });
        let id = insert(
            pool,
            Draft {
                dedupe: format!("shift:{crew}:{start}"),
                source: "period",
                report_type: "shift_end",
                severity: "info",
                author: crew,
                author_name: name,
                project_id: project,
                task_id: None,
                execution_id: None,
                source_ref: None,
                progress_revision: None,
                period: Some((start, end)),
                title: "End of working period".into(),
                body,
                escalation: None,
                created_at: end,
            },
        )
        .await?;
        out.extend(id);
    }
    Ok(out)
}

/// (id, recruiter, execution, project, profile, justification, created, recruiter name)
type RequestRow = (String, String, String, String, String, String, i64, String);

/// The recruitment request itself stays authoritative; the report only points at it.
pub(super) async fn approval_reports(pool: &SqlitePool, since: i64) -> Result<Vec<String>> {
    let rows: Vec<RequestRow> = sqlx::query_as(
        "SELECT q.id,q.recruiter_crew_id,q.execution_id,q.project_id,q.profile_json,q.justification,q.created_at,m.name
         FROM recruitment_requests q JOIN crew_members m ON m.id = q.recruiter_crew_id
         WHERE q.created_at >= ?1 AND NOT EXISTS (SELECT 1 FROM crew_reports r WHERE r.dedupe_key = 'recruit:' || q.id)
         ORDER BY q.created_at LIMIT ?2",
    )
    .bind(since)
    .bind(BATCH)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for (request, crew, execution, project, profile, why, at, name) in rows {
        let profile: Value = serde_json::from_str(&profile).unwrap_or_default();
        let proposed = profile["name"].as_str().unwrap_or("").to_owned();
        let id = insert(
            pool,
            Draft {
                dedupe: format!("recruit:{request}"),
                source: "recruitment",
                report_type: "approval_request",
                severity: "warning",
                author: crew,
                author_name: name,
                project_id: Some(project),
                task_id: None,
                execution_id: Some(execution),
                source_ref: Some(request),
                progress_revision: None,
                period: None,
                title: format!("Recruitment approval: {proposed}"),
                body: json!({"proposed_name": proposed, "justification": clip(&why, 600)}),
                escalation: Some("owner_approval"),
                created_at: at,
            },
        )
        .await?;
        out.extend(id);
    }
    Ok(out)
}
