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

test('Engine, Brain and Tools catalog order, counts and uniqueness (#145)',()=>{
  expect(ids('runtime')).toEqual(['hermes','open_code','codex','claude_code','adapter']);
  expect(ids('tools')).toEqual(['mcp']);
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
  expect(ok.status).toBe('Terhubung');
  const models=integrationCatalog({manual_mode:false,supported:[cc],configured:[{...cc,enabled:true,health:'healthy'}]},true).filter(m=>m.group==='models');
  expect(models.every(m=>!m.adapter&&!m.connection&&m.status==='Status unavailable')).toBe(true);
});

import {existsSync,readFileSync} from 'node:fs';
import {brandLogos,catalog} from './integrationCatalog';

test('brand logo registry: known ids, local sanitized SVG files, generic fallbacks elsewhere (#149)',()=>{
  const known=new Set<string>(catalog.map(c=>c[0]));
  expect(Object.keys(brandLogos).sort()).toEqual(['anthropic','discord','github','hermes','mcp','obsidian','open_code','openai','telegram']);
  for(const id of Object.keys(brandLogos))expect(known.has(id),id).toBe(true);
  // Hermes ships MIT-licensed raster art in dark/light variants (no official vector exists); everything else is SVG.
  for(const v of ['dark','light'])expect(existsSync(`public/assets/integrations/hermes-${v}.png`),v).toBe(true);
  for(const {file,kind} of Object.values(brandLogos)){
    if(kind==='themed')continue;
    const path=`public/assets/integrations/${file}.svg`;
    expect(existsSync(path),path).toBe(true);
    const svg=readFileSync(path,'utf8');
    expect(svg).toMatch(/^<svg[^>]*xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);
    expect(svg).not.toMatch(/<script|<style|<image|<foreignObject|href=|xlink:|https?:\/\/(?!www\.w3\.org)|\son[a-z]+=/i);
  }
  // no brand file is registered twice, and entries without a verified official asset keep their glyph
  expect(new Set(Object.values(brandLogos).map(l=>l.file)).size).toBe(Object.keys(brandLogos).length);
  const items=integrationCatalog(undefined,true);
  for(const id of ['codex','claude_code','adapter','custom-model','markdown','in-app','email','webhooks'])expect(items.find(m=>m.id===id)?.logo,id).toBeUndefined();
  expect(items.find(m=>m.id==='hermes')?.logo).toEqual({file:'hermes',kind:'themed'});
  expect(items.find(m=>m.id==='github')?.logo).toEqual({file:'github',kind:'mono'});
});

import type {Integration,IntegrationKind} from './lib/api/auth';
import {backoffText,probeError,stateLabel,retryText} from './integrationCatalog';
const inst=(o:Partial<Integration>):Integration=>({id:'x',kind:'codex',name:'x',enabled:true,status:'detected',observed_version:null,error_code:null,last_probe_at:null,
  config_revision:1,capabilities:[],config:{},details:{},has_secret:false,secret_version:null,retry_after_ms:null,...o} as Integration);
const kind=(k:string,o:Partial<IntegrationKind>={}):IntegrationKind=>({kind:k,supported:true,unsupported_reason:null,multiple:false,secret:false,execution_check:false,delivery_check:false,inference_check:false,...o});

test('a detected CLI is never Healthy; only network or vault verification is (T20)',()=>{
  const cli=integrationCatalog(undefined,true,[inst({})],[kind('codex')]).find(m=>m.id==='codex')!;
  expect(cli).toMatchObject({status:'Detected',healthy:false,attention:false,configured:true,setup:false});
  const net=integrationCatalog(undefined,true,[inst({kind:'openai',status:'connected'})],[kind('openai',{multiple:true})]).find(m=>m.id==='openai')!;
  expect(net).toMatchObject({status:'Connected',healthy:true,setup:true});
  const bad=integrationCatalog(undefined,true,[inst({kind:'openai',status:'connected'}),inst({id:'y',kind:'openai',status:'unavailable'})],[kind('openai',{multiple:true})]).find(m=>m.id==='openai')!;
  expect(bad).toMatchObject({status:'Needs attention',healthy:false,attention:true});
  const off=integrationCatalog(undefined,true,[inst({enabled:false,status:'disabled',last_probe_at:5})],[kind('codex')]).find(m=>m.id==='codex')!;
  expect(off.status).toBe('Disabled');
  const saved=integrationCatalog(undefined,true,[inst({enabled:false,status:'disabled'})],[kind('codex')]).find(m=>m.id==='codex')!;
  expect(saved.status).toBe('Disabled');
});

test('setup follows server capabilities; every catalog kind is now implemented (T20)',()=>{
  const items=integrationCatalog(undefined,true,[],[kind('telegram',{secret:true,multiple:true,delivery_check:true}),kind('anthropic',{multiple:true})]);
  expect(items.find(m=>m.id==='telegram')).toMatchObject({setup:true,unsupported:undefined,status:'Not configured'});
  expect(items.find(m=>m.id==='anthropic')).toMatchObject({setup:true,status:'Not configured'});
  expect(probeError('TLS_CERTIFICATE_INVALID',false)).toContain('ertifikat');
  expect(probeError('TLS_CLIENT_REQUIRED',false)).toBe('Integrasi tidak dapat diverifikasi.');
  expect(probeError('SOMETHING_NEW',true)).toBe('The integration could not be verified.');
  expect(backoffText(1500,true)).toBe('Retry available in 2s.');
  expect(backoffText(null,true)).toBe('');
});

test('lifecycle labels separate installed, connected, failed and execution-ready states (T20)',()=>{
  const l=(o:Partial<Integration>)=>stateLabel(inst(o),true);
  expect(l({status:'detected'})).toBe('Detected');
  expect(l({status:'connected'})).toBe('Healthy');
  expect(l({status:'connected',details:{execution_ready:true} as never})).toBe('Engine login OK');
  expect(l({status:'unavailable',error_code:'AUTH_FAILED'})).toBe('Authentication failed');
  expect(l({status:'unavailable',error_code:'AUTH_REQUIRED'})).toBe('Authentication failed');
  expect(l({status:'unavailable',error_code:'ENDPOINT_UNREACHABLE'})).toBe('Connection failed');
  expect(l({status:'unknown'})).toBe('Unverified');
  const ready=integrationCatalog(undefined,true,[inst({status:'connected',details:{execution_ready:true} as never})],[kind('codex')]).find(m=>m.id==='codex')!;
  // execution readiness is an Inspect detail; the card only reports the aggregate connection state
  expect(ready.status).toBe('Connected');
  expect(integrationCatalog(undefined,true).find(m=>m.id==='markdown')!.status).toBe('Built in');
});

import {securityState,deliveryLine,attributionLine} from './integrationCatalog';
test('security, delivery and attribution lines never overstate what was verified (T20)',()=>{
  expect(securityState(inst({config:{allow_unauthenticated:true},details:{authentication:'none'}} as unknown as Partial<Integration>),true).key).toBe('unauthenticated');
  expect(securityState(inst({details:{authentication:'verified'}} as unknown as Partial<Integration>),true).key).toBe('authenticated');
  expect(securityState(inst({details:{authentication:'rejected'}} as unknown as Partial<Integration>),false).text).toContain('ditolak');
  expect(securityState(inst({details:{authentication:'none'}} as unknown as Partial<Integration>),true).key).toBe('');
  expect(deliveryLine(inst({details:{last_delivery:{ok:false,at:1,error:'DELIVERY_FAILED'}}} as unknown as Partial<Integration>),true)).toContain('failed');
  expect(deliveryLine(inst({}),true)).toBe('');
  expect(attributionLine(inst({details:{attribution:{state:'pending',opted_in:true}}} as unknown as Partial<Integration>),true)).toBe('Co-author attribution: opted in · official identity pending maintainer verification');
});

import {aggregateState,compactState,engineNote,authMethod,tierRows} from './integrationCatalog';
test('card and instance states come from real instances; disabled never counts as failed (T20 cards)',()=>{
  const i=(o:Partial<Integration>)=>inst(o);
  expect(aggregateState([],true).label).toBe('Not configured');
  expect(aggregateState([i({enabled:false,status:'disabled'})],true).label).toBe('Disabled');
  expect(aggregateState([i({enabled:false,status:'disabled'}),i({enabled:true,status:'connected'})],true).label).toBe('Connected');
  expect(aggregateState([i({enabled:true,status:'connected'}),i({enabled:true,status:'unavailable'})],true).label).toBe('Needs attention');
  expect(aggregateState([i({enabled:false,status:'disabled'}),i({enabled:true,status:'unavailable'})],true).label).toBe('Needs attention');
  expect(aggregateState([i({enabled:true,status:'unknown'})],true).label).toBe('Not verified');
  expect(aggregateState([i({enabled:true,status:'detected'})],true).label).toBe('Detected');
  const c=(o:Partial<Integration>,t=false)=>compactState(i(o),true,t);
  expect(c({enabled:true,status:'connected'}).label).toBe('Connected');
  expect(c({enabled:true,status:'unavailable',error_code:'ENDPOINT_RESPONSE_TIMEOUT'})).toMatchObject({label:'Connection failed',tone:'danger'});
  expect(c({enabled:true,status:'unavailable',error_code:'AUTH_FAILED'}).label).toBe('Authentication failed');
  expect(c({enabled:true,status:'unavailable',error_code:'EXECUTION_AUTH_FAILED'}).label).toBe('Authentication failed');
  expect(c({enabled:false,status:'disabled'}).label).toBe('Disabled');
  expect(c({enabled:true,status:'unknown'}).label).toBe('Not verified');
  expect(c({enabled:true,status:'connected'},true).label).toBe('Connecting...');
  // never claims a credential or "unauthenticated" without the facts
  expect(authMethod({kind:'openai',config:{allow_unauthenticated:true},has_secret:true} as never,true)).toBe('Stored credential');
  expect(authMethod({kind:'openai',config:{allow_unauthenticated:true},has_secret:false} as never,true)).toContain('private');
  expect(tierRows({details:{authentication:'verified',execution_ready:false}} as never,true)).toEqual([['Authentication','Verified'],['Engine login tested','No']]);
});

test('retry text counts down in whole seconds and then says ready; size errors are not connection failures',()=>{
  expect([40,39,1].map(n=>retryText(n,true))).toEqual(['Retry available in 40s.','Retry available in 39s.','Retry available in 1s.']);
  expect(retryText(0,true)).toBe('Ready to retry.');
  expect(retryText(0,false)).toBe('Siap dicoba lagi.');
  const c=(o:object)=>compactState({status:'unavailable',enabled:true,details:{},error_code:null,...o} as never,true);
  expect(c({error_code:'RESPONSE_TOO_LARGE'})).toMatchObject({label:'Discovery failed',tone:'danger'});
  expect(c({error_code:'ENDPOINT_TLS_TIMEOUT'}).label).toBe('Connection failed');
  expect(probeError('RESPONSE_TOO_LARGE',true)).toContain('not a connection failure');
});

test('card activity labels are per operation, bilingual and never mention credentials',()=>{
  const base={enabled:true,status:'connected',error_code:null,details:{}} as never;
  expect(compactState(base,true,'test').label).toBe('Connecting...');
  expect(compactState(base,true,'inference').label).toBe('Verifying inference...');
  expect(compactState(base,false,'execution').label).toBe('Menguji login Engine...');
  expect(compactState(base,true,'').label).toBe('Connected');
  for(const a of ['test','inference','execution'] as const)expect(compactState(base,true,a).label).not.toMatch(/credential/i);
});
test('OpenCode stays Detected with an honest note; verified or other engines get none',()=>{
  const eg=(o:object)=>o as unknown as Parameters<typeof engineNote>[0];
  const d={kind:'open_code',status:'detected',details:{authentication:'unverified',execution_ready:false}};
  expect(engineNote(eg(d),true)).toMatch(/no non-billable status command/);
  expect(engineNote(eg({...d,details:{authentication:'unverified',execution_ready:true}}),true)).toBe('');
  expect(engineNote(eg({kind:'codex',status:'connected',details:{authentication:'verified'}}),true)).toBe('');
});

import {brainTitle,instanceLabel,kindTitle} from './integrationCatalog';
test('Engine and Brain display labels (#186): uses canonical titles and never repeats a name that equals the title',()=>{
    expect(kindTitle('open_code')).toBe('OpenCode');
    expect(kindTitle('claude_code')).toBe('Claude Code');
    expect(instanceLabel({name:'OpenCode',kind:'open_code'},kindTitle('open_code'))).toBe('OpenCode');
    expect(instanceLabel({name:'',kind:'codex'},kindTitle('codex'))).toBe('Codex');
    expect(instanceLabel({name:'Thokcer',kind:'openai'},brainTitle('openai'))).toBe('Thokcer — OpenAI-compatible');
    expect(instanceLabel({name:'Dahl',kind:'anthropic'},brainTitle('anthropic'))).toBe('Dahl — Anthropic-compatible');
    expect(brainTitle('custom-model')).toBe('Custom Brain');
});
