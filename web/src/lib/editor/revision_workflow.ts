import type { EditorNode } from './model';
export type EditProposal = { id:string; baseRevision:number; nodeIds:string[]; patch:Record<string,unknown>; status:'pending'|'applied'|'discarded'; comment?:string };
function clone<T>(v:T):T{return JSON.parse(JSON.stringify(v)) as T;}
function find(root:EditorNode,id:string):EditorNode|undefined{if(root.id===id)return root;for(const c of root.children){const n=find(c,id);if(n)return n;}return undefined;}
export function createProposal(id:string,baseRevision:number,nodeIds:string[],patch:Record<string,unknown>,comment?:string):EditProposal{if(!id||baseRevision<1||nodeIds.length===0)throw new Error('invalid proposal');return {id,baseRevision,nodeIds:[...new Set(nodeIds)],patch:clone(patch),status:'pending',comment};}
export function discardProposal(p:EditProposal):EditProposal{return {...p,status:'discarded'};}
export function applyProposal(root:EditorNode,p:EditProposal,currentRevision:number):EditorNode{if(p.status!=='pending'||p.baseRevision!==currentRevision)throw new Error('stale or resolved proposal');const next=clone(root);for(const id of p.nodeIds){const node=find(next,id);if(!node)throw new Error('proposal scope mismatch');Object.assign(node,p.patch);}return next;}
export function markApplied(p:EditProposal):EditProposal{if(p.status!=='pending')throw new Error('proposal resolved');return {...p,status:'applied'};}
