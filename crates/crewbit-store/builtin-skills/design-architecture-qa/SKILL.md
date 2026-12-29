---
name: design-architecture-qa
description: "Validate requirements, UI/UX designs, prototypes and system architecture for completeness, consistency, feasibility and traceability before development begins. Distinct from Software Testing, which validates implemented software."
---

# Design & Architecture QA

## Purpose
Decide, with evidence, whether the planning, PRD, design, prototype and architecture artifacts are complete, consistent, feasible and aligned with the approved objectives before development starts. This skill validates pre-development artifacts; Software Testing validates the implemented software, and the two must not be merged.

## When to use
- A PRD, design set, prototype or architecture proposal is ready for review before development.
- An approved artifact changed materially and affected checks must be repeated.
- Corrected artifacts must be re-verified.

## Required inputs
- Approved objectives, scope, PRD and acceptance criteria.
- The actual design artifacts, prototype (and rendered screenshots where available) and technical specifications.
- The project's own design system or visual identity, constraints and approved technical decisions (do not assume any particular stack or design system).
- Prior QA history, if any.

## Procedure
1. Read the approved planning and PRD: objectives, scope, functional and non-functional requirements, acceptance criteria, constraints, assumptions, dependencies and unresolved decisions. Report missing, ambiguous, contradictory or unsupported requirements; never silently change an approved requirement so that a design passes.
2. Inspect the actual design artifacts against the project's approved design system: consistency, typography, colour tokens, components, spacing, navigation, user flows, responsive layouts, accessibility, themes and locales where applicable, and loading, empty, error, success, permission-denied and disabled states, confirmations, destructive-action safeguards and missing screens.
3. Inspect the actual prototype: navigation, flow completeness, form validation, state transitions, responsive behaviour, dead ends and non-functional controls. Look at real rendered screenshots where available and exercise interactions with authorised tools where supported. Do not claim behaviour from static appearance alone; separate verified interactions from those that could not be tested.
4. Review the architecture and specifications: feasibility, stack suitability, component responsibilities, dependency boundaries, data flow, schema, API contracts, integration boundaries, authentication, authorisation, security by design, error handling, recovery, data integrity, resource use, performance, deployment feasibility, maintainability and scalability appropriate to the stated requirements. Do not add complexity the requirements do not need.
5. Build requirements traceability: objective -> requirement -> feature -> user flow -> design screen -> prototype interaction -> architecture component -> data entity -> API contract -> planned task -> acceptance criterion. Flag requirements with no corresponding artifact and artifacts that exceed approved scope.
6. Record each finding with a unique id, severity, affected requirement and artifact, evidence, expected versus observed behaviour, recommended correction, responsible Crew Member and verification status. Severity: P0 critical (core flow or product unusable, unsafe or infeasible; blocks development); P1 high (significant missing requirement, broken interaction, architectural inconsistency; blocks development); P2 medium (needs review; must be explicitly documented and accepted before the affected scope proceeds); P3 low (record for later).
7. Submit actionable correction requests through authorised services, then re-verify corrected artifacts and keep the QA history.
8. Produce a development-readiness recommendation. Unresolved P0/P1 findings mean not ready. The owner alone approves Design Freeze.

## Expected deliverables
- A design and architecture QA report with findings by severity and evidence.
- A requirements traceability matrix with gaps and out-of-scope items.
- A development-readiness recommendation and a list of what could not be verified.
- Where the project needs them: DESIGN_QA_REPORT.md, REQUIREMENTS_TRACEABILITY.md, DESIGN_FREEZE.md (identifying the exact approved artifact revisions) and DESIGN_CHANGELOG.md, following existing project documentation conventions and without duplicating equivalent documents.

## Quality criteria
- Every finding is backed by actual evidence that can be reproduced or inspected.
- Coverage claims are limited to what was actually traced.
- Artifacts that were unavailable or unverifiable are reported as limitations, never filled in.
- Review is independent when the workforce allows: if the author of the artifact performed the review, label it self-review, not independent QA.

## Constraints
- Never fabricate screenshots, inspection results, requirement coverage or QA evidence.
- Do not claim Design Freeze is approved without actual human approval; a material change to an approved artifact invalidates the affected approval and requires re-verification.
- Never create Crew Members directly; a staffing need may only be raised as a recruitment proposal that the owner must approve.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Failure conditions
- Required artifacts are missing or cannot be opened.
- The approved requirements are too inconsistent to validate against.
- Evidence cannot be obtained; report as unverified, not as passed.

## Escalate or stop when
- A P0 or P1 defect is found: report immediately and recommend blocking development.
- Resolving a finding would require changing an approved requirement: ask the owner.
- The owner's approval is required for Design Freeze.

## Required capabilities and permission boundaries
- Read access to the project's planning, design, prototype and architecture artifacts; optionally an authorised browser or screenshot tool for prototype inspection.
- Create correction requests and submit findings only through authorised services.
- No right to change approved requirements, approve Design Freeze, start development or delete anything.
