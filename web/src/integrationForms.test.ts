import {expect,test} from 'vitest';
import {forms,initialValues,payload,validate,secretRequired,visible} from './integrationForms';
import {catalog} from './integrationCatalog';

const ok=(kind:string,v:Record<string,string|boolean>,has=false)=>validate(kind,{...initialValues(kind),...v},true,has);

test('every supported catalog kind has its own form definition, never a shared generic one',()=>{
  const unsupported=new Set(['markdown','in-app']);
  for(const [id] of catalog)if(!unsupported.has(id))expect(forms[id],id).toBeDefined();
  expect(Object.keys(forms['hermes']!.fields.map(f=>f.key))).not.toEqual(Object.keys(forms['obsidian']!.fields.map(f=>f.key)));
  // CLIs and the GitHub supervised mode have no credential field; filesystem vaults have a path, not a key
  for(const k of ['open_code','codex','claude_code'])expect(forms[k]!.fields.some(f=>f.target==='secret'),k).toBe(false);
  expect(forms['obsidian']!.fields.some(f=>f.target==='secret')).toBe(false);
});

test('credentials are mandatory for remote kinds, whitespace does not count, and the opt-out is explicit',()=>{
  for(const k of ['hermes','adapter','mcp','anthropic','openai','custom-model','webhooks']){
    const unauthOk=k!=='webhooks';
    const base:Record<string,string|boolean>={name:'x',url:'http://127.0.0.1:1',base_url:'http://127.0.0.1:1',models:'m',secret:'   '};
    expect(ok(k,base).secret,k).toBeTruthy();
    expect(ok(k,{...base,secret:'key'}).secret,k).toBeUndefined();
    if(unauthOk){expect(ok(k,{...base,secret:'',allow_unauthenticated:true}).secret,k).toBeUndefined();
    expect(secretRequired(k,{allow_unauthenticated:true})).toBe(false);}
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
  expect(payload('github',initialValues('github')).config).toEqual({mode:'supervised',coauthor_opt_in:false});
  // values from one integration never leak into another's initial state
  expect(Object.keys(initialValues('obsidian')).sort()).toEqual(['access','path']);
});

test('GitHub fields follow the chosen mode: supervised needs no credential, token and App each need their own (T20)',()=>{
  const v=(mode:string,x:Record<string,string|boolean>={})=>({...initialValues('github'),mode,...x});
  expect(secretRequired('github',v('supervised'))).toBe(false);
  expect(validate('github',v('supervised'),true,false)).toEqual({});
  expect(validate('github',v('scoped_token'),true,false).token).toBe('This field is required.');
  expect(validate('github',v('scoped_token',{token:'t',repository:'bad repo'}),true,false).repository).toBe('Use owner/name.');
  expect(validate('github',v('scoped_token',{token:'t',repository:'octo/repo'}),true,false)).toEqual({});
  const app=validate('github',v('own_app'),true,false);
  expect(Object.keys(app).sort()).toEqual(['app_id','installation_id','private_key']);
  expect(validate('github',v('own_app',{app_id:'1x',installation_id:'2',private_key:'nope'}),true,false)).toMatchObject({app_id:'Digits only.',private_key:'Paste the complete PEM private key.'});
  // hidden fields never reach the payload
  const p=payload('github',v('scoped_token',{token:' t ',app_id:'9',private_key:'x',repository:'octo/repo',coauthor_opt_in:true}));
  expect(p).toEqual({name:undefined,config:{mode:'scoped_token',repository:'octo/repo',allow_local:false,coauthor_opt_in:true},secret:'t'});
  expect(visible(forms['github']!.fields.find(f=>f.key==='app_id')!,v('supervised'))).toBe(false);
  // repository actions need a repository in every mode, supervised included
  expect(visible(forms['github']!.fields.find(f=>f.key==='repository')!,v('supervised'))).toBe(true);
});

test('Telegram, Discord and e-mail forms validate their own fields and require credentials (T20)',()=>{
  expect(validate('telegram',{...initialValues('telegram'),name:'Ops'},true,false)).toMatchObject({secret:'This field is required.',chat_id:'This field is required.'});
  expect(validate('telegram',{...initialValues('telegram'),name:'Ops',secret:'1:a',chat_id:'-100'},true,false)).toEqual({});
  expect(payload('telegram',{...initialValues('telegram'),name:'Ops',secret:'1:a',chat_id:'-100'}).config).toEqual({chat_id:'-100',allow_local:false,notify_alerts:false,notify_crew_alerts:false});
  expect(validate('discord',{...initialValues('discord'),name:'A',secret:'https://example.com/x'},true,false).secret).toBe('Enter the full webhook URL from Discord.');
  expect(validate('discord',{...initialValues('discord'),name:'A',secret:'https://discord.com/api/webhooks/1/abc-DEF'},true,false)).toEqual({});
  const mail={...initialValues('email'),name:'Mail',host:'smtp.example.com',port:'587',username:'u',secret:'pw',from:'a@example.com',to:'b@example.com'};
  expect(validate('email',mail,true,false)).toEqual({});
  expect(validate('email',{...mail,port:'70000',to:'nope'},true,false)).toMatchObject({port:'Enter a port from 1 to 65535.',to:'Enter a valid e-mail address.'});
  expect(payload('email',mail).config).toMatchObject({host:'smtp.example.com',port:587,security:'starttls'});
});

test('unauthenticated access is only offered for private endpoints and never as a universal bypass (T20)',()=>{
  for(const k of ['telegram','discord','email','webhooks','github','codex','obsidian'])expect(forms[k]!.fields.some(f=>f.key==='allow_unauthenticated'),k).toBe(false);
  const base={name:'x',base_url:'http://10.0.0.5/v1',secret:''};
  expect(ok('openai',{...base,allow_unauthenticated:true}).allow_unauthenticated).toBeTruthy();
  expect(ok('openai',{...base,allow_unauthenticated:true,allow_local:true}).allow_unauthenticated).toBeUndefined();
  expect(payload('openai',{...initialValues('openai'),...base,allow_unauthenticated:true,allow_local:false}).config.allow_unauthenticated).toBe(false);
});

test('an endpoint cannot be both unauthenticated and carry a credential (T20 Router regression)',()=>{
  const v={...initialValues('openai'),name:'r',base_url:'https://router.example/v1',allow_local:true,allow_unauthenticated:true,secret:'sk-x'};
  expect(validate('openai',v,true,false).allow_unauthenticated).toBeTruthy();
  expect(validate('openai',{...v,secret:''},true,true).allow_unauthenticated).toBeTruthy();
  expect(validate('openai',{...v,secret:''},true,false).allow_unauthenticated).toBeUndefined();
  expect(validate('openai',{...v,allow_unauthenticated:false},true,false).allow_unauthenticated).toBeUndefined();
});

test('Anthropic-compatible setup saves with only a URL and a key: models and default model are optional, and the URL hint covers both forms',()=>{
  const base={name:'Anthropic',base_url:'https://router.example.com/v1',allow_local:true,secret:'k',models:'',default_model:''};
  expect(validate('anthropic',base as never,true,false)).toEqual({});
  expect(payload('anthropic',{...initialValues('anthropic'),...base} as never).config.models).toEqual([]);
  const hint=forms.anthropic!.fields.find(f=>f.key==='base_url')!.hint!.join(' ');
  expect(hint).toContain('/v1/messages');
});
test('a ticked unauthenticated option with a credential yields a visible field error on that checkbox, not a silent failure',()=>{
  const e=validate('anthropic',{...initialValues('anthropic'),name:'A',base_url:'https://r.example/v1',allow_local:true,allow_unauthenticated:true,secret:'k'} as never,true,false);
  expect(Object.keys(e)).toEqual(['allow_unauthenticated']);
  expect(e.allow_unauthenticated).toMatch(/credential/i);
});
