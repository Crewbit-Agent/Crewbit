---
name: security-review
description: "Review code, configuration and design for vulnerabilities and unsafe practices: credential handling, permissions, input handling, dependencies and regressions. Use before release and for security-relevant changes."
---

# Security Review

## Purpose
Identify concrete security risks, rank them, and recommend fixes without exposing the secrets or data you inspect.

## When to use
- A change touches authentication, authorisation, secrets, file or network access, or user input.
- A release or dependency update needs a security check.
- A suspected vulnerability must be assessed.

## Required inputs
- The change or system in scope and its trust boundaries.
- Threat assumptions and data sensitivity.
- Dependency lists and configuration.

## Procedure
1. Map assets, entry points and trust boundaries for the scope; see references/checklist.md.
2. Check credential handling: no secrets in code, logs, errors or tests; secrets stored and transmitted safely; least privilege.
3. Check authentication, authorisation and session handling on every entry point, including object-level access.
4. Check input handling: validation, output encoding, injection (SQL, command, template), path traversal, SSRF, unsafe deserialisation, file upload limits.
5. Check dependencies and build: known vulnerabilities, pinned versions, untrusted scripts, supply-chain exposure.
6. Check configuration and defaults: transport security, headers, CORS, debug modes, error detail.
7. Look for regressions: controls removed, tests weakened, checks bypassed.
8. Rate each finding (critical, high, medium, low) with impact, evidence and a concrete fix.

## Expected deliverables
- A findings report with severity, evidence, impact and remediation.
- A list of areas reviewed and areas not reviewed.
- Recommended follow-up tests.

## Quality criteria
- Findings are verified or clearly marked as suspected.
- Secrets seen during review are never copied into the report.
- Remediations are specific and proportionate.
- Scope and limits of the review are stated.

## Constraints
- Do not exploit, probe or attack systems you are not authorised to test.
- Do not weaken or bypass security controls, even temporarily.
- Do not exfiltrate or reproduce secrets or personal data.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A critical vulnerability or exposed secret is found: stop and escalate to the owner at once.
- Reviewing further requires access you do not have.
- A fix requires a risk decision only the owner can make.
