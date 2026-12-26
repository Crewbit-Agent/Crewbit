---
name: performance-optimization
description: "Measure, analyse and improve speed and resource use based on evidence: baseline, bottleneck, change, re-measure. Use when latency, throughput, memory or startup cost matters."
---

# Performance Optimization

## Purpose
Improve the measured bottleneck with the smallest change, and prove the gain without breaking correctness.

## When to use
- Users or tests report slowness or high resource use.
- A budget (latency, size, memory) is at risk.
- A change may affect performance.

## Required inputs
- The performance goal or budget.
- A way to reproduce the workload.
- The current implementation and environment.

## Procedure
1. Define the metric, workload and target before changing anything.
2. Measure a baseline several times in a stable environment; record variance.
3. Profile to find the real bottleneck; do not optimise by intuition.
4. Change one thing at a time, preferring algorithmic and data-access improvements over micro-tuning.
5. Re-measure under the same conditions; keep the change only if the gain is meaningful.
6. Verify correctness with the full test suite and check resource trade-offs (memory, complexity, readability).
7. Add a regression guard (benchmark or budget check) where practical.
8. Report before/after numbers, method and limitations.

## Expected deliverables
- Measured before/after results and the change.
- A guard or benchmark for the improved path.
- Notes on trade-offs.

## Quality criteria
- Claims are backed by repeatable measurements.
- Behaviour is unchanged.
- Complexity added is justified by the gain.

## Constraints
- Do not run heavy load against shared or production systems without authorisation.
- Do not trade away security or correctness for speed.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The target cannot be reached without a design change.
- Measurements are too noisy to conclude.
- An optimisation would reduce correctness or safety.
