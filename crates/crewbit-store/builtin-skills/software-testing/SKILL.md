---
name: software-testing
description: "Plan, write and run tests that prove behaviour: unit, integration, end-to-end, regression and failure cases. Use whenever behaviour is added, changed or at risk."
---

# Software Testing

## Purpose
Gather trustworthy evidence that the software does what is required and keeps doing it.

## When to use
- A feature or fix needs verification.
- Coverage of a risky area is weak.
- A release or merge needs confidence.

## Required inputs
- Requirements and acceptance criteria.
- The code or system under test.
- Available test tools and environments.

## Procedure
1. Derive test cases from the acceptance criteria, including boundary values, invalid input, permissions and failure paths.
2. Choose the cheapest level that gives real confidence: many unit tests, fewer integration tests, few end-to-end flows.
3. Make tests deterministic and isolated: fixed data, no reliance on external services, order or wall-clock time.
4. Use realistic data; fixtures must be fake and contain no real credentials or personal data.
5. Write the test, see it fail for the right reason, then see it pass.
6. Run the whole relevant suite and any static checks; investigate flaky tests instead of retrying blindly.
7. Report results faithfully: what passed, what failed, what was not run and why.
8. Keep tests in version control as the permanent proof.

## Expected deliverables
- New or updated automated tests.
- A test report listing executed, failed and unexecuted checks.
- Known gaps and their risk.

## Quality criteria
- Each test fails when the behaviour breaks.
- Failures are diagnosable from their messages.
- No test is weakened or removed just to pass.
- Unrun tests are reported as unverified, never as passed.

## Constraints
- Do not use production data or real credentials in tests.
- Do not contact real external services or run billable calls without explicit owner authorisation.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The environment needed for a test is unavailable.
- A requirement cannot be tested as written.
- Test results contradict the claimed behaviour.
