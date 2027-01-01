//! Owner-only projection. Never load payloads, raw errors, lease owners or checkpoints.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, RequestId, Response, Serialize,
    State, err, now_ms, owner,
};
use crate::crew_exec::runner::exec_root;
use std::collections::HashMap;

#[derive(Serialize, sqlx::FromRow)]
struct Signal {
    id: String,
    status: String,
    attempts: i64,
    max_attempts: i64,
    updated_at: i64,
    lease_expires_at: Option<i64>,
}

pub(super) async fn incidents(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let rows = sqlx::query_as::<_, Signal>(
        "SELECT id, CASE WHEN status='running' THEN 'lease_expired' ELSE status END status,
         attempts, max_attempts, updated_at, lease_expires_at
         FROM execution_jobs WHERE status IN ('failed','paused')
         OR (status='running' AND lease_expires_at <= ?)
         ORDER BY updated_at DESC, id DESC LIMIT 200",
    )
    .bind(now_ms())
    .fetch_all(state.auth.pool())
    .await;
    match rows {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Log {
    sequence: String,
    job_id: String,
    status: String,
    attempts: i64,
    occurred_at: i64,
    crew_id: Option<String>,
    crew_name: Option<String>,
}

pub(super) async fn logs(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    super::Path(project): super::Path<String>,
    super::Query(q): super::Query<super::usage::CrewFilter>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Log>(
        "SELECT CAST(l.sequence AS TEXT) sequence,l.job_id,l.status,l.attempts,l.occurred_at,c.crew_id,c.crew_name
         FROM execution_logs l LEFT JOIN crew_executions c ON c.job_id=l.job_id
         WHERE l.project_id=?1 AND (?2 IS NULL OR c.crew_id=?2) ORDER BY l.sequence DESC LIMIT 200",
    )
    .bind(project)
    .bind(q.crew)
    .fetch_all(state.auth.pool())
    .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Resources {
    database_bytes: i64,
    queued: i64,
    running: i64,
    paused: i64,
    sampled_at: i64,
    #[sqlx(skip)]
    engines: Vec<EngineUse>,
}

/// What one running Engine uses right now (its whole process group). Values are absent when the host cannot report them.
#[derive(Serialize)]
struct EngineUse {
    execution_id: String,
    crew_name: String,
    engine_kind: String,
    processes: Option<u32>,
    memory_bytes: Option<u64>,
    cpu_percent: Option<f64>,
}

/// `(processes, resident bytes, CPU %)` per process group, from `ps` (macOS and Linux procps). No shell.
fn group_usage(ps: &str) -> HashMap<u32, (u32, u64, f64)> {
    let mut out: HashMap<u32, (u32, u64, f64)> = HashMap::new();
    for line in ps.lines() {
        let mut f = line.split_whitespace();
        let (Some(group), Some(rss), Some(cpu)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        if let (Ok(group), Ok(kib), Ok(cpu)) = (
            group.parse::<u32>(),
            rss.parse::<u64>(),
            cpu.replace(',', ".").parse::<f64>(),
        ) {
            let e = out.entry(group).or_default();
            *e = (e.0 + 1, e.1 + kib * 1024, e.2 + cpu);
        }
    }
    out
}

async fn engines(state: &DocumentRouteState) -> Vec<EngineUse> {
    let running: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id,crew_name,engine_kind FROM crew_executions WHERE state='running' ORDER BY started_at,id LIMIT 50",
    )
    .fetch_all(state.auth.pool())
    .await
    .unwrap_or_default();
    // nothing is sampled while nothing runs
    let (false, Some(data)) = (running.is_empty(), state.hub.data_dir()) else {
        return Vec::new();
    };
    let usage = tokio::process::Command::new("ps")
        .args(["-A", "-o", "pgid=,rss=,pcpu="])
        .env("LC_ALL", "C")
        .kill_on_drop(true)
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map_or_else(HashMap::new, |o| {
            group_usage(&String::from_utf8_lossy(&o.stdout))
        });
    running
        .into_iter()
        .map(|(execution_id, crew_name, engine_kind)| {
            let used = std::fs::read_to_string(exec_root(data).join(&execution_id).join("pgid"))
                .ok()
                .and_then(|r| r.lines().next()?.trim().parse::<u32>().ok())
                .and_then(|group| usage.get(&group).copied());
            EngineUse {
                execution_id,
                crew_name,
                engine_kind,
                processes: used.map(|u| u.0),
                memory_bytes: used.map(|u| u.1),
                cpu_percent: used.map(|u| u.2),
            }
        })
        .collect()
}

pub(super) async fn resources(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Resources>(
        "SELECT (SELECT page_count * page_size FROM pragma_page_count, pragma_page_size) database_bytes,
         count(*) FILTER (WHERE status='queued') queued,
         count(*) FILTER (WHERE status='running') running,
         count(*) FILTER (WHERE status='paused') paused, ? sampled_at
         FROM execution_jobs WHERE status IN ('queued','running','paused')",
    ).bind(now_ms()).fetch_one(state.auth.pool()).await {
        Ok(mut row) => {
            row.engines = engines(&state).await;
            Json(row).into_response()
        }
        Err(e)=>err(&e.into(),&req.0),
    }
}

#[cfg(test)]
mod tests {
    use super::group_usage;

    #[test]
    fn usage_is_summed_per_process_group_and_odd_lines_are_ignored() {
        let u = group_usage("  7  1024  1.5\n  7  2048  0,5\n  9     4  0.0\nbad line\n");
        assert_eq!(u[&7], (2, 3 * 1024 * 1024, 2.0));
        assert_eq!(u[&9], (1, 4096, 0.0));
        assert_eq!(u.len(), 2);
    }
}
