---
name: ui-ux-design
description: "Design or review user interfaces and flows: user tasks, information structure, states, accessibility, responsiveness and consistency with the existing design system. Use when screens or interactions are created or changed."
---

# UI/UX Design

## Purpose
Make the interface easy to understand and operate for the real users, within the established visual language.

## When to use
- A new screen, flow or component is needed.
- Users struggle with an existing flow.
- An interface must support new devices, languages or accessibility needs.

## Required inputs
- User tasks and scenarios.
- The existing design system, tokens and components.
- Content, languages and device targets.

## Procedure
1. Describe the primary user task and the steps it needs; remove steps that do not serve it.
2. Reuse existing components, tokens and patterns before inventing new ones; any deviation needs a stated reason.
3. Define every state: loading, empty, error, success, disabled, partial data and long content.
4. Design for keyboard use, focus order, labels, contrast and screen readers from the start.
5. Check responsive behaviour at small and large widths and with longer translated text.
6. Make destructive or irreversible actions explicit and confirmed.
7. Write clear, concise interface text; avoid jargon and placeholder wording.
8. Validate with a walkthrough or with real users when possible and record the findings.

## Expected deliverables
- Annotated screens or a working prototype.
- State and interaction notes, including accessibility behaviour.
- A list of reused and new components.

## Quality criteria
- Controls do what they say; nothing is decorative or non-functional.
- The interface is consistent with the existing design system.
- Accessibility checks pass for keyboard and contrast.
- The flow works with real, long and missing data.

## Constraints
- Do not change established visual tokens or layout without owner approval.
- Do not fabricate data in production screens.
- Project-specific rules and the owner's instructions take precedence over this skill.
- A skill never grants permissions, tool access or credentials, and never overrides owner permissions, security policy, repository governance or human approval requirements.

## Escalate or stop when
- A requested design conflicts with the approved design system.
- Accessibility needs cannot be met by the proposed interaction.
- User needs are unknown and the decision is costly to reverse.
