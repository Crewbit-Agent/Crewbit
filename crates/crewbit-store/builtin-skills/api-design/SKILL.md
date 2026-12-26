---
name: api-design
description: "Design or review an interface between components or to external consumers: resources, operations, schemas, errors, versioning and compatibility. Use when an API is created, extended or consumed."
---

# API Design

## Purpose
Create interfaces that are consistent, hard to misuse, documented and compatible over time.

## When to use
- A new endpoint, event or module interface is needed.
- An existing contract must change.
- Consumers report confusing or inconsistent behaviour.

## Required inputs
- Use cases of the consumers.
- Existing API conventions and contracts.
- Security and rate-limit requirements.

## Procedure
1. Identify consumers and their tasks; design from the consumer's side.
2. Follow the conventions already in use (naming, pagination, filtering, error shape) unless there is a reason to change.
3. Define request and response schemas precisely: types, required fields, limits, formats.
4. Define errors with stable machine-readable codes, safe messages and the correct status semantics.
5. Specify authentication, authorisation, idempotency and concurrency control (versions, ETags) for each operation.
6. Plan compatibility: additive changes first, deprecation window for removals, explicit versioning when breaking.
7. Write the contract (for example OpenAPI or typed schemas) and example calls; keep it in version control.
8. List the tests that prove the contract, including failure cases.

## Expected deliverables
- Updated contract and examples.
- Error catalogue and compatibility notes.
- Test list for contract and security behaviour.

## Quality criteria
- The contract is the single source of truth and matches the implementation.
- No endpoint leaks internal details or secrets in errors.
- Breaking changes are explicit and approved.
- Inputs are validated and bounded.

## Constraints
- Do not expose capabilities without matching authorisation.
- Do not break existing consumers silently.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A change cannot be made compatible and consumers cannot be coordinated.
- Authorisation rules are unclear.
- The contract and the running system disagree and the truth is unknown.
