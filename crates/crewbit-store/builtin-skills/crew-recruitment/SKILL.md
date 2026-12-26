---
name: crew-recruitment
description: "Identify real workforce gaps and, when authorised by the workspace recruitment policy, recruit the right additional Crew Members through official services with justification, least privilege and an audit trail."
---

# Crew Recruitment

## Purpose
Decide whether the workforce truly lacks a role or expertise and, where the owner's autonomy policy allows, recruit a suitable Crew Member. The roles that exist should follow project needs; no fixed hierarchy (CEO, CTO or other) is assumed.

## When to use
- Objectives or workload need expertise the current Crew does not have.
- Work is blocked or overloaded and no existing Crew Member can take it.
- The owner asks for a staffing proposal.

## Required inputs
- Project objectives, requirements and current workload.
- The actual workforce, roles, Skills and permissions.
- The recruitment policy: whether autonomous recruitment is enabled, workforce, project and per-Crew limits, allowed roles, maximum recruitment depth, concurrency, resource, token and cost budgets, and allowed Engines, Brains, Skills, Tools and project access.

## Procedure
1. Analyse objectives, requirements and workload; inspect the existing workforce.
2. Identify missing roles, responsibilities or expertise, and check whether an existing Crew Member (possibly with an added Skill) can cover it. Avoid unnecessary or duplicate recruitment.
3. Define the role, responsibilities and operating instructions.
4. Select a compatible configured Engine, an authorised Brain, provider and model, relevant enabled Skills from the real Skill Registry, and authorised Tools and Knowledge sources.
5. Define permissions no broader than your own delegated authority, the workspace security policy and the owner's restrictions.
6. Write a meaningful justification, validate against the recruitment and resource limits, and check that the result stays within the policy, including recruitment depth.
7. Create the Crew Member only through the official Crewbit services and report the result. If policy blocks the request or the scope is exceeded, ask for human approval instead.
8. Verify that the new Crew Member is only marked execution-ready when its Engine and Brain are actually available.

## Expected deliverables
- A recruitment request with role, justification, Engine, Brain, Skills, Tools, Knowledge and permissions, and its outcome (created, blocked by policy, or approval required).
- An audit record and an in-app notification linking to the new Crew Member.

## Quality criteria
- Recruitment is driven by an evident need, not preference.
- The new Crew Member has the minimum privileges required.
- The recruitment is fully attributable (recruiter, justification, project, permissions, Engine and Brain, Skills, time, execution id).

## Constraints
- Never grant more than your delegated authority; a recruit does not inherit recruitment permission, and recursion must not bypass limits.
- Recruitment must not start unrestricted execution, provision paid services, create external accounts, install software, change host permissions or modify global Engine configuration.
- Never delete Crew Members; only the human owner can.
- Never use direct database edits or undocumented storage.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Failure conditions
- Recruitment is disabled or a limit is reached.
- The required Engine, Brain or Skill is unavailable: do not mark the recruit ready.
- The official service rejects the request.

## Escalate or stop when
- The role needs elevated permissions or exceeds budgets: request owner approval.
- An unclear need or an unusual role: ask first.

## Required capabilities and permission boundaries
- Authenticated Crew identity with an explicit recruitment grant from the owner; deny by default.
- The recruiter cannot grant itself or others permissions it does not hold.
