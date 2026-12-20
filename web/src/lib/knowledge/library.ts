export type NativeNote = { id:string; title:string; markdown:string; version:number; source:'native'|'imported'|'obsidian'; updatedAt:number; conflict?:'none'|'pending' };
export type Template = { id:string; name:string; tree:unknown; version:number };
export type HistoryEntry = { id:string; noteId:string; version:number; markdown:string; createdAt:number };
export function validateTemplate(t:Template):Template { if(!t.id||!t.name.trim()||t.version<1) throw new Error('invalid template'); return structuredClone(t); }
export function instantiateTemplate(t:Template):unknown { return structuredClone(validateTemplate(t).tree); }
export function createNativeNote(id:string,title:string,markdown:string,now=Date.now()):NativeNote { if(!id||!title.trim()) throw new Error('invalid note'); return {id,title:title.trim(),markdown,version:1,source:'native',updatedAt:now,conflict:'none'}; }
export function saveNote(note:NativeNote,markdown:string,expectedVersion:number,now=Date.now()):NativeNote { if(note.version!==expectedVersion) throw new Error('revision conflict'); return {...note,markdown,version:note.version+1,updatedAt:now}; }
export function recordHistory(note:NativeNote):HistoryEntry { return {id:`${note.id}:${note.version}`,noteId:note.id,version:note.version,markdown:note.markdown,createdAt:note.updatedAt}; }
export function restoreHistory(note:NativeNote,entry:HistoryEntry,now=Date.now()):NativeNote { if(entry.noteId!==note.id) throw new Error('history scope mismatch'); return saveNote(note,entry.markdown,note.version,now); }
export function externalSyncState(note:NativeNote,enabled:boolean,available:boolean):'disabled'|'native_only'|'ready'|'conflict' { if(!enabled)return 'disabled'; if(note.conflict==='pending')return 'conflict'; return available?'ready':'native_only'; }
