//! Authorized fallback policy (#186): pure, bounded decision logic for what to do after an inference attempt fails.
//!
//! This module decides; it executes nothing and performs no I/O. It is intentionally independent of any Engine so the
//! same rules apply to every adapter, and it is only as strong as the executor that calls it: until a Crew execution
//! path routes inference through Crewbit's enforcement layer, nothing here is wired to a running Engine.
//!
//! Rules (owner directive): Crewbit alone chooses fallback; the target is the single explicitly configured and
//! currently valid Brain/Model pair; the primary is always tried first; one fallback per execution, never back to the
//! primary, no loops; authentication, cancellation, budget, permission, safety and request errors never fall back; and a
//! failure after output or side effects is only continued when a verified continuation mechanism exists, otherwise the
//! execution pauses for recovery rather than splicing outputs or repeating side effects.

use std::time::Duration;

/// Structured failure class of one inference attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    ConnectionFailure,
    Timeout,
    RateLimited { retry_after: Option<Duration> },
    UpstreamServerError,
    ProviderUnavailable,
    ModelUnavailable,
    QuotaExhausted,
    AuthenticationFailed,
    AccessDenied,
    OwnerCancelled,
    BudgetExhausted,
    PermissionViolation,
    PolicyViolation,
    SafetyRefusal,
    InvalidRequest,
    UnauthorizedTool,
    EngineCrash,
}

impl FailureClass {
    /// Classify an upstream HTTP status. `retry_after` is the parsed `Retry-After` header, when present.
    #[must_use]
    pub const fn from_http(status: u16, retry_after: Option<Duration>) -> Option<Self> {
        match status {
            429 => Some(Self::RateLimited { retry_after }),
            401 => Some(Self::AuthenticationFailed),
            403 => Some(Self::AccessDenied),
            404 => Some(Self::ModelUnavailable),
            402 => Some(Self::QuotaExhausted),
            408 | 504 => Some(Self::Timeout),
            503 => Some(Self::ProviderUnavailable),
            500 | 502 | 520..=599 => Some(Self::UpstreamServerError),
            400 | 405..=407 | 409..=419 | 421..=499 => Some(Self::InvalidRequest),
            _ => None,
        }
    }

    /// Transient conditions worth one bounded retry of the same target.
    const fn retryable(self) -> bool {
        matches!(
            self,
            Self::ConnectionFailure
                | Self::Timeout
                | Self::RateLimited { .. }
                | Self::UpstreamServerError
                | Self::ProviderUnavailable
        )
    }

    /// Conditions for which a different configured target is a legitimate response.
    const fn fallback_eligible(self) -> bool {
        self.retryable() || matches!(self, Self::ModelUnavailable | Self::QuotaExhausted)
    }
}

/// How far the failed attempt had already got. Anything past `BeforeOutput` may have produced output or effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Progress {
    BeforeOutput,
    PartialOutput,
    AfterToolCalls,
    AfterExternalWrites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Primary,
    Fallback,
}

#[allow(clippy::struct_excessive_bools)]
/// Everything the policy needs; every field is a fact the caller verified, never an assumption.
#[derive(Debug, Clone, Copy)]
pub struct Situation {
    pub failed: Target,
    pub class: FailureClass,
    pub progress: Progress,
    /// Attempts already made in this execution, including the failed one.
    pub attempts: u8,
    /// Retries of the primary already made.
    pub primary_retries: u8,
    pub fallback_enabled: bool,
    /// The fallback pair exists, its Brain is enabled and connected, its Model is in the catalog, the Engine is
    /// compatible with it, and permission checks pass.
    pub fallback_target_valid: bool,
    /// Crew and workspace resource limits (cumulative across attempts) still allow another attempt.
    pub budget_allows: bool,
    /// The Engine offers a verified way to continue this execution on another Brain/Model without repeating effects.
    pub verified_continuation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    BudgetExhausted,
    NotEligible,
    AttemptsExhausted,
    FallbackFailed,
    FallbackUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Try the primary once more after the delay (Retry-After is respected, never shortened).
    RetryPrimary {
        after: Duration,
    },
    SwitchToFallback,
    /// Stop without switching; the execution fails with this reason.
    Stop(Stop),
    /// Safe continuation cannot be guaranteed: pause with state preserved and an actionable recovery reason.
    PauseForRecovery,
}

pub const MAX_ATTEMPTS: u8 = 3;
pub const MAX_PRIMARY_RETRIES: u8 = 1;
const BASE_DELAY: Duration = Duration::from_secs(2);
const MAX_DELAY: Duration = Duration::from_secs(60);

#[must_use]
pub fn decide(s: &Situation) -> Decision {
    use FailureClass as F;
    if s.class == F::OwnerCancelled {
        return Decision::Stop(Stop::Cancelled);
    }
    if s.class == F::BudgetExhausted || !s.budget_allows {
        return Decision::Stop(Stop::BudgetExhausted);
    }
    if !s.class.fallback_eligible() {
        return Decision::Stop(Stop::NotEligible);
    }
    if s.attempts >= MAX_ATTEMPTS {
        return Decision::Stop(Stop::AttemptsExhausted);
    }
    if s.failed == Target::Fallback {
        // One fallback per execution and never back to the primary in the same execution.
        return Decision::Stop(Stop::FallbackFailed);
    }
    // Nothing was produced yet: a transient failure may be retried on the same target once.
    if s.progress == Progress::BeforeOutput
        && s.class.retryable()
        && s.primary_retries < MAX_PRIMARY_RETRIES
    {
        let after = match s.class {
            F::RateLimited {
                retry_after: Some(d),
            } => d.min(MAX_DELAY),
            _ => BASE_DELAY,
        };
        return Decision::RetryPrimary { after };
    }
    if !s.fallback_enabled || !s.fallback_target_valid {
        return Decision::Stop(Stop::FallbackUnavailable);
    }
    if s.progress > Progress::BeforeOutput && !s.verified_continuation {
        return Decision::PauseForRecovery;
    }
    Decision::SwitchToFallback
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Situation {
        Situation {
            failed: Target::Primary,
            class: FailureClass::Timeout,
            progress: Progress::BeforeOutput,
            attempts: 1,
            primary_retries: 0,
            fallback_enabled: true,
            fallback_target_valid: true,
            budget_allows: true,
            verified_continuation: false,
        }
    }

    #[test]
    fn http_classification() {
        let ra = Some(Duration::from_secs(7));
        assert_eq!(
            FailureClass::from_http(429, ra),
            Some(FailureClass::RateLimited { retry_after: ra })
        );
        assert_eq!(
            FailureClass::from_http(401, None),
            Some(FailureClass::AuthenticationFailed)
        );
        assert_eq!(
            FailureClass::from_http(403, None),
            Some(FailureClass::AccessDenied)
        );
        assert_eq!(
            FailureClass::from_http(503, None),
            Some(FailureClass::ProviderUnavailable)
        );
        assert_eq!(
            FailureClass::from_http(500, None),
            Some(FailureClass::UpstreamServerError)
        );
        assert_eq!(
            FailureClass::from_http(422, None),
            Some(FailureClass::InvalidRequest)
        );
        assert_eq!(FailureClass::from_http(200, None), None);
    }

    #[test]
    fn transient_failure_retries_primary_once_then_falls_back() {
        let mut s = base();
        assert_eq!(decide(&s), Decision::RetryPrimary { after: BASE_DELAY });
        s.primary_retries = 1;
        s.attempts = 2;
        assert_eq!(decide(&s), Decision::SwitchToFallback);
    }

    #[test]
    fn retry_after_is_respected_and_capped() {
        let mut s = base();
        s.class = FailureClass::RateLimited {
            retry_after: Some(Duration::from_secs(9)),
        };
        assert_eq!(
            decide(&s),
            Decision::RetryPrimary {
                after: Duration::from_secs(9)
            }
        );
        s.class = FailureClass::RateLimited {
            retry_after: Some(Duration::from_secs(9999)),
        };
        assert_eq!(decide(&s), Decision::RetryPrimary { after: MAX_DELAY });
    }

    #[test]
    fn model_unavailable_and_quota_go_straight_to_fallback() {
        for c in [FailureClass::ModelUnavailable, FailureClass::QuotaExhausted] {
            let mut s = base();
            s.class = c;
            assert_eq!(decide(&s), Decision::SwitchToFallback);
        }
    }

    #[test]
    fn ineligible_failures_never_fall_back() {
        use FailureClass as F;
        for c in [
            F::AuthenticationFailed,
            F::AccessDenied,
            F::SafetyRefusal,
            F::InvalidRequest,
            F::PermissionViolation,
            F::PolicyViolation,
            F::UnauthorizedTool,
            F::EngineCrash,
        ] {
            let mut s = base();
            s.class = c;
            assert_eq!(decide(&s), Decision::Stop(Stop::NotEligible), "{c:?}");
        }
        let mut s = base();
        s.class = F::OwnerCancelled;
        assert_eq!(decide(&s), Decision::Stop(Stop::Cancelled));
        s.class = F::BudgetExhausted;
        assert_eq!(decide(&s), Decision::Stop(Stop::BudgetExhausted));
    }

    #[test]
    fn budget_is_cumulative_and_blocks_every_further_attempt() {
        let mut s = base();
        s.budget_allows = false;
        assert_eq!(decide(&s), Decision::Stop(Stop::BudgetExhausted));
    }

    #[test]
    fn fallback_requires_enabled_and_valid_target() {
        let mut s = base();
        s.primary_retries = 1;
        s.fallback_enabled = false;
        assert_eq!(decide(&s), Decision::Stop(Stop::FallbackUnavailable));
        s.fallback_enabled = true;
        s.fallback_target_valid = false;
        assert_eq!(decide(&s), Decision::Stop(Stop::FallbackUnavailable));
    }

    #[test]
    fn fallback_failure_never_loops_back_or_continues() {
        let mut s = base();
        s.failed = Target::Fallback;
        s.attempts = 2;
        assert_eq!(decide(&s), Decision::Stop(Stop::FallbackFailed));
        s.attempts = MAX_ATTEMPTS;
        s.failed = Target::Primary;
        assert_eq!(decide(&s), Decision::Stop(Stop::AttemptsExhausted));
    }

    #[test]
    fn output_or_side_effects_pause_unless_continuation_is_verified() {
        for p in [
            Progress::PartialOutput,
            Progress::AfterToolCalls,
            Progress::AfterExternalWrites,
        ] {
            let mut s = base();
            s.progress = p;
            assert_eq!(decide(&s), Decision::PauseForRecovery, "{p:?}");
            s.verified_continuation = true;
            assert_eq!(decide(&s), Decision::SwitchToFallback, "{p:?}");
        }
    }
}
