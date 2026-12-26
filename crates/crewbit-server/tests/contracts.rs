//! Verify real router responses against the checked-in `OpenAPI` schemas.
use axum::body::Body;
use axum::http::{Request, StatusCode};
use crewbit_core::{Config, ErrorCode, FieldError, Problem};
use crewbit_server::{app::HealthResponse, build_router};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn validator(name: &str) -> jsonschema::Validator {
    let mut document: Value = serde_json::from_str(include_str!("../../../contracts/openapi.json"))
        .expect("valid OpenAPI JSON");
    document["$ref"] = json!(format!("#/components/schemas/{name}"));
    jsonschema::validator_for(&document).expect("valid JSON Schema")
}

#[test]
fn health_and_every_problem_variant_match_the_contract() {
    let health = validator("HealthResponse");
    assert!(health.is_valid(&serde_json::to_value(HealthResponse::ok()).unwrap()));
    assert!(!health.is_valid(&json!({"status": "ok", "host": "private"})));
    assert!(!health.is_valid(&json!({"status": "down"})));
    let problem = validator("Problem");
    for code in [
        ErrorCode::InvalidRequest,
        ErrorCode::NotFound,
        ErrorCode::MethodNotAllowed,
        ErrorCode::InternalError,
        ErrorCode::Unauthenticated,
        ErrorCode::Forbidden,
        ErrorCode::SetupRequired,
        ErrorCode::Conflict,
        ErrorCode::TooManyRequests,
        ErrorCode::CsrfFailure,
    ] {
        let value = Problem::from_code(code, "req-contract-1")
            .with_field_errors(vec![FieldError {
                field: "title".into(),
                code: "REQUIRED".into(),
                message: "Required.".into(),
            }])
            .with_retry_after_ms(10);
        problem
            .validate(&serde_json::to_value(value).unwrap())
            .expect("problem conforms");
    }
    assert!(!problem.is_valid(&json!({"code": "NOT_FOUND"})));
    assert!(!problem.is_valid(
        &json!({"code": "UNKNOWN", "message": "", "request_id": "req-1", "retryable": false})
    ));
}

#[tokio::test]
async fn actual_health_and_negative_responses_conform() {
    let config = Config::from_lookup(|_| None).unwrap();
    let app = build_router(&config);
    for (method, path, status, schema, content_type) in [
        (
            "GET",
            "/healthz",
            StatusCode::OK,
            "HealthResponse",
            "application/json",
        ),
        (
            "POST",
            "/healthz",
            StatusCode::METHOD_NOT_ALLOWED,
            "Problem",
            "application/problem+json",
        ),
        (
            "GET",
            "/api",
            StatusCode::NOT_FOUND,
            "Problem",
            "application/problem+json",
        ),
        (
            "GET",
            "/api/",
            StatusCode::NOT_FOUND,
            "Problem",
            "application/problem+json",
        ),
        (
            "GET",
            "/api/v1/missing",
            StatusCode::NOT_FOUND,
            "Problem",
            "application/problem+json",
        ),
        (
            "GET",
            "/readyz",
            StatusCode::NOT_FOUND,
            "Problem",
            "application/problem+json",
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("x-request-id", "contract-1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{method} {path}");
        assert_eq!(response.headers()["content-type"], content_type);
        assert_eq!(response.headers()["x-request-id"], "contract-1");
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        validator(schema).validate(&body).expect("wire contract");
        if schema == "Problem" {
            assert_eq!(body["request_id"], "contract-1");
        }
    }
}

#[tokio::test]
async fn skill_registry_payloads_conform_to_the_contract() {
    use crewbit_store::{SkillFilter, SkillRepository, Store};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("c.db")).await.unwrap();
    let items = SkillRepository::list(&store.pool, &SkillFilter::default())
        .await
        .unwrap();
    assert_eq!(items.len(), 26);
    let summary = validator("SkillSummary");
    for item in &items {
        summary
            .validate(&serde_json::to_value(item).unwrap())
            .expect("summary conforms");
    }
    let detail = SkillRepository::get(&store.pool, "builtin-security-review")
        .await
        .unwrap()
        .unwrap();
    validator("SkillDetail")
        .validate(&serde_json::to_value(&detail).unwrap())
        .expect("detail conforms");
    let counts = SkillRepository::counts(&store.pool).await.unwrap();
    validator("SkillList")
        .validate(&json!({"items": items, "counts": counts, "categories": ["planning"]}))
        .expect("list conforms");
    assert!(!summary.is_valid(&json!({"id": "x"})));
}
