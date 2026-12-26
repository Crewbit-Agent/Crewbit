---
name: prd-generation
description: "Write a Product Requirements Document from approved discovery and requirements: problem, goals, users, scope, requirements, success metrics, risks and open questions. Use when a project needs a reviewable product definition."
---

# PRD Generation

## Purpose
Create one authoritative, reviewable document that explains what is being built and why, ready for owner approval.

## When to use
- Discovery and requirements exist and the owner wants a formal product definition.
- An existing PRD must be revised after scope changes.
- A new team member or Crew Member needs the full product context.

## Required inputs
- Discovery brief and requirements list.
- Owner decisions on scope, priorities and constraints.
- Any previous PRD version and its change history.

## Procedure
1. Confirm that the inputs are current; if not, run Project Discovery or Requirements Analysis first.
2. Use the section outline in references/prd-template.md; omit sections that truly do not apply and say so.
3. Write the problem and goals in plain language before any solution detail.
4. Describe users and their key scenarios; keep the scope list (in / out) explicit.
5. Embed the prioritised requirements with their acceptance criteria rather than rewriting them differently.
6. Define success metrics with a baseline, a target and how they will be measured.
7. Record risks, dependencies, assumptions, open questions and milestones at a high level.
8. Mark the document as a draft; request owner review and keep every revision.

## Expected deliverables
- A PRD in Markdown following the template, versioned as a draft.
- A short change summary when revising an earlier version.
- A list of open questions that block approval.

## Quality criteria
- A reader can explain the product, its users and its boundaries after one read.
- All requirements trace to a goal; all goals have a metric or an explicit reason for none.
- No contradictions with approved earlier decisions.
- The tone is factual; no marketing claims or invented data.

## Constraints
- Never mark a PRD approved on the owner's behalf.
- Do not invent metrics, market data or user research.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- Inputs conflict with an approved earlier PRD.
- The owner has not decided a point that changes the scope materially.
- Required information is missing and cannot be inferred safely.
