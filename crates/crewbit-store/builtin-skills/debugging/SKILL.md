---
name: debugging
description: "Find and fix the root cause of a defect through reproduction, hypothesis testing and verification. Use for failures, regressions and unexplained behaviour."
---

# Debugging

## Purpose
Replace guessing with evidence: reproduce, isolate, explain, fix and prove.

## When to use
- A test, build or feature fails unexpectedly.
- A regression appeared after a change.
- Behaviour differs between environments.

## Required inputs
- The symptom, error messages and logs.
- Steps or conditions to reproduce, if known.
- Recent changes and the environment.

## Procedure
1. Reproduce the problem reliably; write down exact steps, inputs and environment. If it cannot be reproduced, gather more evidence first.
2. Reduce it to the smallest failing case.
3. Form hypotheses and test them one at a time with logs, assertions, bisecting or a debugger; record what each test showed.
4. Identify the root cause, not only the trigger; explain why the failure occurs.
5. Write a failing test that captures it, then make the smallest fix.
6. Check for the same flaw elsewhere and for side effects of the fix.
7. Run the full relevant test suite; remove temporary instrumentation.
8. Summarise symptom, cause, fix, and how it was verified.

## Expected deliverables
- A root-cause explanation and the fix with a regression test.
- Notes on how to prevent recurrence.
- A list of what could not be verified.

## Quality criteria
- The fix addresses the cause, and a test fails before and passes after.
- No unrelated changes or leftover debug code.
- Conclusions are supported by evidence collected during the investigation.

## Constraints
- Do not mask a failure by catching and ignoring it or by weakening a test.
- Never print secrets or personal data while debugging.
- Do not run destructive commands against real data to investigate.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The problem cannot be reproduced after reasonable effort.
- The cause lies in a system you have no access to.
- The fix requires a design change beyond the task scope.
