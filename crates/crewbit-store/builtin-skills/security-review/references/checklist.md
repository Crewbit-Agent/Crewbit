# Security review checklist

Mark each item reviewed / not applicable / not reviewed. Do not paste secret values into findings.

**Secrets and credentials** — none in source, history, logs, errors, fixtures; stored encrypted or in a dedicated secret store; transmitted only over verified TLS; scoped to least privilege; rotation path exists.

**Authentication and sessions** — all entry points require authentication; session expiry and invalidation work; anti-CSRF protection on state-changing requests; brute-force limits.

**Authorisation** — checked server-side on every operation and object; no reliance on hidden UI; separation between owner, automation and untrusted content.

**Input and output** — validated by type, size and format at the boundary; parameterised queries; no shell construction from input; output encoded for its context; safe file paths, upload limits, archive extraction limits.

**Network** — outbound requests restricted (no internal address access, no redirects to unexpected hosts); timeouts and size limits; certificate verification never disabled.

**Dependencies and build** — known vulnerabilities reviewed; versions pinned; install or build scripts from third parties reviewed; provenance of downloaded code.

**Configuration** — secure defaults; debug off; minimal error detail; sensible headers and CORS.

**Data** — personal and sensitive data minimised, protected at rest and in logs, with a retention rule.

**Regression signals** — security tests removed or weakened, checks skipped, permissions broadened.
