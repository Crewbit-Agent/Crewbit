import {expect,test} from 'vitest';
import {forms,initialValues,payload,validate,secretRequired} from './integrationForms';
import {catalog} from './integrationCatalog';

const ok=(kind:string,v:Record<string,string|boolean>,has=false)=>validate(kind,{...initialValues(kind),...v},true,has);

test('every supported catalog kind has its own form definition, never a shared generic one',()=>{
  const unsupported=new Set(['telegram','discord','email','markdown','in-app']);
  for(const [id] of catalog)if(!unsupported.has(id))expect(forms[id],id).toBeDefined();
  expect(Object.keys(forms['hermes']!.fields.map(f=>f.key))).not.toEqual(Object.keys(forms['obsidian']!.fields.map(f=>f.key)));
  // CLIs and the GitHub supervised mode have no credential field; filesystem vaults have a path, not a key
  for(const k of ['open_code','codex','claude_code','github'])expect(forms[k]!.fields.some(f=>f.target==='secret'),k).toBe(false);
  expect(forms['obsidian']!.fields.some(f=>f.target==='secret')).toBe(false);
});

test('credentials are mandatory for remote kinds, whitespace does not count, and the opt-out is explicit',()=>{
  for(const k of ['hermes','adapter','mcp','anthropic','openai','custom-model','webhooks']){
    const base:Record<string,string|boolean>={name:'x',url:'http://127.0.0.1:1',base_url:'http://127.0.0.1:1',models:'m',secret:'   '};
    expect(ok(k,base).secret,k).toBeTruthy();
    expect(ok(k,{...base,secret:'key'}).secret,k).toBeUndefined();
    expect(ok(k,{...base,secret:'',allow_unauthenticated:true}).secret,k).toBeUndefined();
    expect(secretRequired(k,{allow_unauthenticated:true})).toBe(false);
  }
  // editing keeps the stored credential when the field is left empty
  expect(ok('openai',{name:'x',base_url:'http://h/v1',secret:''},true).secret).toBeUndefined();
});

test('endpoint fields validate syntax and Hermes rejects a /v1 suffix instead of rewriting it',()=>{
  expect(ok('openai',{name:'x',base_url:'',secret:'k'}).base_url).toBe('This field is required.');
  for(const bad of ['example.com','ftp://h','http://u:p@h/','http://h/?q=1','http://h/#f','http:// h'])expect(ok('openai',{name:'x',base_url:bad,secret:'k'}).base_url,bad).toBeTruthy();
  expect(ok('openai',{name:'x',base_url:'http://127.0.0.1:20128/v1',secret:'k'}).base_url).toBeUndefined();
  expect(ok('hermes',{url:'http://127.0.0.1:8642/v1',secret:'k'}).url).toBe('Use the server root without /v1.');
  expect(ok('hermes',{url:'http://127.0.0.1:8642',secret:'k'}).url).toBeUndefined();
  expect(ok('custom-model',{name:'x',base_url:'http://h',secret:'k',models:''}).models).toBeTruthy();
  expect(ok('obsidian',{path:'relative',access:'read_only'}).path).toBeTruthy();
  expect(ok('obsidian',{path:'/a/../b',access:'read_only'}).path).toBeTruthy();
  expect(ok('obsidian',{path:'/vault',access:'read_only'})).toEqual({});
});

test('payload carries only this kind\'s fields, trims values and never invents others',()=>{
  const p=payload('openai',{...initialValues('openai'),name:' Gateway ',base_url:' http://h/v1 ',models:'a\n b,c',secret:' k ',allow_local:true});
  expect(p).toEqual({name:'Gateway',config:{base_url:'http://h/v1',allow_local:true,allow_unauthenticated:false,models:['a','b','c']},secret:'k'});
  expect(payload('codex',initialValues('codex'))).toEqual({name:undefined,config:{},secret:undefined});
  expect(payload('github',initialValues('github')).config).toEqual({mode:'supervised'});
  // values from one integration never leak into another's initial state
  expect(Object.keys(initialValues('obsidian')).sort()).toEqual(['access','path']);
});
