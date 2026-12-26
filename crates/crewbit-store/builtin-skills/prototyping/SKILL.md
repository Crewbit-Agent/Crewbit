---
name: prototyping
description: "Build a fast, throwaway or evolving prototype to test an idea, interaction or technical risk before committing to full implementation. Use when uncertainty is high and a cheap experiment can reduce it."
---

# Prototyping

## Purpose
Answer a specific question with the smallest experiment that gives a trustworthy answer.

## When to use
- A design or technical approach is uncertain.
- Stakeholders need something concrete to react to.
- A risky assumption should be tested early.

## Required inputs
- The question the prototype must answer.
- Constraints on time and fidelity.
- Available design assets or sample data.

## Procedure
1. State the question and the evidence that would answer it before building anything.
2. Choose the lowest fidelity that can answer it (sketch, clickable mock, spike, proof of concept).
3. Time-box the work and decide up front what will be thrown away.
4. Use fake or sample data only inside the prototype and label it clearly.
5. Build the minimum path needed; skip polish, security hardening and edge cases unless they are the question.
6. Observe the result, record what was learned, what failed and what remains uncertain.
7. Recommend: proceed, change direction or stop, with the reasons.
8. Do not merge prototype code into production without a proper rewrite or review.

## Expected deliverables
- The prototype and instructions to run or view it.
- A short findings note with the answer to the question and a recommendation.
- A list of follow-up tasks if the idea proceeds.

## Quality criteria
- The prototype answers the stated question.
- Its limits and fake parts are documented.
- Findings are honest, including negative results.
- It is clearly separated from production code.

## Constraints
- Never use real credentials, personal data or production systems in a prototype.
- Do not present prototype behaviour as finished functionality.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The time-box ends without an answer.
- The prototype would require access or data you are not authorised to use.
- Findings contradict approved requirements.
