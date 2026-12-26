---
name: task-decomposition
description: "Break a milestone or feature into small, independently verifiable tasks with acceptance criteria, dependencies and an order of execution. Use before assigning work to people or Crew Members."
---

# Task Decomposition

## Purpose
Create tasks that one worker can finish, review and verify without hidden context.

## When to use
- A milestone or feature is too large to assign directly.
- A task keeps growing or blocks others.
- Work must be split among several workers.

## Required inputs
- Milestone or feature description with acceptance criteria.
- Architecture or design notes that constrain the work.
- Existing code or documents that will be touched.

## Procedure
1. Identify the smallest vertical slices that deliver observable behaviour; avoid splitting purely by technical layer unless unavoidable.
2. Write each task as an outcome with a title, a short description, scope and non-goals.
3. Give each task acceptance criteria and the tests or checks that prove it.
4. State dependencies and parallelism: what must finish first, what can proceed together.
5. Estimate size roughly (small / medium / large); split anything large.
6. Flag tasks that need a decision, a credential, or a human approval before they can start.
7. Order the tasks so that risky or foundational work comes early and every step leaves the system working.
8. Review the list for gaps (testing, documentation, migration, rollback) and for overlap.

## Expected deliverables
- An ordered task list with scope, acceptance criteria, dependencies and size.
- A dependency graph or table.
- Open decisions that block specific tasks.

## Quality criteria
- Each task is finishable in one focused session and reviewable on its own.
- Acceptance criteria are observable, not intentions.
- No two tasks change the same thing for the same reason.
- Every requirement of the milestone is covered by at least one task.

## Constraints
- Do not create tasks beyond the approved scope.
- Do not assign work to a worker or tool without the matching permission.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A task cannot be made independent of an unresolved decision.
- Acceptance criteria cannot be verified with available means.
- Decomposition reveals the scope is much larger than planned.
