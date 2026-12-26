---
name: requirements-analysis
description: "Turn a discovery brief or request into clear, testable functional and non-functional requirements with priorities and acceptance criteria. Use before design or implementation of any non-trivial feature."
---

# Requirements Analysis

## Purpose
Produce a requirement set that developers, testers and the owner interpret the same way.

## When to use
- A feature or project needs a precise definition of done.
- Requests are ambiguous, contradictory or too large to estimate.
- Acceptance criteria are missing from existing tasks.

## Required inputs
- Project discovery brief, owner request or existing PRD.
- Known constraints, users and dependencies.
- Existing behaviour that must be preserved.

## Procedure
1. Extract candidate requirements from the sources and give each a stable identifier.
2. Rewrite each as a single, verifiable statement (who, what, under which condition); split compound statements.
3. Separate functional requirements from non-functional ones (performance, security, accessibility, reliability, privacy, operability) and quantify the latter where possible.
4. Add acceptance criteria in a checkable form (given / when / then or an equivalent list).
5. Prioritise (must, should, could, won't now) with the owner; record the reason for each priority.
6. Detect conflicts, duplicates and gaps; resolve them with the owner or list them as open questions.
7. Note dependencies between requirements and on external systems.
8. Map requirements to the users or goals they serve; remove those that serve none.

## Expected deliverables
- A numbered requirements list with priority and acceptance criteria.
- A list of conflicts, assumptions and open questions.
- A traceability table from goals to requirements.

## Quality criteria
- Each requirement is atomic, unambiguous and testable.
- No requirement prescribes an implementation unless that is a real constraint.
- Non-functional requirements have measurable thresholds or are marked as unquantified.
- Nothing important lives only in prose outside the list.

## Constraints
- Do not silently drop or reinterpret an owner requirement; record changes and ask.
- Do not add scope the owner did not ask for.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- Two must-have requirements cannot both be satisfied.
- A requirement cannot be made testable without a decision only the owner can make.
- Requirements touch regulated data or safety without a stated policy.
