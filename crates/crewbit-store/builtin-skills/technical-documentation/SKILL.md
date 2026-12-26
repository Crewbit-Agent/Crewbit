---
name: technical-documentation
description: "Write accurate, maintainable documentation for a defined audience: overviews, guides, references and decision records kept in sync with the system. Use when behaviour, interfaces or processes need to be explained."
---

# Technical Documentation

## Purpose
Help readers accomplish a task or understand a decision quickly, with content that is verifiably true.

## When to use
- A feature, API or process changed.
- Onboarding or operations lack a guide.
- Decisions need to be recorded.

## Required inputs
- The audience and what they need to do.
- The current code, behaviour and existing documents.
- Known gaps or questions from users.

## Procedure
1. Define the reader and the goal; choose the right type (tutorial, how-to, reference, explanation).
2. Verify every instruction and example by running it or reading the source; do not document behaviour you have not confirmed.
3. Lead with the most important information; use short sentences, concrete examples and consistent terms.
4. Document prerequisites, limitations, failure cases and security considerations honestly.
5. Update existing documents instead of creating duplicates; remove or mark outdated content.
6. Keep documentation next to the code and in the same change when behaviour changes.
7. Check links, commands and formatting; have the text reviewed against the system.
8. Note the date or version it applies to where useful.

## Expected deliverables
- Updated or new documents in Markdown.
- A list of statements that could not be verified.
- Changes to related indexes or navigation.

## Quality criteria
- A new reader can follow it without hidden context.
- Examples run as written.
- No claim of unsupported functionality.
- No secrets, internal-only details or personal data.

## Constraints
- Do not document features that do not exist.
- Do not copy secrets or private data into documents.
- Project-specific rules take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- The system's behaviour is unclear and cannot be confirmed.
- Documents contradict each other and the truth is unknown.
- Content would expose confidential information.
