---
name: system-architecture
description: "Design or review the structure of a system: components, responsibilities, interfaces, data flow, quality attributes and key decisions. Use for new systems, major features and cross-cutting changes."
---

# System Architecture

## Purpose
Choose a simple structure that satisfies the requirements and constraints, and record why.

## When to use
- A new system or major capability is being designed.
- A change crosses several components or teams.
- A performance, scaling, reliability or security concern needs a structural answer.

## Required inputs
- Requirements, especially non-functional ones, and constraints.
- Existing architecture, code and operational environment.
- Team skills and operational capacity.

## Procedure
1. Restate the problem, the quality attributes that matter most, and the constraints.
2. Explore at least two candidate structures; prefer the simplest that meets the requirements.
3. Define components with one clear responsibility each, their interfaces and ownership of data.
4. Describe data flow and failure behaviour: what happens on timeout, retry, partial failure and restart.
5. Address security boundaries, trust zones, secrets handling, and observability.
6. Record each significant decision as a short decision record (context, options, decision, consequences) using references/adr-template.md.
7. Identify risks, the cheapest way to test them, and how the design can evolve or be rolled back.
8. Review the design against the requirements one by one and note gaps.

## Expected deliverables
- An architecture overview: components, interfaces, data flow, deployment view.
- Decision records for significant choices.
- A risk list and a validation plan.

## Quality criteria
- Every requirement maps to a part of the design.
- Responsibilities do not overlap; dependencies are acyclic where possible.
- Failure modes and security boundaries are explicit.
- The design is as small as it can be; no speculative generality.

## Constraints
- Prefer the technology already in use unless there is a stated reason to change.
- Do not introduce services, dependencies or infrastructure the owner has not accepted.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- Requirements cannot all be met within the constraints.
- A decision has security, cost or lock-in consequences the owner has not accepted.
- The existing system's behaviour is unknown and cannot be inspected.
