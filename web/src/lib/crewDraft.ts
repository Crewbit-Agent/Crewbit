/**
 * In-memory hand-off used when the Crew Member form sends the owner to Integrations (#186).
 * It lives only for the current page session: nothing is written to storage, the server or the URL,
 * and it is dropped as soon as the form is restored, cancelled or saved.
 */
export interface CrewDraft {
  editingId: string | undefined;
  fields: Record<string, string | boolean>;
  skills: string[];
}

let draft: CrewDraft | undefined;
let focus = '';

export const stashCrewDraft = (d: CrewDraft): void => { draft = d; };
export const takeCrewDraft = (): CrewDraft | undefined => { const d = draft; draft = undefined; return d; };
export const dropCrewDraft = (): void => { draft = undefined; };

/** Integrations category (an id from `groups`) to preselect once, on the next visit to the page. */
export const requestIntegrationsFocus = (category: string): void => { focus = category; };
export const takeIntegrationsFocus = (): string => { const c = focus; focus = ''; return c; };
