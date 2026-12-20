export type AgentCapability = 'chat'|'edit'|'execute'|'review';
export type AgentAdapter = { id:string; label:string; available:boolean; capabilities:AgentCapability[] };
export type Skill = { id:string; name:string; description:string; capabilities:AgentCapability[]; enabled:boolean };
export function normalizeAdapters(input:unknown):AgentAdapter[]{if(!Array.isArray(input))return [];return input.filter((x):x is AgentAdapter=>!!x&&typeof x==='object'&&typeof (x as AgentAdapter).id==='string').map(x=>({...x,capabilities:Array.isArray(x.capabilities)?x.capabilities:[]}));}
export function canRun(adapter:AgentAdapter, required:AgentCapability):boolean{return adapter.available&&adapter.capabilities.includes(required);}
export function toggleSkill(skill:Skill):Skill{return {...skill,enabled:!skill.enabled};}
export function enabledSkills(skills:Skill[]):Skill[]{return skills.filter(s=>s.enabled).map(s=>({...s,capabilities:[...s.capabilities]}));}
export function assignSkill(skills:Skill[],id:string,adapter:AgentAdapter):Skill[]{const skill=skills.find(s=>s.id===id);if(!skill||!adapter.available||skill.capabilities.some(c=>!adapter.capabilities.includes(c)))throw new Error('capability mismatch');return skills.map(s=>s.id===id?{...s,enabled:true}:s);}
