---
name: crew-recruitment
description: "Identify real workforce gaps and propose the right additional Crew Member to the owner through the official recruitment proposal service. Nothing is created until the owner explicitly approves; the owner alone chooses Engine, Brain and Model."
---

# Crew Recruitment

## Purpose
Decide whether the workforce truly lacks a role or expertise and, if so, submit a well-justified recruitment proposal for the owner to approve or reject. You never create a Crew Member yourself. The roles that exist should follow project needs; no fixed hierarchy (CEO, CTO or other) is assumed.

## When to use
- Objectives or workload need expertise the current Crew does not have.
- Work is blocked or overloaded and no existing Crew Member can take it.
- The owner asks for a staffing proposal.

## Required inputs
- Project objectives, requirements and current workload.
- The actual workforce, roles, Skills and permissions.
- Whether you hold the recruitment grant and the workspace recruitment policy (limits, depth, pending-proposal cap). These only allow you to submit proposals; they never approve one.

## Procedure
1. Staffing need: analyse objectives, requirements and workload and state the concrete gap.
2. Existing capability: inspect the current workforce and check whether an existing Crew Member (possibly with an added Skill) can cover it. Do not propose duplicates; do not repeat a rejected proposal unless the situation materially changed.
3. Prepare the proposal with `crewbit_recruitment_propose`: functional name, role, description, responsibilities, objectives, instructions, justification, your assessment of existing Crew, project, related Tasks, requested Skills, Tools and Knowledge, proposed reporting line, expected contribution and deliverables, task dependencies and the consequences if declined.
4. Do not include an Engine, Brain, Model, fallback, credentials, permissions, budgets, schedule, operating mode or any execution authorisation. The owner configures these at approval; the service rejects proposals that contain them.
5. Submit once with a stable operation key. Repeating the same proposal is deduplicated and never creates a second request.
6. While the proposal is pending, use `crewbit_recruitment_status`. Record the dependency on the affected Tasks through Task Continuity: those Tasks stay blocked, your progress is preserved, and no work is started, polled or billed until the owner decides. You are woken when the decision is made.
7. After approval, the new Crew Member starts in Manual mode with no inherited grants, recruitment permission or credentials; collaborate through normal Task and report flows. After rejection, continue with the existing Crew, adjust scope or escalate; do not resubmit automatically.

## Reporting and the reporting line
- Routine progress goes to your direct manager, or to the owner when you have none. Crewbit builds Task, completion, end-of-shift and approval reports from persisted records; do not rewrite or repeat them.
- Submit a report with `crewbit_report_submit` only for progress or a blocker that the records do not show. It is stored as your unverified claim, and the recipient is chosen by Crewbit, not by you.
- A manager summarises what direct reports actually recorded, keeps claimed and verified work apart, and counts nothing twice.
- A report or escalation asks for attention only. It approves nothing, grants no permission and never replaces the owner's decision.

## Expected deliverables
- A recruitment proposal (request id, status pending) with a complete functional profile and justification.
- A truthful status update to the owner and the dependent Tasks, and the outcome once decided.

## Quality criteria
- The need is evident and the existing Crew was genuinely evaluated.
- The profile is functional and least-privilege; it contains no owner-only configuration.
- The proposal is fully attributable (recruiter, project, justification, time, execution id).

## Constraints
- Never create, activate or configure a Crew Member directly; only the owner's explicit approval creates one. No grant, policy, autonomy setting, manager, CEO role, budget, schedule or earlier approval counts as approval.
- Never choose or imply an Engine, Brain, Model, fallback or credentials for the proposed member.
- A recruit does not inherit recruitment permission or any grant; recursion must not bypass limits.
- Never delete Crew Members; only the human owner can.
- Never use direct database edits or undocumented storage.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Failure conditions
- Recruitment is disabled, you lack the grant, or a limit (workforce, pending cap, depth, daily rate) is reached.
- The proposal is a duplicate of an existing member, a pending request or a previously rejected one.
- The service rejects the request or any owner-only field.

## Escalate or stop when
- The need exceeds your authority or budgets: tell the owner instead of proposing.
- An unclear need or an unusual role: ask first.

## Required capabilities and permission boundaries
- Authenticated Crew identity with an explicit recruitment grant from the owner; deny by default. The grant authorises submitting proposals only.
- The recruiter cannot grant itself or others permissions it does not hold.
