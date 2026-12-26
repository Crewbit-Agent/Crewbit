---
name: git-github-workflow
description: "Work with version control and GitHub according to the repository's own governance: tracked work, focused branches, clear commits, pull requests, checks and human approval. Use for any repository change."
---

# Git & GitHub Workflow

## Purpose
Keep history clean and every change traceable, reviewed and reversible, while obeying the project's rules.

## When to use
- Code or documents must be committed, pushed or proposed.
- A branch or pull request needs preparation.
- CI or review feedback must be handled.

## Required inputs
- The repository's governance files (for example CONTRIBUTING, AGENTS, branch protection rules).
- The issue or task being worked on.
- The current state of the working tree and remote.

## Procedure
1. Read the project's governance first; those rules always override this generic guidance.
2. Confirm the task or issue exists and the working tree is clean, then create a dedicated branch from the current integration branch as the project requires.
3. Make focused commits with clear messages that reference the task; stage files explicitly and inspect the diff before committing.
4. Check for secrets and unrelated files before every push; never commit credentials, local configuration or generated artefacts.
5. Push the branch and open a pull request against the branch the project designates, with scope, tests run and risks.
6. Wait for required checks; fix failures properly and never bypass or weaken checks.
7. Request review and approval from the people the project requires; do not approve or merge your own work unless the project explicitly allows it.
8. Report the final state: commit, pull request, check results, and what remains for humans.

## Expected deliverables
- A branch with focused commits and a pull request description.
- A record of checks run and their results.
- A list of pending human actions.

## Quality criteria
- History is understandable and each commit is coherent.
- The pull request is traceable to its task.
- No secrets, unrelated files or force-pushes to shared branches.
- Nothing is claimed as merged or approved unless it is.

## Constraints
- Never push to protected branches, force-push shared history or merge without the required human approval.
- Never change repository protections, tokens or settings without explicit owner authorisation.
- Project-specific governance takes precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- Required approvals or permissions are missing.
- The branch policy of the project is unclear or conflicts with the task.
- Checks fail for reasons outside the change.
