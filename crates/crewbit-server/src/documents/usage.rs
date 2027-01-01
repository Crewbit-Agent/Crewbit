//! Final per-request billing records, never client estimates or checkpoint units.
use super::{
    Connection, Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path,
    Query, RequestId, Response, Serialize, State, StatusCode, err, now_ms, owner,
};
use crewbit_store::StoreError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    confirmed: bool,
    provider: String,
    request_id: String,
    model: String,
    job_id: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: Option<i64>,
    currency: Option<String>,
    occurred_at: i64,
}

impl Receipt {
    fn valid(&self) -> bool {
        let identifier = |s: &str| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        };
        self.confirmed
            && identifier(&self.provider)
            && self.provider == self.provider.to_ascii_lowercase()
            && identifier(&self.request_id)
            && identifier(&self.model)
            && self.job_id.as_deref().is_none_or(identifier)
            && (1..=now_ms()).contains(&self.occurred_at)
            && (0..=1_000_000_000_000).contains(&self.input_tokens)
            && (0..=1_000_000_000_000).contains(&self.output_tokens)
            && matches!(
                (&self.cost_micros, &self.currency),
                (None, None) | (Some(0..=1_000_000_000_000), Some(_))
            )
            && self
                .currency
                .as_ref()
                .is_none_or(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))
    }
}

pub(super) async fn import(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(r): Json<Receipt>,
) -> Response {
    if let Err(response) = owner(&state, &headers, &req.0, true).await {
        return response;
    }
    if !r.valid() {
        return err(&StoreError::Invalid("receipt".into()), &req.0);
    }
    match save(&state, &project, &r).await {
        Ok(true) => StatusCode::CREATED.into_response(),
        Ok(false) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err(&e, &req.0),
    }
}

async fn save(state: &DocumentRouteState, project: &str, r: &Receipt) -> Result<bool, StoreError> {
    let mut c = state.auth.pool().acquire().await?;
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    let scoped: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND
        (?2 IS NULL OR EXISTS(SELECT 1 FROM execution_jobs WHERE project_id=?1 AND id=?2)))",
    )
    .bind(project)
    .bind(&r.job_id)
    .fetch_one(&mut *tx)
    .await?;
    if !scoped {
        return Err(StoreError::NotFound("project or job".into()));
    }
    let inserted = sqlx::query(
        "INSERT INTO usage_events(provider,request_id,project_id,job_id,model,input_tokens,
        output_tokens,cost_micros,currency,occurred_at,pricing_source)
        VALUES(?,?,?,?,?,?,?,?,?,?,'owner_import') ON CONFLICT(provider,request_id) DO NOTHING",
    )
    .bind(&r.provider)
    .bind(&r.request_id)
    .bind(project)
    .bind(&r.job_id)
    .bind(&r.model)
    .bind(r.input_tokens)
    .bind(r.output_tokens)
    .bind(r.cost_micros)
    .bind(&r.currency)
    .bind(r.occurred_at)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !inserted {
        let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM usage_events WHERE provider=? AND request_id=?
          AND project_id=? AND job_id IS ? AND model=? AND input_tokens=? AND output_tokens=?
          AND cost_micros IS ? AND currency IS ? AND occurred_at=? AND pricing_source='owner_import')")
          .bind(&r.provider).bind(&r.request_id).bind(project).bind(&r.job_id).bind(&r.model)
          .bind(r.input_tokens).bind(r.output_tokens).bind(r.cost_micros).bind(&r.currency).bind(r.occurred_at)
          .fetch_one(&mut *tx).await?;
        if !same {
            return Err(StoreError::Conflict("receipt".into()));
        }
    }
    tx.commit().await?;
    Ok(inserted)
}

// Serialize aggregates as decimal strings so JavaScript cannot round them.
#[derive(Serialize, sqlx::FromRow)]
struct Total {
    currency: Option<String>,
    consumed_units: Option<String>,
    input_tokens: String,
    output_tokens: String,
    requests: i64,
    pricing_source: String,
}

pub(super) async fn summary(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Query(q): Query<CrewFilter>,
) -> Response {
    if let Err(response) = owner(&state, &headers, &req.0, false).await {
        return response;
    }
    let result = sqlx::query_as::<_, Total>(
        "SELECT currency,pricing_source,
        CAST(sum(cost_micros) AS TEXT) consumed_units, CAST(sum(input_tokens) AS TEXT) input_tokens,
        CAST(sum(output_tokens) AS TEXT) output_tokens, count(*) requests FROM usage_events
        WHERE project_id=?1 AND (?2 IS NULL OR job_id IN
        (SELECT job_id FROM crew_executions WHERE crew_id=?2 AND project_id=?1))
        GROUP BY currency,pricing_source ORDER BY currency,pricing_source",
    )
    .bind(project)
    .bind(q.crew)
    .fetch_all(state.auth.pool())
    .await;
    match result {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

/// `crew` narrows a project view to one Crew Member. Attribution comes only from `crew_executions`: imported
/// receipts without a Crew execution belong to no Crew Member and are only in the unfiltered totals.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CrewFilter {
    pub(super) crew: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct CrewRef {
    id: String,
    name: String,
}

/// Crew Members with an execution in this project, named as recorded at their latest execution (kept after
/// deletion).
pub(super) async fn crew(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    if let Err(response) = owner(&state, &headers, &req.0, false).await {
        return response;
    }
    // SQLite takes the bare crew_name from the row that supplies max(created_at).
    let result = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT crew_id,crew_name,max(created_at) FROM crew_executions WHERE project_id=?
         GROUP BY crew_id ORDER BY crew_name COLLATE NOCASE,crew_id LIMIT 200",
    )
    .bind(project)
    .fetch_all(state.auth.pool())
    .await;
    match result {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|(id, name, _)| CrewRef { id, name })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}
