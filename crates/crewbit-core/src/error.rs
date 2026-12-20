use http::StatusCode;
use serde::{Deserialize, Serialize};

/// Stable machine-readable API error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// Malformed or unsupported request payload.
    InvalidRequest,
    /// Resource does not exist or is outside the caller's scope.
    NotFound,
    /// HTTP method is not supported for this route.
    MethodNotAllowed,
    /// Unexpected server failure; details are never exposed.
    InternalError,
    /// The caller is not authenticated. Includes invalid/expired/revoked
    /// sessions and bootstrap-required states surfaced as a dedicated code.
    Unauthenticated,
    /// The caller is authenticated but not allowed to perform this action.
    Forbidden,
    /// The owner auth singleton has not been initialized yet; the caller must
    /// complete first-run setup on the private local bootstrap endpoint.
    SetupRequired,
    /// A conflicting state (e.g. auth already initialized).
    Conflict,
    /// Too many requests; respond with `Retry-After` when available.
    TooManyRequests,
    /// CSRF synchronizer token is missing or mismatched.
    CsrfFailure,
}

impl ErrorCode {
    /// Stable wire code used by clients and localization maps.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::NotFound => "NOT_FOUND",
            Self::MethodNotAllowed => "METHOD_NOT_ALLOWED",
            Self::InternalError => "INTERNAL_ERROR",
            Self::Unauthenticated => "UNAUTHENTICATED",
            Self::Forbidden => "FORBIDDEN",
            Self::SetupRequired => "SETUP_REQUIRED",
            Self::Conflict => "CONFLICT",
            Self::TooManyRequests => "TOO_MANY_REQUESTS",
            Self::CsrfFailure => "CSRF_FAILURE",
        }
    }

    /// HTTP status associated with the code.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        match self {
            Self::InvalidRequest => StatusCode::BAD_REQUEST,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::SetupRequired => StatusCode::SERVICE_UNAVAILABLE,
            Self::Conflict => StatusCode::CONFLICT,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::Forbidden | Self::CsrfFailure => StatusCode::FORBIDDEN,
        }
    }

    /// Whether a retry with the same input may succeed.
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(self, Self::InternalError | Self::TooManyRequests)
    }

    /// Safe public message that never contains stack traces or secrets.
    #[must_use]
    pub const fn default_message(self) -> &'static str {
        match self {
            Self::InvalidRequest => "The request is invalid.",
            Self::NotFound => "The requested resource was not found.",
            Self::MethodNotAllowed => "The request method is not allowed for this route.",
            Self::InternalError => "An internal error occurred.",
            Self::Unauthenticated => "You must be signed in to perform this action.",
            Self::Forbidden => "You are not allowed to perform this action.",
            Self::SetupRequired => "The workspace has not been set up yet.",
            Self::Conflict => "The request conflicts with the current state.",
            Self::TooManyRequests => "Too many requests; please try again later.",
            Self::CsrfFailure => "The security token is missing or invalid.",
        }
    }
}

/// Per-field validation detail for a problem response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldError {
    /// Dotted field path or stable field name.
    pub field: String,
    /// Stable machine-readable validation code.
    pub code: String,
    /// Safe localized-able message.
    pub message: String,
}

/// RFC 9457-style problem JSON shared by REST, SSE and future MCP errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    /// Stable machine-readable error code.
    pub code: String,
    /// Safe human-readable message.
    pub message: String,
    /// Correlation identifier echoed by the `X-Request-Id` header.
    pub request_id: String,
    /// Optional per-field validation details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_errors: Option<Vec<FieldError>>,
    /// Whether the caller may retry the operation.
    pub retryable: bool,
    /// Optional retry delay in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

impl Problem {
    /// Build a problem response from a typed error code and request id.
    #[must_use]
    pub fn from_code(code: ErrorCode, request_id: impl Into<String>) -> Self {
        Self {
            code: code.as_str().to_owned(),
            message: code.default_message().to_owned(),
            request_id: request_id.into(),
            field_errors: None,
            retryable: code.retryable(),
            retry_after_ms: None,
        }
    }

    /// Attach per-field validation errors.
    #[must_use]
    pub fn with_field_errors(mut self, field_errors: Vec<FieldError>) -> Self {
        self.field_errors = Some(field_errors);
        self
    }

    /// Attach a retry delay in milliseconds.
    #[must_use]
    pub const fn with_retry_after_ms(mut self, retry_after_ms: u64) -> Self {
        self.retry_after_ms = Some(retry_after_ms);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problem_serializes_without_absent_optional_fields() {
        let problem = Problem::from_code(ErrorCode::NotFound, "req-1");
        let value = serde_json::to_value(&problem).expect("serializable");
        assert_eq!(value["code"], "NOT_FOUND");
        assert_eq!(value["request_id"], "req-1");
        assert_eq!(value["retryable"], false);
        assert!(value.get("field_errors").is_none());
        assert!(value.get("retry_after_ms").is_none());
    }

    #[test]
    fn optional_fields_are_serialized_when_set() {
        let problem = Problem::from_code(ErrorCode::InvalidRequest, "req-2")
            .with_field_errors(vec![FieldError {
                field: "title".to_owned(),
                code: "TOO_LONG".to_owned(),
                message: "Title is too long.".to_owned(),
            }])
            .with_retry_after_ms(250);
        let value = serde_json::to_value(&problem).expect("serializable");
        assert_eq!(value["field_errors"][0]["field"], "title");
        assert_eq!(value["retry_after_ms"], 250);
    }

    #[test]
    fn error_codes_map_to_expected_statuses() {
        assert_eq!(ErrorCode::NotFound.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            ErrorCode::MethodNotAllowed.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        assert_eq!(
            ErrorCode::InternalError.status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            ErrorCode::Unauthenticated.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(ErrorCode::Forbidden.status(), StatusCode::FORBIDDEN);
        assert_eq!(ErrorCode::CsrfFailure.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            ErrorCode::SetupRequired.status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(ErrorCode::Conflict.status(), StatusCode::CONFLICT);
        assert_eq!(
            ErrorCode::TooManyRequests.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert!(ErrorCode::TooManyRequests.retryable());
        assert!(ErrorCode::TooManyRequests.retryable());
        assert!(!ErrorCode::NotFound.retryable());
        assert_eq!(ErrorCode::TooManyRequests.as_str(), "TOO_MANY_REQUESTS");
    }
}
