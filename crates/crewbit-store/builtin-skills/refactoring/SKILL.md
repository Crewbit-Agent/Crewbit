---
name: refactoring
description: "Improve the internal structure of code without changing its behaviour, in small verified steps. Use to reduce complexity, duplication and risk before or after feature work."
---

# Refactoring

## Purpose
Make code easier to understand and change while proving that behaviour stays the same.

## When to use
- Code is hard to change or understand.
- A planned feature is blocked by existing structure.
- Duplication or dead code causes bugs.

## Required inputs
- The code to improve and the reason.
- Existing tests, or the ability to add characterisation tests.
- The agreed scope boundary.

## Procedure
1. State the goal and the boundary of the refactor; do not mix it with behaviour changes.
2. Ensure tests cover current behaviour; add characterisation tests where missing before changing anything.
3. Change in small steps (rename, extract, move, simplify); run the tests after each step.
4. Keep public interfaces stable unless a change is approved; update callers in the same step.
5. Remove dead code only when its absence is confirmed by search and tests.
6. Re-run linters, type checks and the full relevant suite; compare behaviour and performance if relevant.
7. Review the diff: it should read as structure changes only.
8. Document the new structure and the reasons.

## Expected deliverables
- A behaviour-preserving change with passing tests.
- A short note explaining the structure change and its benefit.

## Quality criteria
- No behaviour change is observable through tests or contracts.
- Complexity or duplication measurably decreases.
- The diff is reviewable in pieces.

## Constraints
- Never combine a refactor with a feature or bug fix in the same step.
- Do not change database schemas or public contracts without approval.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- Tests are insufficient and cannot be added safely.
- The refactor expands beyond the approved boundary.
- A hidden behaviour change is discovered.
