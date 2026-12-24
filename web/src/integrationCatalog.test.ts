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

const ids=(group:string)=>integrationCatalog(undefined,true).filter(m=>m.group===group).map(m=>m.id);

test('runtime and provider catalog order, counts and uniqueness (#145)',()=>{
  expect(ids('runtime')).toEqual(['hermes','open_code','codex','claude_code','adapter','mcp']);
  expect(ids('models')).toEqual(['anthropic','openai','custom-model']);
  const all=integrationCatalog(undefined,true);
  expect(new Set(all.map(m=>m.id)).size).toBe(all.length);
  expect(all).toHaveLength(17);
});

test('no vendor router entry remains; providers are protocol based',()=>{
  const all=integrationCatalog(undefined,true).concat(integrationCatalog(undefined,false));
  expect(all.some(m=>m.id==='router'||/9router/i.test(`${m.id} ${m.name} ${m.description}`))).toBe(false);
  const anthropic=integrationCatalog(undefined,true).find(m=>m.id==='anthropic')!;
  expect(anthropic.name).toBe('Anthropic-compatible API');
  expect(anthropic.description).toContain('Anthropic Messages API');
  expect(integrationCatalog(undefined,true).find(m=>m.id==='openai')!.description).toContain('OpenAI API');
});

test('Claude Code state comes only from the registry; providers never get a connection',()=>{
  const cc={...descriptor,kind:'claude_code' as const,transport:'cli' as const};
  const none=integrationCatalog({manual_mode:true,supported:[cc],configured:[]},true).find(m=>m.id==='claude_code')!;
  expect(none).toMatchObject({name:'Claude Code',glyph:'terminal',status:'Not configured',healthy:false});
  expect(none.adapter?.transport).toBe('cli');
  const absent=integrationCatalog({manual_mode:true,supported:[],configured:[]},true).find(m=>m.id==='claude_code')!;
  expect(absent.status).toBe('Status unavailable');
  const ok=integrationCatalog({manual_mode:false,supported:[cc],configured:[{...cc,enabled:true,health:'healthy'}]},false).find(m=>m.id==='claude_code')!;
  expect(ok.status).toBe('Sehat');
  const models=integrationCatalog({manual_mode:false,supported:[cc],configured:[{...cc,enabled:true,health:'healthy'}]},true).filter(m=>m.group==='models');
  expect(models.every(m=>!m.adapter&&!m.connection&&m.status==='Status unavailable')).toBe(true);
});

import {existsSync,readFileSync} from 'node:fs';
import {brandLogos,catalog} from './integrationCatalog';

test('brand logo registry: known ids, local sanitized SVG files, generic fallbacks elsewhere (#149)',()=>{
  const known=new Set<string>(catalog.map(c=>c[0]));
  expect(Object.keys(brandLogos).sort()).toEqual(['anthropic','discord','github','mcp','obsidian','open_code','openai','telegram']);
  for(const id of Object.keys(brandLogos))expect(known.has(id),id).toBe(true);
  for(const {file} of Object.values(brandLogos)){
    const path=`public/assets/integrations/${file}.svg`;
    expect(existsSync(path),path).toBe(true);
    const svg=readFileSync(path,'utf8');
    expect(svg).toMatch(/^<svg[^>]*xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);
    expect(svg).not.toMatch(/<script|<style|<image|<foreignObject|href=|xlink:|https?:\/\/(?!www\.w3\.org)|\son[a-z]+=/i);
  }
  // no brand file is registered twice, and entries without a verified official asset keep their glyph
  expect(new Set(Object.values(brandLogos).map(l=>l.file)).size).toBe(Object.keys(brandLogos).length);
  const items=integrationCatalog(undefined,true);
  for(const id of ['hermes','codex','claude_code','adapter','custom-model','markdown','in-app','email','webhooks'])expect(items.find(m=>m.id===id)?.logo,id).toBeUndefined();
  expect(items.find(m=>m.id==='github')?.logo).toEqual({file:'github',kind:'mono'});
});
