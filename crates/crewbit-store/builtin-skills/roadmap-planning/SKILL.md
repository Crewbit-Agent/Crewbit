---
name: roadmap-planning
description: "Organise an approved scope into ordered milestones with dependencies, risks and exit criteria. Use when a PRD or requirement set must become a delivery plan."
---

# Roadmap Planning

## Purpose
Give the owner a realistic, dependency-aware sequence of outcomes, not a list of tasks.

## When to use
- An approved PRD or scope must be scheduled.
- Priorities or constraints changed and the plan needs re-ordering.
- A milestone slipped and the downstream effects must be assessed.

## Required inputs
- Approved PRD or requirements with priorities.
- Team capacity and fixed dates, if any.
- Known technical or external dependencies.

## Procedure
1. Group requirements into outcome-based milestones; each milestone delivers something usable or verifiable.
2. Order milestones by value, risk reduction and dependency; put the riskiest unknowns early.
3. For every milestone write entry criteria, exit criteria and what is deliberately excluded.
4. Identify cross-milestone dependencies and external blockers and name an owner for each.
5. Size milestones with ranges and state the assumptions behind the estimates; avoid false precision.
6. Reserve explicit room for review, testing, documentation and fixes.
7. Define a review point where the owner may re-prioritise.
8. Keep the roadmap to the horizon that can be reasoned about; mark later items as tentative.

## Expected deliverables
- A milestone list with goals, scope, dependencies, risks, exit criteria and rough sizing.
- A dependency map or table.
- A list of assumptions and a re-planning trigger.

## Quality criteria
- Each milestone has a verifiable exit criterion.
- Dependencies form no cycle and no milestone depends on something later.
- Estimates are ranges with stated assumptions.
- The plan can be explained in a few minutes.

## Constraints
- Do not commit dates the owner did not agree to.
- Do not hide risk by padding silently; state buffers openly.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A fixed date cannot be met with the approved scope.
- A critical dependency has no owner.
- Estimates rely on facts nobody can confirm.
