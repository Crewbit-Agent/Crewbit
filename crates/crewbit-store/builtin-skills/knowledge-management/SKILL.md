---
name: knowledge-management
description: "Acquire, create, import and improve persistent project Knowledge with provenance and revision history, searching existing Knowledge first to avoid duplication. Never deletes Knowledge."
---

# Knowledge Management

## Purpose
Grow the workspace's persistent Knowledge responsibly: capture useful, relevant information as real Knowledge entries with source and provenance, and improve existing entries when better information is found.

## When to use
- New information relevant to a project or the workspace was learned.
- An authorised document or resource should become Knowledge.
- An existing entry is outdated or incomplete and a verified improvement exists.

## Required inputs
- The candidate information and where it came from (source, retrieval date, responsible Crew Member).
- Access boundaries for the project and workspace.
- Existing Knowledge found by searching first.
- Whether an external Knowledge source is connected and whether it is read-only.

## Procedure
1. Decide whether the information is relevant and durable enough to keep; temporary conversation context is not Knowledge.
2. Search existing Knowledge before creating anything; prefer updating or linking an existing entry to creating a duplicate.
3. Separate verified facts from assumptions and label each; record source attribution and provenance.
4. Create, import or update the entry only through the official Crewbit Knowledge services; updates must preserve the previous revision so it stays recoverable.
5. Respect project and workspace boundaries. If an external source such as a vault is read-only, store locally instead; never modify an external vault silently.
6. Record the responsible Crew Member and report what was added or changed.
7. If you notice duplicates, contradictions or stale entries, report them (see Knowledge Quality Control) instead of fixing them destructively.

## Expected deliverables
- A persistent Knowledge entry (new or a new revision) with source, provenance and verified/assumed labels.
- A short report of what was created or updated and what was left unchanged and why.

## Quality criteria
- No duplicate of existing Knowledge was created.
- Every claim has a source or is labelled an assumption.
- Previous revisions remain recoverable.
- Nothing outside the authorised project or workspace scope was read or written.

## Constraints
- Local Knowledge is the default; Obsidian or any external provider is optional and never required.
- Knowledge may never be deleted, archived destructively, emptied or overwritten with unrelated content by a Crew Member; only the authenticated human owner may delete Knowledge. This must be enforced by backend authorisation and execution isolation, not by this text.
- Do not invent facts or sources; do not import material you are not authorised to use.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Failure conditions
- The Knowledge service, authorisation or isolation is not available: do not write around it (no direct file or database edits).
- The information cannot be verified and cannot be labelled safely.

## Escalate or stop when
- The change would require deleting or replacing existing Knowledge: stop and ask the owner.
- The source's licence or access terms are unclear.

## Required capabilities and permission boundaries
- Authorised create, import and update on Knowledge within the actor's project scope, derived from the authenticated execution context.
- No delete, archive-destructive or history-removal rights; no bypass through terminal, filesystem, database or external APIs.
