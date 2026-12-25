import {expect,test} from 'vitest';
import {groups as navGroups} from './navigation';
import {catalog,groups} from './integrationCatalog';
import {forms} from './integrationForms';

// Canonical product vocabulary (TERMINOLOGY.md): legacy phrases must not return to user-facing strings.
const LEGACY=/\bLLM\b|Agent Management|Agent Runtime|Agent Profile|Agent Integration|MCP Integration|Create with (AI|Agent)/i;
const flat=(v:unknown):string[]=>typeof v==='string'?[v]:Array.isArray(v)?v.flatMap(flat):v&&typeof v==='object'?Object.values(v).flatMap(flat):[];

test('integration categories use Engines, Brains, Tools, Knowledge, Source Control, Notifications',()=>{
  expect(groups.map(g=>g[0])).toEqual(['runtime','models','tools','memory','source','channels']);
  expect(groups.map(g=>g[1].split(' — ')[0])).toEqual(['Engines','Brains','Tools','Knowledge','Source Control','Notifications']);
  expect(groups.map(g=>g[2].split(' — ')[0])).toEqual(['Engine','Brain','Tools','Knowledge','Kontrol Versi','Notifikasi']);
  const byGroup=(g:string)=>catalog.filter(c=>c[1]===g).map(c=>c[0]);
  expect(byGroup('tools')).toEqual(['mcp']);
  expect(byGroup('memory')).toEqual(['obsidian','markdown']);
});
test('official product names are preserved',()=>{
  const names=catalog.map(c=>c[2]);
  for(const n of ['Hermes Agent','OpenCode','Codex','Claude Code','HTTP Agent Adapter','MCP Server','GitHub App','Obsidian Vault','Telegram','Discord'])expect(names).toContain(n);
});
test('no legacy terminology in navigation, catalog or integration forms',()=>{
  const strings=[...flat(navGroups),...flat(catalog),...flat(groups),...flat(forms)];
  expect(strings.filter(s=>!s.startsWith('http')&&LEGACY.test(s))).toEqual([]);
});
