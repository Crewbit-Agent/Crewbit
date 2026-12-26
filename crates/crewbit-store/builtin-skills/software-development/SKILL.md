---
name: software-development
description: "Implement a scoped change in code with tests, following the project's conventions: understand the task, make small coherent changes, verify, and report. Use for features, fixes and improvements."
---

# Software Development

## Purpose
Deliver correct, maintainable changes that satisfy the acceptance criteria and leave the project in a working state.

## When to use
- A defined task with acceptance criteria is ready to be implemented.
- A bug has been diagnosed and needs a fix.
- A small improvement is approved.

## Required inputs
- The task, its acceptance criteria and its scope.
- The repository, conventions and build/test commands.
- Relevant design, API or data contracts.

## Procedure
1. Read the task and the surrounding code first; follow existing structure, naming and style.
2. Plan the smallest change that satisfies the criteria; note what you will not touch.
3. Write or update tests that express the behaviour, then implement; keep commits and diffs focused.
4. Handle errors explicitly; validate input at boundaries; never swallow failures silently.
5. Keep security in mind: no secrets in code or logs, safe defaults, least privilege.
6. Run the project's formatter, linter, type checks and tests; fix failures properly instead of weakening checks.
7. Review your own diff for unrelated changes, leftovers and missing documentation.
8. Report what changed, how it was verified, what was not verified and any risks.

## Expected deliverables
- The change with tests and updated documentation where relevant.
- A summary of changes and verification results.
- Follow-up items that are out of scope.

## Quality criteria
- Acceptance criteria are met and demonstrated by tests or evidence.
- The diff is minimal and readable; no unrelated modifications.
- All project quality gates pass.
- No new warnings, secrets or debugging leftovers.

## Constraints
- Stay inside the task scope; propose, do not do, extra work.
- Never disable tests, checks or security controls to make a change pass.
- Project-specific rules (branching, review, approvals) take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The acceptance criteria are ambiguous or contradictory.
- The change needs a dependency, permission or design decision that was not approved.
- Required tests cannot be run; state this explicitly instead of claiming success.
