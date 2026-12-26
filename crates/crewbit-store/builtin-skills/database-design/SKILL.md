---
name: database-design
description: "Design or change a data model and its storage: entities, relationships, constraints, indexes, migrations and data lifecycle. Use when persistent data is created, altered or queried in new ways."
---

# Database Design

## Purpose
Produce a correct, evolvable schema whose integrity is enforced by the database and whose migrations are safe.

## When to use
- A feature introduces or changes persistent data.
- Queries are slow or inconsistent.
- A migration or data clean-up must be planned.

## Required inputs
- Requirements and the main read/write access patterns.
- Current schema, migrations and data volumes.
- Retention, privacy and backup requirements.

## Procedure
1. List entities, their identifiers and relationships; normalise first, denormalise only for a measured need.
2. Define types, nullability, defaults, uniqueness and foreign keys; let the database enforce invariants.
3. Design indexes from the real access patterns and note their write cost.
4. Plan migrations as small, ordered, repeatable steps; prefer additive changes and keep rollback or a restore path.
5. Decide how existing rows are migrated and verify counts and constraints afterwards.
6. Consider concurrency: transactions, optimistic versions, uniqueness races.
7. Decide retention, deletion and auditability; keep secrets out of plain columns.
8. Document the model with a diagram or table list and example queries.

## Expected deliverables
- Schema definition or migration scripts.
- A short data dictionary and the key queries it serves.
- A migration and rollback note including data checks.

## Quality criteria
- Invariants are expressed as constraints, not only in application code.
- Migrations never rewrite history that was already applied.
- Every index has a documented query that needs it.
- Personal or secret data is minimised and protected.

## Constraints
- Never run a destructive migration against real data without a verified backup and owner approval.
- Do not store credentials or tokens in ordinary tables.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A change would lose or corrupt existing data.
- The access patterns are unknown and the design depends on them.
- The migration cannot be made reversible or verifiable.
