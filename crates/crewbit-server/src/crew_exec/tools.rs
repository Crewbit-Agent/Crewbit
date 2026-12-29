//! Crewbit internal tools for an Engine (#186, Slice 3), served over the loopback MCP endpoint of the Brain Gateway.
//!
//! The only credential is the execution token; the acting Crew Member, project and Engine come from the execution
//! record, never from arguments. A tool the Crew Member is not authorised for is neither listed nor executable, and
//! every attempt is recorded. All mutations go through `CrewAuto`, which re-checks authorisation inside the same
//! transaction. There is intentionally no tool that deletes, archives, disables or empties a Skill or Knowledge note.
#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]
use super::{Grant, Hub};
use crewbit_core::agent::engine_caps;
use crewbit_store::repo::crew_auto::{AutoError, Cap, CrewAuto, Ctx};
use crewbit_store::repo::task_progress::{Progress, ReportIn, TaskProgressRepository};
use crewbit_store::{CrewFields, KnowledgeRepository};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering::SeqCst;

const MAX_CALLS: usize = 100;
const MAX_RESULT: usize = 16 * 1024;

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    /// `None` = read-only.
    pub cap: Option<Cap>,
    pub schema: fn() -> Value,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}
fn s(d: &str) -> Value {
    json!({"type": "string", "description": d})
}

#[must_use]
pub fn catalogue() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "crewbit_crew_search",
            description: "Search active Crew Members by name, role or responsibilities.",
            cap: None,
            schema: || obj(json!({"query": s("text to look for")}), &["query"]),
        },
        ToolDef {
            name: "crewbit_crew_inspect",
            description: "Inspect one Crew Member (identity, responsibilities, reporting line, Skills).",
            cap: None,
            schema: || obj(json!({"crew_id": s("id")}), &["crew_id"]),
        },
        ToolDef {
            name: "crewbit_crew_recruit",
            description: "Recruit a new Crew Member within the owner's recruitment policy. Not executed after creation.",
            cap: Some(Cap::Recruit),
            schema: || {
                obj(
                    json!({
            "name": s("unique name"), "role": s("title (no authority)"), "description": s("short description"), "responsibilities": s("what it is responsible for"),
            "objectives": s("objectives"), "instructions": s("instructions"), "engine_integration_id": s("allowed Engine"), "brain_integration_id": s("allowed Brain"),
            "brain_model": s("allowed Model"), "skill_ids": {"type":"array","items":{"type":"string"}}, "manager_id": s("defaults to you; must be you or one of your reports"),
            "justification": s("why this workforce gap exists and why no current member can fill it (>= 10 chars)"), "op_key": s("optional idempotency key")}),
                    &[
                        "name",
                        "responsibilities",
                        "engine_integration_id",
                        "justification",
                    ],
                )
            },
        },
        ToolDef {
            name: "crewbit_skill_search",
            description: "Search Skills by name or description (metadata only).",
            cap: None,
            schema: || obj(json!({"query": s("text")}), &["query"]),
        },
        ToolDef {
            name: "crewbit_skill_inspect",
            description: "Read one Skill's current SKILL.md (bounded) with revision and digest.",
            cap: None,
            schema: || obj(json!({"skill_id": s("id")}), &["skill_id"]),
        },
        ToolDef {
            name: "crewbit_skill_create",
            description: "Create a custom Skill. It is not assigned to anyone and grants nothing.",
            cap: Some(Cap::SkillWrite),
            schema: || {
                obj(
                    json!({"title": s("name"), "description": s("one-line description"), "category": s("category"), "body": s("SKILL.md body"), "op_key": s("optional idempotency key")}),
                    &["title", "description", "category", "body"],
                )
            },
        },
        ToolDef {
            name: "crewbit_skill_update",
            description: "Update a custom Skill as a new revision. Built-in/imported Skills are never modified: a custom derivative is created.",
            cap: Some(Cap::SkillWrite),
            schema: || {
                obj(
                    json!({"skill_id": s("id"), "base_revision": {"type":"integer"}, "title": s("name"), "description": s("description"), "category": s("category"), "body": s("SKILL.md body"), "op_key": s("optional idempotency key")}),
                    &[
                        "skill_id",
                        "base_revision",
                        "title",
                        "description",
                        "category",
                        "body",
                    ],
                )
            },
        },
        ToolDef {
            name: "crewbit_knowledge_search",
            description: "Full-text search of this project's Knowledge.",
            cap: None,
            schema: || obj(json!({"query": s("text")}), &["query"]),
        },
        ToolDef {
            name: "crewbit_knowledge_read",
            description: "Read one project Knowledge note (bounded) with version and digest.",
            cap: None,
            schema: || obj(json!({"note_id": s("id")}), &["note_id"]),
        },
        ToolDef {
            name: "crewbit_knowledge_create",
            description: "Create a Knowledge note in this project.",
            cap: Some(Cap::KnowledgeWrite),
            schema: || {
                obj(
                    json!({"title": s("title"), "markdown": s("content"), "source": s("where this comes from"), "op_key": s("optional idempotency key")}),
                    &["title", "markdown"],
                )
            },
        },
        ToolDef {
            name: "crewbit_knowledge_import",
            description: "Record Knowledge imported from a stated source (content supplied by you; nothing is fetched).",
            cap: Some(Cap::KnowledgeWrite),
            schema: || {
                obj(
                    json!({"title": s("title"), "markdown": s("content"), "source": s("source reference (required)"), "op_key": s("optional idempotency key")}),
                    &["title", "markdown", "source"],
                )
            },
        },
        ToolDef {
            name: "crewbit_knowledge_update",
            description: "Append a new version to a project note (history is kept; stale base, empty or mostly-deleting content is refused).",
            cap: Some(Cap::KnowledgeWrite),
            schema: || {
                obj(
                    json!({"note_id": s("id"), "base_version_no": {"type":"integer"}, "markdown": s("new content"), "op_key": s("optional idempotency key")}),
                    &["note_id", "base_version_no", "markdown"],
                )
            },
        },
        ToolDef {
            name: "crewbit_task_progress_read",
            description: "Read the persisted progress of the Task this execution works on (steps, verified work, blockers, next action).",
            cap: None,
            schema: || obj(json!({}), &[]),
        },
        ToolDef {
            name: "crewbit_task_progress_report",
            description: "Report progress on this execution's Task: steps you finished (with evidence references such as a project file path), remaining steps, blockers, decisions, artifacts and the next action. Reports are claims until Crewbit verifies the evidence.",
            cap: None,
            schema: || {
                obj(
                    json!({
                        "base_revision": {"type": "integer", "description": "revision you last read; a stale one is refused"},
                        "steps": {"type": "array", "items": {"type": "object", "properties": {
                            "id": s("existing step id (omit to add a step)"), "title": s("new step title"), "done": {"type": "boolean"},
                            "evidence": {"type": "array", "items": {"type": "object", "properties": {"kind": {"type": "string", "enum": ["artifact", "commit", "test", "note"]}, "reference": s("file path, commit id or short label")}, "required": ["kind", "reference"]}}
                        }, "required": ["done"]}},
                        "blockers": {"type": "array", "items": s("blocker")},
                        "decisions": {"type": "array", "items": s("decision")},
                        "artifacts": {"type": "array", "items": {"type": "object", "properties": {"path": s("file path inside the project storage"), "step_id": s("step it supports")}, "required": ["path"]}},
                        "next_action": s("recommended next action"), "current_step": s("step id"),
                        "branch": s("task branch"), "commit": s("last commit id"), "base_commit": s("base commit id")
                    }),
                    &[],
                )
            },
        },
        ToolDef {
            name: "crewbit_task_request_completion",
            description: "Ask Crewbit to verify the evidence of the steps you claimed. Only steps whose evidence Crewbit can check itself become verified; the Task is complete only when every step is verified.",
            cap: None,
            schema: || obj(json!({}), &[]),
        },
        ToolDef {
            name: "crewbit_report_redundant_knowledge",
            description: "Compare this project's Knowledge for duplicates/overlap and notify the owner. Changes nothing.",
            cap: Some(Cap::Report),
            schema: || obj(json!({}), &[]),
        },
        ToolDef {
            name: "crewbit_report_redundant_skills",
            description: "Compare Skills for duplicates/overlap and notify the owner. Changes nothing.",
            cap: Some(Cap::Report),
            schema: || obj(json!({}), &[]),
        },
        ToolDef {
            name: "crewbit_report_submit",
            description: "Submit a structured report to the owner's notifications (e.g. a design QA result).",
            cap: Some(Cap::Report),
            schema: || {
                obj(
                    json!({"title": s("short title"), "severity": {"type":"string","enum":["info","warning","error"]}, "summary": s("summary (<= 250 chars)")}),
                    &["title", "summary"],
                )
            },
        },
    ]
}

/// The Task an execution works on, read from the execution record (never from tool arguments).
async fn task_of(hub: &Hub, exec_id: &str) -> Result<String, AutoError> {
    let t: Option<Option<String>> =
        sqlx::query_scalar("SELECT task_ref FROM crew_executions WHERE id=? AND state='running'")
            .bind(exec_id)
            .fetch_optional(&hub.pool)
            .await?;
    t.flatten().ok_or(AutoError::NotFound("NO_TASK"))
}
fn map_store(e: crewbit_store::StoreError) -> AutoError {
    use crewbit_store::StoreError as S;
    match e {
        S::Conflict(c) => AutoError::Conflict(crewbit_store::repo::task_progress::static_code(&c)),
        S::Invalid(c) => AutoError::Invalid(crewbit_store::repo::task_progress::static_code(&c)),
        S::NotFound(_) => AutoError::NotFound("TASK_NOT_FOUND"),
        other => AutoError::Db(other.to_string()),
    }
}
fn progress_json(p: &Progress) -> Value {
    json!({"revision": p.revision, "continuation": p.continuation, "steps": p.steps.iter().map(|s| json!({"id": s.id, "title": s.title, "state": s.state})).collect::<Vec<_>>(),
        "counts": p.counts(), "percent": p.percent(), "current_step": p.current_step, "last_completed_step": p.last_completed_step,
        "next_action": p.next_action, "blockers": p.blockers, "decisions": p.decisions,
        "artifacts": p.artifacts.iter().map(|a| json!({"path": a.path, "step_id": a.step_id})).collect::<Vec<_>>(), "repo": p.repo})
}

fn str_arg(a: &Value, k: &str) -> String {
    a[k].as_str().unwrap_or_default().to_owned()
}
fn key_for(name: &str, a: &Value) -> String {
    a["op_key"]
        .as_str()
        .filter(|k| !k.is_empty() && k.len() <= 80)
        .map_or_else(
            || {
                let mut args = a.clone();
                if let Some(o) = args.as_object_mut() {
                    o.remove("op_key");
                }
                let d = Sha256::digest(format!("{name}{args}").as_bytes());
                format!(
                    "auto:{}",
                    d.iter().take(16).fold(String::new(), |mut x, b| {
                        use std::fmt::Write;
                        let _ = write!(x, "{b:02x}");
                        x
                    })
                )
            },
            |k| format!("k:{k}"),
        )
}

/// Identity of the calling execution, read from the execution record.
async fn context(hub: &Hub, g: &Grant) -> Option<(Ctx, String, String)> {
    let r: Option<(String, String, String)> = sqlx::query_as(
        "SELECT crew_id,project_id,engine_kind FROM crew_executions WHERE id=? AND state='running'",
    )
    .bind(&g.exec_id)
    .fetch_optional(&hub.pool)
    .await
    .ok()?;
    r.map(|(crew_id, project_id, kind)| {
        (
            Ctx {
                execution_id: g.exec_id.clone(),
                crew_id: crew_id.clone(),
                project_id,
            },
            kind,
            crew_id,
        )
    })
}

/// Names of the tools this execution may use right now (listing == permission; unlisted tools are refused).
pub async fn visible(hub: &Hub, g: &Grant) -> Vec<&'static str> {
    let Some((ctx, kind, _)) = context(hub, g).await else {
        return Vec::new();
    };
    let write_ok = engine_caps(&kind, true).autonomous_ops.usable();
    let has_task = task_of(hub, &g.exec_id).await.is_ok();
    let mut out = Vec::new();
    for t in catalogue() {
        if t.name.starts_with("crewbit_task_") && !has_task {
            continue;
        }
        let ok = match t.cap {
            None => true,
            Some(cap) => {
                let Ok(mut c) = hub.pool.acquire().await else {
                    continue;
                };
                write_ok && CrewAuto::authorize(&mut c, &ctx, cap).await.is_ok()
            }
        };
        if ok {
            out.push(t.name);
        }
    }
    out
}

/// Tools that would be available for a Crew Member/Engine/project before an execution exists (used by Context Assembly).
pub async fn planned(
    pool: &sqlx::SqlitePool,
    crew_id: &str,
    engine_kind: &str,
) -> Vec<&'static str> {
    let policy = CrewAuto::policy(pool).await.ok();
    let grants = CrewAuto::grants(pool, crew_id).await.unwrap_or_default();
    let write_ok = engine_caps(engine_kind, true).autonomous_ops.usable()
        && policy.is_some_and(|p| p.autonomy_enabled);
    catalogue()
        .into_iter()
        .filter(|t| match t.cap {
            None | Some(Cap::Read) => true,
            Some(Cap::Recruit) => write_ok && grants.recruit,
            Some(Cap::KnowledgeWrite) => write_ok && grants.knowledge_write,
            Some(Cap::SkillWrite) => write_ok && grants.skill_write,
            Some(Cap::Report) => write_ok && grants.report,
        })
        .map(|t| t.name)
        .collect()
}

pub async fn list(hub: &Hub, g: &Grant) -> Value {
    let names = visible(hub, g).await;
    let tools: Vec<Value> = catalogue()
        .into_iter()
        .filter(|t| names.contains(&t.name))
        .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": (t.schema)()}))
        .collect();
    json!({"tools": tools})
}

async fn notify(
    hub: &Hub,
    kind: &'static str,
    severity: &'static str,
    entity: &str,
    summary: String,
) {
    if let Ok(mut c) = hub.pool.acquire().await {
        let _ = crate::integrations::notifications::raise(
            &mut c,
            &crate::integrations::notifications::Alert {
                kind,
                severity,
                entity_id: entity.to_owned(),
                summary,
                route: false,
            },
            crate::auth::service::now_ms(),
        )
        .await;
    }
}

/// Outcome of a tool call: `(is_error, json)`.
pub async fn call(hub: &Hub, g: &Grant, name: &str, args: &Value) -> (bool, Value) {
    let started = g.tool_calls.fetch_add(1, SeqCst);
    let (is_err, value, target) = run(hub, g, name, args, started).await;
    let mut text = value.to_string();
    if text.len() > MAX_RESULT {
        text = json!({"truncated": true, "note": "result exceeded the response bound; narrow the request"}).to_string();
    }
    let code = value["error"]["code"].as_str().map(str::to_owned);
    let _ = crewbit_store::repo::crew_exec::CrewExecRepository::event(
        &hub.pool,
        &g.exec_id,
        "tool_call",
        &json!({"tool": name, "ok": !is_err, "code": code, "target": target}),
    )
    .await;
    (is_err, serde_json::from_str(&text).unwrap_or(value))
}

fn err(code: &str, message: &str) -> (bool, Value, Value) {
    (
        true,
        json!({"error": {"code": code, "message": message}}),
        Value::Null,
    )
}

#[allow(clippy::too_many_lines)]
async fn run(hub: &Hub, g: &Grant, name: &str, a: &Value, ordinal: usize) -> (bool, Value, Value) {
    if g.is_cancelled() {
        return err("EXECUTION_CANCELLED", "The execution was cancelled.");
    }
    if std::time::Instant::now() >= g.deadline {
        return err("EXECUTION_TIMEOUT", "The execution reached its time limit.");
    }
    if ordinal >= MAX_CALLS {
        return err(
            "TOOL_BUDGET_EXCEEDED",
            "Too many tool calls in this execution.",
        );
    }
    let Some(def) = catalogue().into_iter().find(|t| t.name == name) else {
        return err("TOOL_UNKNOWN", "No such tool.");
    };
    let Some((ctx, kind, crew_id)) = context(hub, g).await else {
        return err("EXECUTION_NOT_ACTIVE", "The execution is not running.");
    };
    if def.cap.is_some() && !engine_caps(&kind, true).autonomous_ops.usable() {
        deny(hub, &ctx, name, "ENGINE_CANNOT_ENFORCE_AUTONOMY").await;
        return err(
            "ENGINE_CANNOT_ENFORCE_AUTONOMY",
            "This Engine cannot enforce the isolation required for autonomous writes.",
        );
    }
    let pool = &hub.pool;
    let key = key_for(name, a);
    let who = async {
        sqlx::query_scalar::<_, String>("SELECT name FROM crew_members WHERE id=?")
            .bind(&crew_id)
            .fetch_one(pool)
            .await
            .unwrap_or_default()
    }
    .await;
    let r: Result<(Value, Value), AutoError> = async {
        match name {
            "crewbit_crew_search" => {
                let q = format!("%{}%", str_arg(a, "query").replace(['%', '_'], ""));
                let rows: Vec<(String, String, String, String, bool)> = sqlx::query_as("SELECT id,name,role,substr(responsibilities,1,300),enabled FROM crew_members WHERE archived_at IS NULL AND (name LIKE ?1 OR role LIKE ?1 OR responsibilities LIKE ?1) ORDER BY name LIMIT 20").bind(q).fetch_all(pool).await?;
                Ok((json!({"crew": rows.iter().map(|r| json!({"id": r.0, "name": r.1, "role": r.2, "responsibilities": r.3, "enabled": r.4})).collect::<Vec<_>>()}), Value::Null))
            }
            "crewbit_crew_inspect" => {
                let d = crewbit_store::CrewRepository::get(pool, &str_arg(a, "crew_id")).await.map_err(|_| AutoError::NotFound("CREW_NOT_FOUND"))?;
                let m = d.member;
                Ok((json!({"id": m.id, "name": m.name, "role": m.role, "description": m.description, "responsibilities": m.responsibilities, "objectives": m.objectives, "manager_id": m.manager_id, "enabled": m.enabled, "recruited_by": m.recruited_by,
                    "skills": d.skills.iter().map(|s| json!({"id": s.skill_id, "name": s.name})).collect::<Vec<_>>(), "direct_reports": d.direct_reports}), json!(m.id)))
            }
            "crewbit_crew_recruit" => {
                let f = CrewFields { name: Some(str_arg(a, "name")), role: a["role"].as_str().map(str::to_owned), description: a["description"].as_str().map(str::to_owned), responsibilities: Some(str_arg(a, "responsibilities")), objectives: a["objectives"].as_str().map(str::to_owned), instructions: a["instructions"].as_str().map(str::to_owned),
                    engine_integration_id: Some(str_arg(a, "engine_integration_id")), brain_integration_id: a["brain_integration_id"].as_str().map(str::to_owned), brain_model: a["brain_model"].as_str().map(str::to_owned), manager_id: a["manager_id"].as_str().map(str::to_owned), ..CrewFields::default() };
                let skills: Vec<String> = a["skill_ids"].as_array().map_or_else(Vec::new, |v| v.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect());
                let v = CrewAuto::recruit(pool, &ctx, &key, &f, &skills, &str_arg(a, "justification")).await?;
                let t = v["crew_id"].clone();
                Ok((v, t))
            }
            "crewbit_skill_search" => {
                let q = format!("%{}%", str_arg(a, "query").replace(['%', '_'], ""));
                let rows: Vec<(String, String, String, String, String, i64)> = sqlx::query_as("SELECT s.id,r.title,substr(r.description,1,200),s.origin,s.category,s.current_revision FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.enabled=1 AND (r.title LIKE ?1 OR r.description LIKE ?1 OR s.slug LIKE ?1) ORDER BY s.slug LIMIT 20").bind(q).fetch_all(pool).await?;
                Ok((json!({"skills": rows.iter().map(|r| json!({"id": r.0, "name": r.1, "description": r.2, "origin": r.3, "category": r.4, "revision": r.5})).collect::<Vec<_>>()}), Value::Null))
            }
            "crewbit_skill_inspect" => {
                let r: Option<(String, i64, String, String, String)> = sqlx::query_as("SELECT s.origin,s.current_revision,r.digest,r.title,substr(r.skill_md,1,8000) FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.id=? AND s.enabled=1").bind(str_arg(a, "skill_id")).fetch_optional(pool).await?;
                let r = r.ok_or(AutoError::NotFound("SKILL_NOT_FOUND"))?;
                Ok((json!({"id": str_arg(a, "skill_id"), "origin": r.0, "revision": r.1, "digest": r.2, "name": r.3, "skill_md": r.4, "untrusted": true}), json!(str_arg(a, "skill_id"))))
            }
            "crewbit_skill_create" => {
                let v = CrewAuto::skill_create(pool, &ctx, &key, &str_arg(a, "title"), &str_arg(a, "description"), &str_arg(a, "category"), &str_arg(a, "body")).await?;
                let t = v["skill_id"].clone();
                Ok((v, t))
            }
            "crewbit_skill_update" => {
                let v = CrewAuto::skill_update(pool, &ctx, &key, &str_arg(a, "skill_id"), a["base_revision"].as_i64().unwrap_or(0), &str_arg(a, "title"), &str_arg(a, "description"), &str_arg(a, "category"), &str_arg(a, "body")).await?;
                let t = v["skill_id"].clone();
                Ok((v, t))
            }
            "crewbit_knowledge_search" => {
                let mut c = pool.acquire().await?;
                let q = str_arg(a, "query");
                let w: Vec<String> = q.split(|ch: char| !ch.is_ascii_alphanumeric()).filter(|x| x.len() >= 2).take(8).map(|x| format!("\"{x}\"")).collect();
                if w.is_empty() {
                    return Err(AutoError::Invalid("QUERY_INVALID"));
                }
                let mut hits = KnowledgeRepository.search(&mut c, &ctx.project_id, &w.join(" OR "), 30).await?;
                // The index holds every version; report each note once, at its newest matching version.
                hits.sort_by(|x, y| x.note_id.cmp(&y.note_id).then(y.version_no.cmp(&x.version_no)));
                hits.dedup_by(|x, y| x.note_id == y.note_id);
                hits.truncate(10);
                Ok((json!({"notes": hits.iter().map(|h| json!({"note_id": h.note_id, "version_no": h.version_no, "title": h.title})).collect::<Vec<_>>()}), Value::Null))
            }
            "crewbit_knowledge_read" => {
                let mut c = pool.acquire().await?;
                let n = KnowledgeRepository.get_note_by_id(&mut c, &str_arg(a, "note_id")).await.map_err(|_| AutoError::NotFound("NOTE_NOT_FOUND"))?;
                if n.project_id.as_deref() != Some(ctx.project_id.as_str()) || n.scope == "library" {
                    return Err(AutoError::Denied("CROSS_PROJECT_DENIED"));
                }
                let v: Option<(String, i64, String, Option<String>)> = sqlx::query_as("SELECT substr(markdown,1,8000),version_no,digest,provenance_json FROM knowledge_versions WHERE note_id=? ORDER BY version_no DESC LIMIT 1").bind(&n.id).fetch_optional(&mut *c).await?;
                let v = v.ok_or(AutoError::NotFound("NOTE_NOT_FOUND"))?;
                Ok((json!({"note_id": n.id, "title": n.title, "source_kind": n.source_kind.as_str(), "version_no": v.1, "digest": v.2, "markdown": v.0, "provenance": v.3.and_then(|p| serde_json::from_str::<Value>(&p).ok()), "untrusted": true}), json!(n.id)))
            }
            "crewbit_knowledge_create" | "crewbit_knowledge_import" => {
                let imported = name == "crewbit_knowledge_import";
                let src = a["source"].as_str();
                if imported && src.is_none_or(|s| s.trim().is_empty()) {
                    return Err(AutoError::Invalid("SOURCE_REQUIRED"));
                }
                let v = CrewAuto::knowledge_create(pool, &ctx, &key, &str_arg(a, "title"), &str_arg(a, "markdown"), src, imported).await?;
                let t = v["note_id"].clone();
                Ok((v, t))
            }
            "crewbit_knowledge_update" => {
                let v = CrewAuto::knowledge_update(pool, &ctx, &key, &str_arg(a, "note_id"), a["base_version_no"].as_i64().unwrap_or(0), &str_arg(a, "markdown")).await?;
                let t = v["note_id"].clone();
                Ok((v, t))
            }
            "crewbit_report_redundant_knowledge" | "crewbit_report_redundant_skills" => {
                let mut c = pool.acquire().await?;
                CrewAuto::authorize(&mut c, &ctx, Cap::Report).await?;
                drop(c);
                let skills = name.ends_with("skills");
                let v = if skills { CrewAuto::redundant_skills(pool, &ctx).await? } else { CrewAuto::redundant_knowledge(pool, &ctx).await? };
                let n = v["findings"].as_array().map_or(0, Vec::len);
                if n > 0 {
                    let (kind, entity) = if skills { ("crew.redundant_skills", "redundancy:skills".to_owned()) } else { ("crew.redundant_knowledge", format!("redundancy:knowledge:{}", ctx.project_id)) };
                    notify(hub, kind, "warning", &entity, format!("{who} found {n} possible redundant {} item pair(s). Review in the owner console; nothing was changed.", if skills { "Skill" } else { "Knowledge" })).await;
                }
                Ok((v, Value::Null))
            }
            "crewbit_report_submit" => {
                let mut c = pool.acquire().await?;
                CrewAuto::authorize(&mut c, &ctx, Cap::Report).await?;
                drop(c);
                let title = str_arg(a, "title");
                let summary = str_arg(a, "summary");
                if title.trim().is_empty() || summary.trim().is_empty() || summary.len() > 250 || crewbit_store::repo::crew_auto::contains_secret(&summary) {
                    return Err(AutoError::Invalid("REPORT_INVALID"));
                }
                let sev = match a["severity"].as_str() { Some("error") => "error", Some("warning") => "warning", _ => "info" };
                notify(hub, "crew.report", sev, &format!("report:{}:{}", crew_id, title.chars().take(40).collect::<String>()), format!("{who}: {} — {}", title.chars().take(60).collect::<String>(), summary)).await;
                Ok((json!({"delivered": "in_app"}), Value::Null))
            }
            "crewbit_task_progress_read" => {
                let task = task_of(hub, &ctx.execution_id).await?;
                let now = crate::auth::service::now_ms();
                let p = TaskProgressRepository::ensure(pool, &task, now).await.map_err(map_store)?;
                Ok((progress_json(&p), json!(task)))
            }
            "crewbit_task_progress_report" => {
                let task = task_of(hub, &ctx.execution_id).await?;
                let mut input: ReportIn = serde_json::from_value(a.clone()).map_err(|_| AutoError::Invalid("PROGRESS_REPORT_INVALID"))?;
                // digests are computed here from the real file; whatever the Model sent is discarded
                if !input.artifacts.is_empty() {
                    let dir = match hub.data_dir() {
                        Some(d) => crate::continuity::project_dir(pool, d, &ctx.project_id).await,
                        None => None,
                    };
                    let Some(dir) = dir else { return Err(AutoError::Invalid("ARTIFACT_UNVERIFIABLE")) };
                    for art in &mut input.artifacts {
                        match crate::continuity::fingerprint(&dir, &art.path) {
                            Ok((d, n)) => {
                                art.digest = Some(d);
                                art.size = Some(n);
                            }
                            Err(crate::continuity::ArtifactState::Missing) => return Err(AutoError::Invalid("ARTIFACT_NOT_FOUND")),
                            Err(_) => return Err(AutoError::Invalid("ARTIFACT_UNVERIFIABLE")),
                        }
                    }
                }
                let now = crate::auth::service::now_ms();
                let p = TaskProgressRepository::report(pool, &task, &crew_id, &ctx.execution_id, a["base_revision"].as_i64(), &input, now).await.map_err(map_store)?;
                Ok((json!({"revision": p.revision, "continuation": p.continuation, "counts": p.counts(), "percent": p.percent(),
                    "note": "Reported steps are claims until Crewbit verifies their evidence."}), json!(task)))
            }
            "crewbit_task_request_completion" => {
                let task = task_of(hub, &ctx.execution_id).await?;
                let now = crate::auth::service::now_ms();
                let p = TaskProgressRepository::ensure(pool, &task, now).await.map_err(map_store)?;
                let dir = match hub.data_dir() {
                    Some(d) => crate::continuity::project_dir(pool, d, &ctx.project_id).await,
                    None => None,
                };
                let mut ok_steps = Vec::new();
                let mut evidence = Vec::new();
                let mut pending = Vec::new();
                for st in p.steps.iter().filter(|s| s.state == "claimed") {
                    let mut verified = false;
                    for e in &st.evidence {
                        if e.kind == "artifact"
                            && let (Some(dir), Some(rec)) = (dir.as_ref(), p.artifacts.iter().find(|x| x.path == e.reference))
                            && crate::continuity::check_artifact(dir, rec) == crate::continuity::ArtifactState::Ok
                            && let Some(d) = &rec.digest
                        {
                            evidence.push((st.id.clone(), e.reference.clone(), d.clone()));
                            verified = true;
                        }
                    }
                    if verified { ok_steps.push(st.id.clone()) } else { pending.push(st.id.clone()) }
                }
                let p = if ok_steps.is_empty() {
                    p
                } else {
                    TaskProgressRepository::verify(pool, &task, &ok_steps, &evidence, false, None, &format!("execution:{}", ctx.execution_id), Some(&ctx.execution_id), now).await.map_err(map_store)?
                };
                Ok((json!({"verified": ok_steps, "pending_owner_or_evidence": pending, "continuation": p.continuation, "counts": p.counts(),
                    "note": "Only evidence Crewbit can check itself (project files) verifies a step; everything else needs the owner."}), json!(task)))
            }
            _ => Err(AutoError::NotFound("TOOL_UNKNOWN")),
        }
    }
    .await;
    match r {
        Ok((v, t)) => {
            if def.cap.is_some() {
                announce(hub, name, &who, &v).await;
            }
            (false, v, t)
        }
        Err(e) => {
            if e.is_denial() {
                deny(hub, &ctx, name, e.code()).await;
                if e.code() == "CREW_LIMIT_REACHED"
                    || e.code() == "RECRUIT_RATE_LIMIT"
                    || e.code() == "RECRUIT_DEPTH_EXCEEDED"
                {
                    notify(
                        hub,
                        "crew.recruit_limit",
                        "warning",
                        &format!("recruit-limit:{crew_id}"),
                        format!("{who}: recruitment refused ({}).", e.code()),
                    )
                    .await;
                } else if name == "crewbit_crew_recruit" {
                    notify(
                        hub,
                        "crew.recruit_rejected",
                        "warning",
                        &format!("recruit-rejected:{crew_id}:{}", e.code()),
                        format!("{who}: recruitment rejected ({}).", e.code()),
                    )
                    .await;
                }
            } else if matches!(e, AutoError::Db(_)) {
                notify(
                    hub,
                    "crew.operation_failed",
                    "error",
                    &format!("op-failed:{crew_id}"),
                    format!("{who}: autonomous operation {name} failed."),
                )
                .await;
            }
            err(e.code(), "The operation was not performed.")
        }
    }
}

async fn deny(hub: &Hub, ctx: &Ctx, tool: &str, code: &str) {
    let _ = crewbit_store::repo::crew_exec::CrewExecRepository::event(
        &hub.pool,
        &ctx.execution_id,
        "unauthorized_operation_rejected",
        &json!({"tool": tool, "code": code}),
    )
    .await;
    notify(
        hub,
        "crew.unauthorized",
        "warning",
        &format!("unauthorized:{}:{tool}", ctx.crew_id),
        format!("A Crew Member's request for {tool} was refused ({code})."),
    )
    .await;
}

async fn announce(hub: &Hub, name: &str, who: &str, v: &Value) {
    let (kind, text, entity) = match name {
        "crewbit_crew_recruit" => (
            "crew.recruited",
            format!(
                "{who} recruited {}.",
                v["name"].as_str().unwrap_or("a Crew Member")
            ),
            v["crew_id"].as_str().unwrap_or_default().to_owned(),
        ),
        "crewbit_knowledge_create" => (
            "knowledge.created",
            format!("{who} created a Knowledge note."),
            v["note_id"].as_str().unwrap_or_default().to_owned(),
        ),
        "crewbit_knowledge_import" => (
            "knowledge.imported",
            format!("{who} imported a Knowledge note."),
            v["note_id"].as_str().unwrap_or_default().to_owned(),
        ),
        "crewbit_knowledge_update" => (
            "knowledge.updated",
            format!("{who} updated a Knowledge note (new version)."),
            v["note_id"].as_str().unwrap_or_default().to_owned(),
        ),
        "crewbit_skill_create" => (
            "skill.created",
            format!("{who} created a custom Skill."),
            v["skill_id"].as_str().unwrap_or_default().to_owned(),
        ),
        "crewbit_skill_update" => (
            "skill.updated",
            format!("{who} updated a Skill (new revision)."),
            v["skill_id"].as_str().unwrap_or_default().to_owned(),
        ),
        _ => return,
    };
    notify(hub, kind, "info", &entity, text).await;
}

/// A tool that is not on the caller's authorised list: refused (and recorded) without being executed. A tool that
/// exists but is not authorised is indistinguishable from an unknown one to the Engine.
pub async fn call_refused(hub: &Hub, g: &Grant, name: &str) -> (bool, Value) {
    g.tool_calls.fetch_add(1, SeqCst);
    if let Some((ctx, _, _)) = context(hub, g).await {
        let known = catalogue().iter().any(|t| t.name == name);
        deny(
            hub,
            &ctx,
            if known { name } else { "unknown" },
            if known {
                "TOOL_NOT_AUTHORISED"
            } else {
                "TOOL_UNKNOWN"
            },
        )
        .await;
    }
    (
        true,
        json!({"error": {"code": "TOOL_NOT_AUTHORISED", "message": "This tool is not available to this Crew Member in this execution."}}),
    )
}
