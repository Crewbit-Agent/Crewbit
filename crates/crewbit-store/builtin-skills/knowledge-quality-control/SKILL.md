---
name: knowledge-quality-control
description: "Detect and report duplicate, redundant, overlapping, conflicting or outdated Knowledge with evidence, using deterministic checks first. Reports to the owner; never deletes, archives or merges."
---

# Knowledge Quality Control

## Purpose
Keep the Knowledge base trustworthy by finding duplicates, overlap, contradictions, outdated statements and broken source references, and by reporting them to the human owner, who alone decides what to do.

## When to use
- Before creating new Knowledge, to check for existing equivalents.
- After Knowledge was added or changed, or when the owner asks for a check.
- A source reference or statement looks outdated or broken.

## Required inputs
- The Knowledge entries and revisions to compare (a bounded set, not the whole base).
- Existing search results from the native Knowledge search.
- Source references and project association.

## Procedure
1. Start deterministic: exact content hash, then normalised-content hash, then candidate retrieval with the existing full-text search, then bounded text similarity on a small candidate set.
2. Use Brain-assisted semantic comparison only when the deterministic steps are inconclusive, it is authorised and within the configured budget.
3. Classify each finding: exact duplicate, normalised duplicate, redundant, semantically overlapping, contradictory, potentially outdated, or broken or missing source.
4. Collect actual evidence (excerpts, revision ids, hashes). Give a similarity score only when you actually calculated it and state how; distinguish exact duplicates from possible overlap and state confidence or uncertainty.
5. Create one structured report per finding: finding id, type, affected Knowledge ids and titles, revisions, sources, evidence, detection method, score if computed, confidence, recommended human action, reporting Crew Member, project, timestamp.
6. Submit it through the in-app notification service linking to the affected entries, once per unchanged finding (identify findings by resource ids and revisions to avoid repeat notifications).

## Expected deliverables
- Structured quality reports and linked in-app notifications.
- A summary of what was compared and what was not.

## Quality criteria
- No similarity figure or conflict claim without actual evidence.
- Comparisons are bounded and event-driven, not continuous full scans.
- Unchanged findings do not re-notify the owner.

## Constraints
- Never delete, archive, merge destructively, replace or remove revision history of Knowledge; the human owner decides to retain, consolidate, update, archive or delete.
- Do not start unbounded pairwise comparisons; do not require embedding providers, vector databases or external search services.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Failure conditions
- Comparison inputs cannot be read within the actor's authorisation.
- Evidence cannot be produced for a suspected issue: report it as a suspicion with low confidence, not as a finding.

## Escalate or stop when
- A finding involves sensitive content: report it by reference without copying secrets.
- Resolving it would require a destructive change: leave it to the owner.

## Required capabilities and permission boundaries
- Read and search access to Knowledge in scope; permission to submit reports and notifications.
- No delete, archive, merge or update rights are implied.
