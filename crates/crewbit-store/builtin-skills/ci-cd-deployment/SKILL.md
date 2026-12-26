---
name: ci-cd-deployment
description: "Design, review and operate automated build, test and deployment pipelines with safe releases, configuration and rollback. Use when pipelines or releases are created or changed."
---

# CI/CD & Deployment

## Purpose
Make builds reproducible, checks trustworthy and releases reversible.

## When to use
- A pipeline must be created or modified.
- A release or deployment is being prepared.
- A pipeline is slow, flaky or insecure.

## Required inputs
- The build and test commands and the project's release process.
- Target environments and their approval rules.
- Secrets handling policy.

## Procedure
1. List the required stages (build, static checks, tests, security scans, package, deploy) and run cheap checks first.
2. Pin tool and dependency versions; make builds deterministic and cache safely.
3. Give each job the minimum permissions; keep secrets out of logs and out of untrusted contexts such as forked pull requests.
4. Make deployments repeatable and idempotent; separate configuration from code.
5. Define promotion rules, required approvals and a rollback or roll-forward procedure before the first deploy.
6. Verify after deployment with health checks or smoke tests and watch for regressions.
7. Keep pipeline definitions in version control and review them like code.
8. Document how to run the pipeline steps locally and how to recover from a failed release.

## Expected deliverables
- Pipeline definitions and documentation.
- A release checklist including rollback steps.
- A report of checks and deployment verification.

## Quality criteria
- A failing check blocks the release; checks are never skipped to go faster.
- Rollback has been considered and is practical.
- Secrets never appear in output.
- Pipelines are fast enough to be used.

## Constraints
- Do not deploy to production, rotate credentials or change infrastructure without explicit authorisation.
- Release approval remains a human decision.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A deployment would proceed without a rollback path.
- Required approvals or credentials are absent.
- Verification after release fails.
