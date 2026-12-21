//! Roadmap publication and optimistic edits of the live milestone graph.
use crate::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, types::Json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub owner: String,
    pub start: String,
    pub end: String,
    pub dep: String,
    pub requirement: String,
    pub criteria: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Phase {
    pub id: String,
    pub name: String,
    pub goal: String,
    pub details: Details,
    pub tasks: Vec<String>,
}
#[derive(Serialize, sqlx::FromRow)]
pub struct Publication {
    pub version: i64,
    pub prd_id: String,
    pub published_at: i64,
    pub phases: Json<Vec<Phase>>,
}
#[derive(Serialize)]
pub struct Plan {
    pub token: String,
    pub approved: Option<String>,
    pub phases: Vec<Phase>,
    pub history: Vec<Publication>,
    pub draft: bool,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Edit { token: String, phase: Box<Phase> },
    Move { token: String, id: String, up: bool },
    Publish { token: String },
}

type Row = (String, String, String, Option<Json<Details>>, i64);
async fn load(c: &mut SqliteConnection, p: &str) -> Result<Plan> {
    let approved:Option<String>=sqlx::query_scalar("SELECT (SELECT v.id FROM prd_versions v JOIN prd_documents d ON d.id=v.document_id WHERE d.project_id=projects.id AND v.approved_at IS NOT NULL ORDER BY v.version_no DESC LIMIT 1) FROM projects WHERE id=?").bind(p).fetch_optional(&mut *c).await?.ok_or_else(||StoreError::NotFound("project".into()))?;
    let history:Vec<Publication>=sqlx::query_as("SELECT version,prd_id,published_at,phases FROM roadmap_publications WHERE project_id=? ORDER BY version DESC").bind(p).fetch_all(&mut *c).await?;
    let mut links = std::collections::BTreeMap::<String, Vec<String>>::new();
    let assignments:Vec<(String,String)>=sqlx::query_as("SELECT milestone_id,id FROM roadmap_tasks WHERE project_id=? AND milestone_id IS NOT NULL ORDER BY id").bind(p).fetch_all(&mut *c).await?;
    for (m, t) in assignments {
        links.entry(m).or_default().push(t);
    }

    let rows:Vec<Row>=sqlx::query_as("SELECT m.id,m.title,coalesce(m.description,''),d.details,m.row_version FROM roadmap_milestones m LEFT JOIN roadmap_details d ON d.milestone_id=m.id WHERE m.project_id=? ORDER BY m.position,m.title,m.id").bind(p).fetch_all(&mut *c).await?;
    let token = format!(
        "{:x}",
        Sha256::digest(
            serde_json::to_vec(&(p, &approved, history.len(), &rows, &links))
                .map_err(|_| StoreError::Config("plan encoding".into()))?
        )
    );
    let phases = rows
        .into_iter()
        .map(|(id, name, goal, d, _)| Phase {
            tasks: links.remove(&id).unwrap_or_default(),
            id,
            name,
            goal,
            details: d.unwrap_or_default().0,
        })
        .collect::<Vec<_>>();
    let draft = history
        .first()
        .is_none_or(|h| h.phases.0 != phases || Some(&h.prd_id) != approved.as_ref());
    Ok(Plan {
        token,
        approved,
        phases,
        history,
        draft,
    })
}
/// Read a consistent project snapshot.
/// # Errors
/// Returns storage or scope errors.
pub async fn read(c: &mut SqliteConnection, p: &str) -> Result<Plan> {
    let mut tx = c.begin().await?;
    let result = load(&mut tx, p).await?;
    tx.commit().await?;
    Ok(result)
}
fn invalid() -> StoreError {
    StoreError::Invalid("invalid milestone or dependency".into())
}
fn valid_date(s: &str) -> bool {
    if s.len() != 10
        || !s.is_ascii()
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || !s.replace('-', "").bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let y = s[..4].parse::<u32>().unwrap_or_default();
    let m = s[5..7].parse::<usize>().unwrap_or_default();
    let d = s[8..].parse::<u32>().unwrap_or_default();
    (2020..=2045).contains(&y)
        && (1..=12).contains(&m)
        && (1..=[
            31,
            28 + u32::from(y.is_multiple_of(4)),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ][m - 1])
            .contains(&d)
}
fn validate(a: &Phase) -> Result<()> {
    let d = &a.details;
    if a.name.chars().count() > 100
        || [&a.name, &a.goal, &d.requirement, &d.criteria]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 10000)
        || d.owner.len() > 128
        || (!d.start.is_empty() || !d.end.is_empty())
            && (!valid_date(&d.start) || !valid_date(&d.end) || d.start > d.end)
    {
        return Err(invalid());
    }
    Ok(())
}

// Validate each chain once, substituting an edited node before any writes.
fn graph<'a>(rows: &'a [Phase], edit: Option<&'a Phase>) -> Result<()> {
    let edges: HashMap<&str, &str> = rows
        .iter()
        .chain(edit)
        .map(|a| (a.id.as_str(), a.details.dep.as_str()))
        .collect();
    let mut done = HashSet::new();
    for (&id, &dep) in &edges {
        if done.contains(id) {
            continue;
        }
        let mut path = HashSet::from([id]);
        let mut next = dep;
        while !next.is_empty() && !done.contains(next) {
            if !path.insert(next) {
                return Err(invalid());
            }
            next = edges.get(next).ok_or_else(invalid)?;
        }
        done.extend(path);
    }
    Ok(())
}
async fn edit(
    c: &mut SqliteConnection,
    p: &str,
    rows: &[Phase],
    mut a: Phase,
    now: i64,
) -> Result<()> {
    validate(&a)?;
    graph(rows, Some(&a))?;
    let old = if a.id.is_empty() {
        a.id = format!("ms_{}", uuid::Uuid::new_v4().simple());
        sqlx::query("INSERT INTO roadmap_milestones(id,project_id,title,description,position,status,created_at,updated_at) SELECT ?,?,?,?,coalesce(max(position),0)+1,'planned',?,? FROM roadmap_milestones WHERE project_id=?").bind(&a.id).bind(p).bind(&a.name).bind(&a.goal).bind(now).bind(now).bind(p).execute(&mut *c).await?;
        &[][..]
    } else {
        let prev = rows.iter().find(|x| x.id == a.id).ok_or_else(invalid)?;
        sqlx::query("UPDATE roadmap_milestones SET title=?,description=?,updated_at=?,row_version=row_version+1 WHERE id=? AND project_id=?").bind(&a.name).bind(&a.goal).bind(now).bind(&a.id).bind(p).execute(&mut *c).await?;
        prev.tasks.as_slice()
    };
    sqlx::query("INSERT INTO roadmap_details VALUES(?,?) ON CONFLICT(milestone_id) DO UPDATE SET details=excluded.details").bind(&a.id).bind(Json(&a.details)).execute(&mut *c).await?;
    let selected: HashSet<_> = a.tasks.iter().collect();
    if selected.len() != a.tasks.len() {
        return Err(invalid());
    }
    let before: HashSet<_> = old.iter().collect();
    for task in selected.symmetric_difference(&before) {
        let target = selected.contains(task).then_some(&a.id);
        let n=sqlx::query("UPDATE roadmap_tasks SET milestone_id=?,updated_at=?,row_version=row_version+1 WHERE id=? AND project_id=?").bind(target).bind(now).bind(*task).bind(p).execute(&mut *c).await?;
        if n.rows_affected() != 1 {
            return Err(invalid());
        }
    }
    Ok(())
}
/// Apply exactly one reviewed command under the SQLite writer lock.
/// # Errors
/// Rejects stale revisions, missing approval and invalid graph changes.
pub async fn change(c: &mut SqliteConnection, p: &str, input: Change, now: i64) -> Result<Plan> {
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    let mut plan = load(&mut tx, p).await?;
    let token = match &input {
        Change::Edit { token, .. } | Change::Move { token, .. } | Change::Publish { token } => {
            token
        }
    };
    let prd = plan
        .approved
        .as_ref()
        .filter(|_| token == &plan.token)
        .ok_or_else(|| StoreError::Conflict("approval or roadmap changed".into()))?;
    match input {
        Change::Edit { phase, .. } => edit(&mut tx, p, &plan.phases, *phase, now).await?,
        Change::Publish { .. } => {
            if !plan.draft || plan.phases.is_empty() {
                return Err(invalid());
            }
            for phase in &plan.phases {
                validate(phase)?;
            }
            graph(&plan.phases, None)?;
            sqlx::query("INSERT INTO roadmap_publications VALUES(?,?,?,?,?)")
                .bind(p)
                .bind(plan.history.first().map_or(1, |h| h.version + 1))
                .bind(prd)
                .bind(Json(&plan.phases))
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        Change::Move { id, up, .. } => {
            let i = plan
                .phases
                .iter()
                .position(|x| x.id == id)
                .ok_or_else(invalid)?;
            let j = i
                .checked_add_signed(if up { -1 } else { 1 })
                .filter(|j| *j < plan.phases.len())
                .ok_or_else(invalid)?;
            plan.phases.swap(i, j);
            for (pos, m) in plan.phases.iter().enumerate() {
                sqlx::query("UPDATE roadmap_milestones SET position=?,updated_at=?,row_version=row_version+1 WHERE project_id=? AND id=?").bind(i64::try_from(pos).map_err(|_|invalid())?).bind(now).bind(p).bind(&m.id).execute(&mut *tx).await?;
            }
        }
    }
    let result = load(&mut tx, p).await?;
    tx.commit().await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PRD_SECTION_KEYS, PrdRepository, RoadmapRepository, Store};
    fn phase(name: &str, dep: &str) -> Phase {
        Phase {
            id: String::new(),
            name: name.into(),
            goal: "Release".into(),
            tasks: vec![],
            details: Details {
                start: "2028-02-29".into(),
                end: "2028-03-01".into(),
                requirement: "REQ1".into(),
                criteria: "Test".into(),
                dep: dep.into(),
                owner: String::new(),
            },
        }
    }
    fn save(plan: &Plan, a: Phase) -> Change {
        Change::Edit {
            token: plan.token.clone(),
            phase: Box::new(a),
        }
    }
    #[tokio::test]
    async fn publication_is_scoped_immutable_and_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("planning.sqlite"))
            .await
            .unwrap();
        let mut c = store.pool.acquire().await.unwrap();
        for p in ["a", "b"] {
            sqlx::query("INSERT INTO projects (id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES (?1,?1,?1,'active','ready',?1,'not_configured',1,1)").bind(p).execute(&mut *c).await.unwrap();
            RoadmapRepository
                .create_task(
                    &mut c,
                    p,
                    p,
                    None,
                    p,
                    None,
                    "backlog",
                    "medium",
                    &serde_json::json!([]),
                    1,
                )
                .await
                .unwrap();
        }
        let initial = read(&mut c, "a").await.unwrap();
        assert!(
            change(&mut c, "a", save(&initial, phase("A", "")), 1)
                .await
                .is_err()
        );
        let doc = PrdRepository
            .get_or_create(&mut c, "a", "PRD", 1)
            .await
            .unwrap();
        let data = PRD_SECTION_KEYS
            .iter()
            .map(|key| ((*key).to_owned(), serde_json::json!("ok")))
            .collect();
        let v = PrdRepository
            .create_version(&mut c, &doc.id, &data, "manual", 2)
            .await
            .unwrap();
        PrdRepository
            .approve(&mut c, &doc.id, &v.id, 3)
            .await
            .unwrap();
        let base = read(&mut c, "a").await.unwrap();
        let mut a = phase("A", "");
        a.tasks = vec!["b".into()];
        assert!(
            change(&mut c, "a", save(&base, a.clone()), 4)
                .await
                .is_err()
        );
        assert_eq!(read(&mut c, "a").await.unwrap().phases, Vec::<Phase>::new());
        a.tasks = vec!["a".into()];
        let first = change(&mut c, "a", save(&base, a.clone()), 5)
            .await
            .unwrap();
        assert!(matches!(
            change(&mut c, "a", save(&base, a), 6).await,
            Err(StoreError::Conflict(_))
        ));
        let second = change(
            &mut c,
            "a",
            save(&first, phase("B", &first.phases[0].id)),
            7,
        )
        .await
        .unwrap();
        let mut cycle = second.phases[0].clone();
        cycle.details.dep.clone_from(&second.phases[1].id);
        assert!(change(&mut c, "a", save(&second, cycle), 8).await.is_err());
        let published = change(
            &mut c,
            "a",
            Change::Publish {
                token: second.token.clone(),
            },
            9,
        )
        .await
        .unwrap();
        assert!(!published.draft);
        assert_eq!(published.history[0].prd_id, v.id);
        let mut edited = published.phases[0].clone();
        edited.tasks.clear();
        let revised = change(&mut c, "a", save(&published, edited), 10)
            .await
            .unwrap();
        assert!(revised.draft);
        assert_eq!(revised.history[0].phases.0, second.phases);
        assert!(read(&mut c, "b").await.unwrap().history.is_empty());
    }
    #[test]
    fn dates_are_paired_ordered_and_real() {
        for (start, end) in [
            ("2027-02-29", "2027-03-01"),
            ("2027-01-01", ""),
            ("2027-03-02", "2027-03-01"),
            ("2019-01-01", "2020-01-02"),
        ] {
            let mut a = phase("A", "");
            a.details.start = start.into();
            a.details.end = end.into();
            assert!(validate(&a).is_err());
        }
    }
}
