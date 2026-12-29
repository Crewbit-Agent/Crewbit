/**
 * In-memory hand-off used when the recruitment review sends the owner to Integrations (#216 Slice B).
 * Same rules as crewDraft: it lives only for the current page session, nothing is written to storage, the server or the
 * URL, and it is dropped once restored or when the owner closes the review without leaving for setup.
 */
export interface RecruitDraft {
  requestId: string;
  /** Revision the owner was looking at; a draft for an older revision is discarded rather than applied over newer data. */
  revision: number;
  fields: Record<string, string | boolean>;
  skills: string[];
  tools: string[];
  knowledge: string[];
  grants: { recruit: boolean; knowledge_write: boolean; skill_write: boolean; report: boolean };
}
let draft: RecruitDraft | undefined;
export const stashRecruitDraft = (d: RecruitDraft): void => { draft = d; };
export const takeRecruitDraft = (requestId: string, revision: number): RecruitDraft | undefined => {
  const d = draft;
  draft = undefined;
  return d && d.requestId === requestId && d.revision === revision ? d : undefined;
};
export const dropRecruitDraft = (): void => { draft = undefined; };
/** The request an unsaved review is waiting to return to (the Crew page reopens it on mount). */
export const pendingRecruitDraft = (): string | undefined => draft?.requestId;
export const hasRecruitDraft = (requestId: string): boolean => draft?.requestId === requestId;
