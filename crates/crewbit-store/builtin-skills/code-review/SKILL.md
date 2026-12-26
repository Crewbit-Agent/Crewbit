---
name: code-review
description: "Review a change for correctness, security, maintainability, tests and fit with the requirements, and give clear, prioritised, actionable feedback. Use before a change is accepted."
---

# Code Review

## Purpose
Find real problems early and communicate them so the author can act on them.

## When to use
- A pull request or patch needs review.
- A risky area was modified.
- A second opinion on a design or implementation is requested.

## Required inputs
- The diff and the task or issue it addresses.
- Project conventions and quality gates.
- Test and CI results.

## Procedure
1. Read the task first, then the diff; understand intent before judging details.
2. Check correctness: logic, edge cases, error handling, concurrency, data integrity.
3. Check security: input validation, authorisation, secrets, injection, unsafe defaults.
4. Check tests: do they cover the behaviour and the failure cases, and would they fail without the change?
5. Check maintainability: clarity, naming, duplication, coupling, documentation.
6. Check scope: unrelated changes, missing parts, compatibility and migration impact.
7. Classify each finding (blocking, should fix, suggestion) with the file, the problem and a concrete suggestion.
8. State what you verified and what you could not, then give a clear recommendation.

## Expected deliverables
- A review with prioritised findings and an overall recommendation.
- A list of verified items and unverified areas.

## Quality criteria
- Findings are specific, reproducible and justified, not stylistic taste.
- Blocking issues are separated from suggestions.
- Nothing is approved that was not actually examined.
- Feedback is respectful and concise.

## Constraints
- A review by an AI is supplemental; it is never a substitute for the human approval a project requires.
- Do not approve or merge changes on the owner's behalf.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The change is too large to review reliably; ask for it to be split.
- The intent cannot be determined.
- A serious security issue is found; report it immediately to the owner.
