// Crew page internal tabs (#205, Schedule added in #207) and their URL form. `#/agents` is Members; the others are `#/agents/<tab>`.
export const CREW_TABS = ['members', 'organization', 'health', 'recovery', 'schedule'] as const;
export type CrewTab = (typeof CREW_TABS)[number];
export const isCrewTab = (v: string): v is CrewTab => (CREW_TABS as readonly string[]).includes(v);
export const crewHash = (tab: CrewTab) => (tab === 'members' ? '#/agents' : `#/agents/${tab}`);
