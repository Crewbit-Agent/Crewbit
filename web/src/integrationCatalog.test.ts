import {expect,test} from 'vitest';
import type {AgentRegistry} from './lib/api/auth';
import {integrationCatalog} from './integrationCatalog';

const descriptor:AgentRegistry['supported'][number]={
  kind:'hermes',transport:'mcp',enabled:false,health:'unconfigured',capabilities:[]
};

test('support alone does not establish a connection',()=>{
  const items=integrationCatalog({manual_mode:true,supported:[descriptor],configured:[]},true);
  expect(items.find(m=>m.id==='hermes')?.status).toBe('Not configured');
  expect(items.some(m=>m.connection||m.healthy||m.attention)).toBe(false);
  expect(integrationCatalog(undefined,false).every(m=>!m.adapter)).toBe(true);
});

test('configured runtime state cannot leak into provider metadata',()=>{
  const items=integrationCatalog({manual_mode:false,supported:[descriptor],configured:[
    {...descriptor,enabled:true,health:'degraded'},
    {...descriptor,kind:'custom',enabled:true,health:'healthy'},
    {...descriptor,kind:'codex',health:'healthy'}
  ]},true);
  expect(items.filter(m=>m.healthy).map(m=>m.id)).toEqual(['custom']);
  expect(items.filter(m=>m.attention).map(m=>m.id)).toEqual(['hermes']);
  expect(items.find(m=>m.id==='codex')?.status).toBe('Disabled');
  expect(items.filter(m=>m.group==='models').every(m=>!m.adapter)).toBe(true);
});
