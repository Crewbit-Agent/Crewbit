import type { Notice, Project } from '../src/lib/api/auth';
import { expect, type Page } from '@playwright/test';
import { pathToFileURL } from 'node:url';
import { mkdir, writeFile } from 'node:fs/promises';

const directory = process.env.CREWBIT_COMPARE_MATRIX === '1'
  ? '../.internal-state/matrix-evidence' : '../.internal-state/shell-evidence';
const source = '/Users/muhammadabid/Project/Crewbit/sc/docs/design-reference/Crewbit-Design-Source/index.html';

async function geometry(page: Page, populated:boolean,route:string) {
  return page.evaluate(async ({populated,route}) => {
    await document.fonts.ready;
    return ['#shell','.top-line','.brand','.project-picker','.primary-nav','.tools','.under-line','.context-tabs',['prd','roadmap','prototype','wiki'].includes(route) ? '.studio-head' : '.page-heading',...(['integrations','settings'].includes(route)?['.sys-page','.sys-heading','.sys-page .context-tabs',route==='settings'?'.sys-setting-card':'.sys-toolbar',
        ...(route==='integrations'?['.sys-band','#field-ig-category','#ig-results','.sys-group-head','.sys-grid','.sys-card']:route==='notifications'?['#field-nf-category','#field-nf-severity','#field-nf-project','#nf-results',document.querySelector('#nf-results .sys-item')?'.sys-item':'.empty']:[])]:route==='resources'?['.rs-toolbar','#rs-body','.rs-offline','.rs-kpis',
        ...[1,2,3,4].map(index=>'.rs-kpis > .mon-kpi:nth-child('+index+')'),
        '.rs-kpis > .mon-kpi:last-child b + span','.rs-kpis > .mon-kpi:last-child small:last-child',
        '.rs-meter','.rs-main-grid','.rs-chart-panel','.rs-chart','.rs-chart-panel:last-child .rs-chart','.rs-guard','.mon-flow','.rs-break','.rs-workers']:route==='logs'?['.lg-summary','.lg-toolbar','#lg-results']:route==='usage'?['.mon-page','.us-toolbar','#us-body','.mon-kpis','.empty','.us-budget','.us-lifecycle']:['health','recovery'].includes(route)?['.mon-page','.mon-toolbar','.mon-block',...(route==='health'?['.mon-chips','.mon-section-head','#mh-agents','.mon-section','.mon-provider-grid']:['.mon-section-head','#rc-body .mon-kpis','.rc-list-panel','.rc-list-panel .empty','.mon-flow-card','.mon-flow','.rc-provider-table'])]:['agents','skills','workflows'].includes(route)?['.aw-page',...(route==='agents'?['.aw-status-strip','.aw-team','.aw-team-grid','.aw-team-row','[data-action=agView]']:[]),'.k-toolbar','.empty']:['templates','history'].includes(route)?['.k-library','.k-toolbar','#k-results','.empty']:route==='knowledge'?['.k-library','.k-toolbar','#k-results','.k-reader','.k-index','.k-note-body','.k-note-entry']:['ci','releases','issues','branches','repository','pull-requests'].includes(route) ? ['.sys-breadcrumb','.git-work',...(route==='releases'?['.git-release-summary']:[]),'.studio-alert','.empty','.tile-icon',...(route!=='repository'?['.git-bar','#git-list','#git-query']:[])] : route === 'wiki' ? ['.document-layout','.doc-tree','#wiki-q','#wiki-tree','.document-main','.doc-toolbar','.doc-inner','#md-output','.doc-bottom','.doc-meta'] : route === 'prototype' ? ['.studio-head h1','.studio-head .version-chip','.studio-head .pill','.studio-bar','.ed-toolbar','.ed-shell','.ed-left','.ed-canvas-pane','.ed-canvas-label','.ed-viewport','.ed-artboard','.ed-stage','.ed-right'] : route === 'roadmap' ? ['.studio-controls','.map-panel','.map-summary','.map-scroll','.map-content','.phase-labels','.phase-name','.phase-track','.phase-bar','.phase-state'] : route === 'prd' ? ['.studio-bar','.document-layout','.doc-tree','.document-main','.doc-toolbar','.doc-inner','#md-output','.doc-bottom','.doc-meta'] :document.querySelector('dialog[open] #field-title') ? ['dialog[open]','#field-title','#field-description','#field-criteria','#field-level','#dep-list','.drawer .dialog-foot'] :
      document.querySelector('dialog[open].task-detail') ? ['dialog[open]','.task-summary','.task-detail .context-tabs','.detail-panel',document.querySelector('.detail-panel .timeline:not(:empty)') ? '.detail-panel .timeline:not(:empty)' : document.querySelector('.detail-panel .gate') ? '.detail-panel .gate' : document.querySelector('.detail-panel .empty') ? '.detail-panel .empty' : '.criteria'] :
      document.querySelector('dialog[open] #field-level') ? ['dialog[open]','#field-level','#field-sort','dialog[open] .dialog-foot'] :
      route === 'kanban' ? ['.board-page','.board-meta','.toolbar','#board-q','.board-grid','.lane','.task-card'] : route === 'wizard' ? ['dialog[open]','dialog[open] .dialog-head','dialog[open] .dialog-body',...(document.querySelector('#field-name') ? ['#field-name','#field-goal','#field-output'] :
      document.querySelector('#field-knowledgeId') ? ['#field-knowledgeId'] :
      document.querySelector('#field-repo') ? ['#field-owner','#field-repo'] : ['dialog[open] dl']),'dialog[open] .dialog-foot'] : route === 'projects' ? ['.toolbar','#projects-q','.project-grid','.project-card','.project-title','.proj-meta'] : populated ? ['.overview-grid','.metrics','.stat-tile','.attention','.recent'] : ['.empty'])].map(selector => {
      const el = document.querySelector(selector)!;
      if(!el) throw Error(location.protocol+' missing '+selector);
      const {x,y,width,height} = el.getBoundingClientRect();
      const {fontFamily,fontSize,color,backgroundColor,display,gap,padding} = getComputedStyle(el);
      return {selector,tag:el.tagName,parent:el.parentElement?.className.trim(),x,y,width,height,fontFamily,fontSize,color,backgroundColor,display,gap,padding};
    });
  },{populated,route});
}

async function queueSnapshot(app: Page) {
  const response=await app.request.get('/api/v1/resources/current');
  expect(response.ok()).toBe(true);
  const {running,queued,paused}=await response.json();
  for(const count of [running,queued,paused]){
    expect(Number.isSafeInteger(count)).toBe(true);
    expect(count).toBeGreaterThanOrEqual(0);
  }
  return {queueRunning:running,queueWaiting:queued,queuePaused:paused};
}

async function teamSnapshot(app:Page){
  const response=await app.request.get('/api/v1/projects');
  expect(response.ok()).toBe(true);
  const {items}:{items:Project[]}=await response.json();
  return items.filter(p=>p.status!=='archived'&&p.archived_at==null).map((p,i)=>({
    id:'team-'+i,name:p.name,stage:p.status==='planned'?'draft':'active',tasks:[]
  }));
}

// Local opt-in: the immutable export and screenshots never enter the production bundle.
export async function compareShell(app: Page,populated=false,route='overview') {
  await mkdir(directory, {recursive:true});
  let notices:Notice[]=[];
  let projectNames:Record<string,string>={};
  if(route==='notifications'){
    const response=await app.request.get('/api/v1/notifications');
    expect(response.ok()).toBe(true);
    notices=(await response.json() as Notice[]).filter(n=>!n.archived);
    const projectsResponse=await app.request.get('/api/v1/projects');
    if(projectsResponse.ok()){
      const {items}=await projectsResponse.json() as {items:Project[]};
      projectNames=Object.fromEntries(items.map(p=>[p.id,p.name]));
    }
  }
  const teams=route==='agents'?await teamSnapshot(app):undefined;
  let usageProjects:{id:string,name:string,stage:string,tasks:never[]}[]|undefined;
  let usageSelected='';
  if(route==='usage'){
    const options=await app.locator('#us-project option').evaluateAll(nodes=>nodes.map(node=>({value:(node as HTMLOptionElement).value,label:node.textContent??''})));
    usageProjects=options.filter(option=>option.value).map(option=>({id:option.value,name:option.label,stage:'draft',tasks:[]}));
    usageSelected=await app.locator('#us-project').inputValue();
  }
  const queue=route==='resources' ? await queueSnapshot(app) : undefined;
  const reference = await app.context().newPage();
  await reference.goto(pathToFileURL(source).href+'?preview=1#/'+(route === 'wizard' ? 'projects' : route));
  await reference.locator('#shell .brand').waitFor({timeout:5000});
  const initialPrefs = await app.evaluate(() => ({
    theme:localStorage.getItem('crewbit.theme'),
    locale:localStorage.getItem('crewbit.locale')
  }));
  const initialViewport = app.viewportSize();
  const results = [];
  const matrix = process.env.CREWBIT_COMPARE_MATRIX === '1';
  const sizes = matrix || !['overview','projects','wizard','kanban'].includes(route)
    ? [[1920,1080],[1440,900],[1280,720],[1024,768],[768,1024],[390,844],[360,800]] as const
    : [[390,900],[1440,900]] as const;
  for (const [width,height] of sizes) {
    for (const page of [app,reference]) await page.setViewportSize({width,height});
    for (const theme of ['light','dark']) for (const lang of ['en','id']) {
      const referenceCollectionTime=await reference.evaluate(({theme,lang,populated,route,matrix,queue,teams,notices,projectNames,usageProjects,usageSelected}) => {
        const cb = Reflect.get(window,'CB');
        cb.db.projects = populated ? [{...cb.db.projects[0],id:'atlas',name:'Atlas',stage:'active',setup:5,goal:'Objective: Plan a local map',tasks:[],updated:'2026-12-01'}] : [];
        cb.mon?.stopStream?.();
        cb.S.pid = 'all';
        if (route === 'kanban') {
          cb.S.pid = 'atlas';
          cb.S.route = 'kanban';
          cb.S.board.mode = 'board';
          cb.S.board.lane = '';
          const project = cb.db.projects[0];
          project.approved = true;
          project.milestone = '';
          project.tasks = ['ready','coding','merged','blocked'].map((state,i) => ({
            id:i+1,state,title:'Map '+['planned','review','done','blocked'][i],
            level:i === 1 ? 'critical' : 'high',description:'Route <b>draft</b>',checks:['Local check'],events:[],met:0,deps:[],revisions:[],tries:0,cost:0
          }));
        }
        if (route === 'prd') {
          const p = cb.db.projects[0];
          p.name = 'Map 10';
          p.studio = null;
          cb.S.pid = p.id;
          cb.S.route = 'prd';
          const doc = cb.studio(p).prd;
          doc.version = doc.approved = '2';
          doc.content = Array.from({length:11},(_,i) => '## Item '+i+'\n**Safe** <img src=x onerror=alert(1)>');
          cb.ui(p).prd.tab = 'documents';
          cb.ui(p).prd.section = 0;
        }
        if(route==='roadmap'){
          const p=cb.db.projects[0];
          p.name='Map 10';p.studio=null;
          cb.S.pid=p.id;cb.S.route=route;
          const st=cb.studio(p);
          st.prd.approved='2';st.mapBase='2';st.mapDraft=false;st.mapVersion=1;
          st.milestones=[{id:1,name:'Plan Atlas',start:'2028-03-01',end:'2028-03-15',dep:0,owner:'',goal:'Local maps',req:'REQ-1',criteria:'Works offline'}];
          st.mapHistory=[{v:1,rows:st.milestones,base:'2'}];
          cb.ui(p).roadmap.view='timeline';
        }
        if(route==='prototype'){
          const p=cb.db.projects[0];
          p.name='Map 10';p.studio=null;
          cb.S.pid=p.id;cb.S.route=route;
          const st=cb.studio(p);
          st.prd.version=st.prd.approved='2';
          const doc=st.prototype;
          doc.base='2';doc.version='3';doc.approved='';
          doc.content={...cb.prototypeContent(p,'en'),css:'',pages:[{id:'home',name:'Map home',path:'/map-home',req:'',html:'<h2>Atlas offline</h2>'}]};
          cb.ui(p).prototype.tab='preview';
        }
        if(['ci','releases','issues','branches','repository','pull-requests'].includes(route)){
          const p=cb.db.projects[0];
          p.name='scm-atlas';p.repositoryDeferred=true;
          if(route==='ci'||route==='releases'){
            p.git=null;
            const git=cb.git.git(p);
            git.runs=[];git.releases=[];
          }
          if(route==='branches')p.setup=4;
          if(route==='issues')p.git={...p.git,inbox:[]};
          cb.S.pid=p.id;cb.S.route=route;
        }
        if(route==='wiki'){
          const p=cb.db.projects[0];
          p.name='Map 10';p.studio=null;
          cb.S.pid=p.id;cb.S.route=route;
          const st=cb.studio(p);
          st.prd.version=st.prd.approved=st.wikiBase='2';
          st.wiki=[{text:'## Cartography',version:2,manual:true,path:'',updated:'2026-12-22T00:00:00Z',refs:[],history:[]}];
          cb.ui(p).wiki.section=0;
        }
        if(['integrations','settings'].includes(route)){
          cb.S.route=route;
          cb.S.pid='all';
          cb.db.projects=[];
          cb.sys.store().inbox={};
          for(const [index,n] of notices.entries()){
            const title='fixtureJob'+index;
            cb.define({[title]:[n.job_id,n.job_id]});
            cb.sys.store().inbox[n.sequence]={
              id:n.sequence,title,pid:n.project_id,category:'project',read:n.is_read,
              severity:n.status==='failed'?'warning':'info',at:new Date(n.occurred_at).toISOString()
            };
          }
          for(const adapter of cb.sys.catalog)cb.sys.record(adapter.id).state='available';
          if(route==='integrations'){
            // Production includes the OpenCode and Codex adapters reported by the local registry,
            // keeps Hermes optional and reports honest unconfigured/unavailable states.
            type CatalogItem={id:string;description:string[];group?:string;name?:string;glyph?:string;scopes?:string[];initial?:string};
            const catalog=cb.sys.catalog as CatalogItem[];
            const copy:Record<string,{en:string,id:string}>={
              hermes:{en:'Optional runtime for dispatch, checkpoints and recovery.',id:'Runtime opsional untuk pengiriman tugas, checkpoint, dan pemulihan.'},
              webhooks:{en:'Deliver outbound events to a configured receiver.',id:'Kirim peristiwa keluar ke penerima yang dikonfigurasi.'}
            };
            for(const item of catalog){
              const mirrored=copy[item.id];
              if(mirrored)item.description=[mirrored.en,mirrored.id];
            }
            if(!catalog.some(m=>m.id==='open_code'))catalog.push({id:'open_code',group:'runtime',name:'OpenCode',glyph:'server',description:['Use the OpenCode command-line adapter for agent tasks.','Gunakan adapter baris perintah OpenCode untuk tugas agen.'],scopes:['runtime.dispatch'],initial:'available'});
            if(!catalog.some(m=>m.id==='codex'))catalog.push({id:'codex',group:'runtime',name:'Codex',glyph:'code-xml',description:['Use the Codex command-line adapter for agent tasks.','Gunakan adapter baris perintah Codex untuk tugas agen.'],scopes:['runtime.dispatch'],initial:'available'});
            if(!catalog.some(m=>m.id==='claude_code'))catalog.push({id:'claude_code',group:'runtime',name:'Claude Code',glyph:'terminal',description:['Use the Claude Code command-line adapter for agent tasks.','Gunakan adapter baris perintah Claude Code untuk tugas agen.'],scopes:['runtime.dispatch'],initial:'available'});
            // The vendor-specific 9Router entry is replaced in place by the generic Anthropic-compatible protocol (#145).
            const router=catalog.find(m=>m.id==='router');
            if(router)Object.assign(router,{id:'anthropic',name:'Anthropic-compatible API',glyph:'code-xml',description:['Configure an endpoint that implements the Anthropic Messages API format.','Konfigurasikan endpoint dengan format Anthropic Messages API.']});
            const order=['hermes','open_code','codex','claude_code','adapter','mcp','anthropic','openai','custom','github','obsidian','markdown','in-app','telegram','discord','email','webhooks'];
            const byId=new Map(catalog.map(m=>[m.id,m]));
            catalog.splice(0,catalog.length,...order.flatMap(id=>{const item=byId.get(id);return item?[item]:[];}));
            for(const m of catalog){
              const record=cb.sys.record(m.id);
              if(record){record.state='available';record.verified=null;record.error='';}
            }
          }
        }
        if(route==='logs'||route==='resources'){
          cb.S.route=route;
          cb.db.projects=route==='logs'
            ? [{id:'telemetry-atlas',name:'telemetry-atlas',tasks:[],stage:'draft'},{id:'telemetry-other',name:'telemetry-other',tasks:[],stage:'draft'}]
            : [{id:'telemetry-atlas',name:'telemetry-atlas',tasks:[],stage:'draft'}];
          cb.S.pid=route==='logs'?'all':'telemetry-atlas';
          const m=cb.mon.store();
          m.logs=[];
          m.ui.logsPaused=true;
          m.resources.connected=false;
          if(route==='logs'){
            const fixture={...cb.auto.store(),agents:[],skills:[],workflows:[],runs:[]};
            cb.auto.store=()=>fixture;
            m.providers={};
          }
          if(route==='resources'){
            m.resources.guard.events=[];
            m.resources.workers=[{id:'unavailable',label:'Worker telemetry',runtime:'',detail:'No runtime or queue worker telemetry is reported by this server.'}];
          }
          if(matrix && route==='resources'){
            // Local wall time: OpenDesign formats the sample in the browser's zone.
            m.resources.lastCollected=new Date(2026,11,22,12,0).toISOString();
          }
          Object.assign(m.resources.current,queue ?? {queueWaiting:0,queueRunning:0,queuePaused:0});
        }
        if(route==='usage'){
          cb.S.route='usage';
          cb.db.projects=usageProjects??[
            {id:'usage-atlas',name:'usage-atlas',tasks:[],stage:'draft'},
            {id:'usage-other',name:'usage-other',tasks:[],stage:'draft'}
          ];
          cb.S.pid='all';
          cb.mon.store().usage.records=[];
        }
        if(['health','recovery'].includes(route)){
          cb.S.route=route;
          cb.S.pid='all';
          const fixture={...cb.auto.store(),agents:[],skills:[],workflows:[],runs:[]};
          cb.auto.store=()=>fixture;
          const m=cb.mon.store();
          m.incidents=[];m.providers={};m.ui.paused=true;
        }
        if(['agents','skills','workflows'].includes(route)){
          cb.S.route=route;
          cb.db.projects=teams??['automation-other','automation-atlas'].map(name=>({id:name,name,stage:'draft',tasks:[]}));
          const fixture={...cb.auto.store(),agents:[],skills:[],workflows:[],runs:[]};
          cb.auto.store=()=>fixture;
        }
        if(route==='templates'||route==='history'){
          cb.S.route=route;
          const lib=cb.k.library();
          lib.templates=[];
          lib.archives=[];
        }
        if(route==='knowledge'){
          cb.S.route=route;
          const lib=cb.k.library();
          lib.notes=[{...lib.notes[0],title:'Atlas native',scope:'global',status:'draft',body:'## Archipelago',version:3,tags:[]}];
          cb.k.filters.knowledge.scope='global';
        }
        cb.pref.theme = theme;
        cb.pref.lang = lang;
        document.documentElement.dataset.theme = theme;
        document.documentElement.lang = lang;
        cb.render(false);
        // The production shell uses an honest local-workspace marker instead of the demo label;
        // align the reference state text so width comparisons reflect layout, not fixture copy.
        const demoLabel=document.querySelector('.demo-label');
        if(demoLabel){
          for(const node of demoLabel.childNodes){
            if(node.nodeType===3){
              node.textContent=lang==='en'?'Local workspace':'Ruang kerja lokal';
              break;
            }
          }
        }
        if(route==='notifications'){
          const deck=document.querySelector('.sys-deck');
          if(deck)deck.textContent=lang==='en'
            ?'Latest 200 failed or paused job events across projects.'
            :'200 peristiwa pekerjaan gagal atau dijeda terbaru di semua proyek.';
        }
        if(route==='integrations'){
          const deck=document.querySelector('.sys-deck');
          if(deck)deck.textContent=lang==='en'
            ?'Browse runtime adapters, providers and services. Connection setup is unavailable.'
            :'Lihat adapter runtime, provider, dan layanan. Pengaturan koneksi belum tersedia.';
          const headingPill=document.querySelector('.sys-heading .page-heading .pill');
          if(headingPill){
            const node=Array.from(headingPill.childNodes).reverse().find(n=>n.nodeType===3);
            if(node)node.textContent=lang==='en'?'Read only':'Hanya baca';
          }
          const band=document.querySelector('.sys-band .od-row small');
          if(band)band.textContent=lang==='en'?'Healthy adapters':'Adapter sehat';
          document.querySelectorAll('#ig-results .sys-card .pill').forEach(pillEl=>{
            const node=Array.from(pillEl.childNodes).reverse().find(n=>n.nodeType===3);
            if(!node)return;
            const runtime=!!pillEl.closest('section[aria-labelledby="ig-group-runtime"]');
            node.textContent=runtime
              ?(lang==='en'?'Not configured':'Belum dikonfigurasi')
              :(lang==='en'?'Status unavailable':'Status tidak tersedia');
          });
        }
        if(route==='knowledge'){
          document.querySelectorAll('.page-heading .k-vault-btn, .k-note-body .k-vault-btn').forEach(button=>{
            const badge=button.querySelector('.pill');
            if(badge){
              badge.className='pill neutral';
              badge.textContent=lang==='en'?'Unavailable':'Tidak tersedia';
            }
          });
          const body=document.querySelector('.k-note-body .od-stack');
          if(body){
            body.querySelectorAll('dl .pair').forEach((pair,index)=>{
              const dd=pair.querySelector('dd');
              if(!dd)return;
              const value=index===0?'Crewbit':lang==='en'?'Unavailable':'Tidak tersedia';
              dd.textContent=index===2?'':value;
              if(index===2){const code=document.createElement('code');code.textContent=value;dd.appendChild(code);}
            });
            const details=body.querySelector('details');
            if(details){
              const summary=details.querySelector('summary');
              if(summary)summary.textContent=(lang==='en'?'Usage history':'Riwayat penggunaan')+' · —';
              const paragraph=document.createElement('p');
              paragraph.textContent=lang==='en'?'Unavailable':'Tidak tersedia';
              details.replaceChildren(summary??document.createElement('summary'),paragraph);
            }
          }
        }
        if(route==='notifications' && notices.length){
          const results=document.querySelector('#nf-results');
          const sample=results?.querySelector('.sys-item');
          if(results&&sample){
            const en=lang==='en';
            const tileInner=sample.querySelector('.tile-icon')?.innerHTML??'';
            const buttonInner=Array.from(sample.querySelectorAll('aside button')).map(button=>button.innerHTML);
            const list=document.createElement('ul');
            list.className='sys-inbox';
            for(const notice of notices){
              const failed=notice.status==='failed';
              const item=document.createElement('li');
              item.className='sys-item';
              item.dataset.severity=failed?'warning':'info';
              item.dataset.read=String(notice.is_read);
              const tile=document.createElement('span');
              tile.className='tile-icon neutral';
              tile.innerHTML=tileInner;
              const stack=document.createElement('div');
              stack.className='od-stack g4';
              const meta=document.createElement('div');
              meta.className='od-cluster g8';
              meta.innerHTML=`<span class="pill neutral">${failed?(en?'Failed':'Gagal'):(en?'Paused':'Dijeda')}</span><small>${en?'Job':'Pekerjaan'}</small>${notice.is_read?'':`<span class="pill neutral">${en?'Unread':'Belum dibaca'}</span>`}`;
              const title=document.createElement('button');
              title.type='button';
              title.className='event-title';
              title.textContent=notice.job_id;
              const detail=document.createElement('small');
              const project=projectNames[notice.project_id]??notice.project_id;
              detail.textContent=`${project} · ${new Date(notice.occurred_at).toLocaleString(lang)}`;
              stack.append(meta,title,detail);
              const aside=document.createElement('aside');
              buttonInner.forEach((html,index)=>{
                const button=document.createElement('button');
                button.type='button';
                button.className='ib';
                button.innerHTML=html;
                button.setAttribute('aria-label',index===0?(notice.is_read?(en?'Mark unread':'Tandai belum dibaca'):(en?'Mark read':'Tandai dibaca')):(notice.archived?(en?'Restore':'Pulihkan'):(en?'Archive':'Arsipkan')));
                aside.appendChild(button);
              });
              item.append(tile,stack,aside);
              list.appendChild(item);
            }
            const section=document.createElement('section');
            section.setAttribute('aria-labelledby','nf-group-jobs');
            const heading=document.createElement('h3');
            heading.id='nf-group-jobs';
            heading.innerHTML=`${en?'Execution':'Eksekusi'} <span class="count">${notices.length}</span>`;
            section.append(heading,list);
            const panel=document.createElement('div');
            panel.className='panel sys-inbox';
            panel.appendChild(section);
            results.replaceChildren(panel);
          }
        }
        if(route==='usage'){
          const select=document.querySelector('#us-project') as HTMLSelectElement | null;
          if(select&&usageSelected&&select.value!==usageSelected){
            select.value=usageSelected;
            select.dispatchEvent(new Event('change',{bubbles:true}));
          }
          // The production filterbar uses honest local-only option sets; mirror those exact
          // option labels/disabled states so the simulated reference cannot imply unavailable data.
          const en=lang==='en';
          const replaceOptions=(id:string,specs:{label:string,value?:string,disabled?:boolean}[],value?:string)=>{
            const element=document.querySelector('#'+id) as HTMLSelectElement | null;
            if(!element)return;
            element.replaceChildren(...specs.map(spec=>{
              const option=document.createElement('option');
              if(spec.value!==undefined)option.value=spec.value;
              option.disabled=Boolean(spec.disabled);
              option.textContent=spec.label;
              return option;
            }));
            if(value!==undefined&&[...element.options].some(option=>option.value===value))element.value=value;
            else element.selectedIndex=0;
          };
          const projectOptions=(usageProjects??[]).map(project=>({value:project.id,label:project.name}));
          replaceOptions(
            'us-project',
            [{value:'',label:en?'Select a project':'Pilih proyek',disabled:true},...projectOptions],
            usageSelected
          );
          replaceOptions('us-agent',[
            {label:en?'All agents':'Semua agent'},
            {label:en?'No agent data':'Agent belum tersedia',disabled:true}
          ]);
          replaceOptions('us-provider',[
            {label:en?'All providers':'Semua provider'},
            ...(en?[{label:'No provider info',disabled:true}]:[])
          ]);
          replaceOptions('us-role',[{label:en?'All model paths':'Semua jalur model'}]);
          // Production reloads the selected project ledger rather than resetting simulated filters.
          document.querySelectorAll('[data-action=usReset] span').forEach(span=>{
            span.textContent=en?'Reload usage data':'Muat ulang data';
          });
          const budget=document.querySelector('.us-budget');
          if(budget)budget.className='panel mon-pad us-budget neutral';
        }
        if(route==='logs'){
          const select=document.querySelector('#lg-project') as HTMLSelectElement | null;
          if(select){select.value='telemetry-atlas';select.dispatchEvent(new Event('change',{bubbles:true}));}
        }
        if(route==='kanban'){
          const verified=document.querySelector('.board-meta > span:nth-of-type(2)');
          if(verified){
            const node=Array.from(verified.childNodes).reverse().find(n=>n.nodeType===3);
            if(node)node.textContent='—/'+cb.db.projects[0].tasks.length+' '+(lang==='en'?'verified':'terverifikasi');
          }
        }
        if(route==='resources'){
          const unavailable=lang==='en'?'Unavailable':'Tidak tersedia';
          // The production resource page reports only local SQLite job counts and never fabricates
          // host telemetry. Mirror that honest unavailable copy on the simulated reference state.
          const guard=document.querySelector('.rs-guard');
          if(guard){
            guard.classList.remove('success','warning','info','danger');
            guard.classList.add('neutral');
            const status=guard.querySelector(':scope > .od-row small');
            if(status)status.textContent=lang==='en'?'This server does not report guard state.':'Server ini tidak melaporkan status guard.';
            const badge=guard.querySelector(':scope > .od-row .pill');
            if(badge){badge.className='pill neutral';badge.textContent=unavailable;}
            const footMeta=guard.querySelector('.rs-guard-foot .meta');
            if(footMeta){
              const text=lang==='en'?'Stored job counts include expired leases.':'Jumlah pekerjaan tersimpan mencakup sewa kedaluwarsa.';
              const node=Array.from(footMeta.childNodes).reverse().find(n=>n.nodeType===3);
              if(node)node.textContent=text;
            }
            const threshold=guard.querySelector(':scope > .meta');
            if(threshold)threshold.textContent=lang==='en'?'Thresholds and automatic protection: Unavailable':'Ambang batas dan perlindungan otomatis: Tidak tersedia';
          }
          const cards=document.querySelectorAll('.rs-kpis .mon-kpi');
          const kpiDetail=lang==='en'
            ? ['Load average: Unavailable','Memory and swap usage: Unavailable','Used and total space: Unavailable']
            : ['Beban rata-rata: Tidak tersedia','Memori dan swap: Tidak tersedia','Ruang terpakai dan total: Tidak tersedia'];
          cards.forEach((card,index)=>{
            const icon=card.querySelector(':scope > .tile-icon');
            if(icon)icon.className='tile-icon neutral';
            const value=card.querySelector(':scope > div > b');
            if(index<3){
              if(value)value.textContent='—';
              const detail=card.querySelector(':scope > div > span');
              if(detail)detail.textContent=kpiDetail[index]!;
            }else{
              if(value)value.textContent='— / —';
              const detail=card.querySelector(':scope > div > small:last-child');
              if(detail)detail.textContent=lang==='en'?'Metrics stream disconnected · showing stored job counts':'Stream metrik terputus · menampilkan jumlah tersimpan';
            }
          });
          const workers=document.querySelector('.rs-workers');
          if(workers){
            const note=workers.querySelector(':scope > .od-row small');
            if(note)note.textContent=lang==='en'?'Worker telemetry is unavailable.':'Telemetri worker tidak tersedia.';
            const worker=workers.querySelector('.rs-worker');
            if(worker){
              const icon=worker.querySelector(':scope > .tile-icon');
              if(icon)icon.className='tile-icon neutral';
              const strong=worker.querySelector('.od-field strong');
              if(strong)strong.textContent=lang==='en'?'Worker telemetry':'Telemetri worker';
              const detail=worker.querySelector('.od-field small');
              if(detail)detail.textContent=lang==='en'?'No runtime or queue worker telemetry is reported by this server.':'Server ini tidak melaporkan telemetri worker runtime atau antrean.';
              const badge=worker.querySelector(':scope > .pill');
              if(badge){badge.className='pill neutral';badge.textContent=unavailable;}
            }
          }
        }
        if(matrix && route==='resources'){
          return cb.mon.when(cb.mon.store().resources.lastCollected) as string;
        }
      },{theme,lang,populated,route,matrix,queue,teams,notices,projectNames,usageProjects,usageSelected});
      await app.evaluate(({theme,lang}) => {
        localStorage.setItem('crewbit.theme',theme);
        localStorage.setItem('crewbit.locale',lang);
      },{theme,lang});
      await app.reload();
      if(route==='notifications'){
        for(const page of [app,reference]){
          await expect(page.locator('#nf-results .sys-item')).toHaveCount(page===app?notices.length:Math.min(notices.length,12));
          await expect(page.locator(notices.length?'#nf-results .sys-item':'#nf-results .empty').first()).toBeVisible();
        }
      }
      if(route==='usage') await app.locator('#us-project').selectOption({label:'usage-atlas'});
      if(route==='logs') await app.locator('#lg-project').selectOption({label:'telemetry-atlas'});
      await app.locator(['integrations','settings'].includes(route)?'.sys-heading':route==='resources'?'.rs-kpis':['logs','usage','health','recovery'].includes(route)?'.mon-page .empty':['agents','skills','workflows'].includes(route)?'.aw-page .empty':['templates','history'].includes(route)?'#k-results .empty':route==='knowledge'?'.k-reader':['ci','releases','issues','branches','repository','pull-requests'].includes(route)?'.git-work .empty':route === 'wiki' ? '#md-output' : route === 'prototype' ? '#ed-frame h2' : route === 'roadmap' ? '.phase-bar' : route === 'prd' ? '#md-output' : route === 'kanban' ? '.task-card:first-of-type' : route !== 'overview' ? '.project-card' : populated ? '#work .attention .empty' : '#work .empty').first().waitFor();
      if (route === 'wizard') {
        for (const page of [app,reference]) {
          await page.locator('.page-heading [data-action="createProject"]').click({timeout:3000});
          if (page === app) await page.locator('dialog[open][data-create-chooser] [data-action="createManual"]').click({timeout:3000});
          await page.locator('#field-name').waitFor({timeout:3000});
          await page.evaluate(() => Promise.all(document.getAnimations().filter(a=>a.effect?.getTiming().iterations !== Infinity).map(a=>a.finished.catch(()=>{}))));
        }
      }
      const steps = matrix ? 1 : route === 'wizard' ? 4 : route === 'kanban' ? 8 : 1;
      for (let step = 1; step <= steps; step++) {
        if (route === 'kanban' && step > 1) {
          for (const page of [app,reference]) {
            if (step >= 5) {
              if (step === 5) {
                await page.keyboard.press('Escape');
                await page.locator('.task-title').first().click({timeout:4000});
              }
              const tab = ['activity','evidence','revisions','logs'][step-5];
              await page.locator('dialog[open] [data-action=detailTab][data-value='+tab+']').click({timeout:4000});
              await page.locator('dialog[open] .detail-panel '+(step === 5 ? '.timeline li' : step === 6 ? '.gate' : '.empty')).first().waitFor({timeout:4000});
            } else {
              if (step >= 3) await page.keyboard.press('Escape');
              await page.locator(step === 4 ? '.page-heading [data-action=newTask]' : step === 2 ? '[data-action=filterTasks]' : '.task-title').first().click({timeout:4000});
              await page.locator(step === 4 ? 'dialog[open] #field-title' : step === 2 ? 'dialog[open] #field-level' : 'dialog[open] .criteria').waitFor({timeout:4000});
            }
            await page.evaluate(() => Promise.all(document.getAnimations().filter(a=>a.effect?.getTiming().iterations !== Infinity).map(a=>a.finished.catch(()=>{}))));
          }
        } else if (step > 1) {
          for (const page of [app,reference]) {
            if (step === 2) {
              await page.locator('#field-name').fill('Borealis');
              await page.locator('#field-goal').fill('Plan a local map');
            }
            await page.locator('dialog[open] .dialog-foot .primary').click({timeout:3000});
            await page.locator(['','','#field-knowledgeId','#field-repo','dialog[open] dl'][step]!).waitFor({timeout:3000});
            if (step === 3) await page.locator('input[value=defer]').check();
          }
        }
        const key = (['integrations','settings','logs','resources','usage','health','recovery','agents','skills','workflows','templates','history','knowledge','ci','releases','issues','branches','repository','pull-requests'].includes(route)?route+'-':route === 'wiki' ? 'wiki-' : route === 'prototype' ? 'prototype-' : route === 'roadmap' ? 'roadmap-' : route === 'prd' ? 'prd-' : route === 'kanban' ? 'kanban-'+step+'-' : route === 'wizard' ? 'wizard-'+step+'-' : route === 'projects' ? 'projects-' : populated ? "atlas-" : "")+[width,theme,lang].join('-');
        // The preview-only banner is absent in an owner workspace. Keep raw captures separate.
        if (matrix) await reference.locator('#work > .cb-preview-strip').evaluate(node => node.remove());
        if (matrix) {
          for (const page of [reference,app]) {
            expect(await page.evaluate(() => [innerWidth, innerHeight, document.documentElement.dataset.theme, document.documentElement.lang]))
              .toEqual([width,height,theme,lang]);
          }
        }
        if(teams){
          for(const page of [reference,app]){
            await expect(page.locator('.aw-team-row .aw-team-name strong')).toHaveText(teams.map(p=>p.name));
          }
        }
        if(queue){
          const {queueRunning,queueWaiting,queuePaused}=queue;
          const line=lang==='en'
            ? `Running ${queueRunning} · Waiting ${queueWaiting} · Paused / held ${queuePaused}`
            : `Berjalan ${queueRunning} · Menunggu ${queueWaiting} · Ditahan ${queuePaused}`;
          for(const page of [reference,app]){
            await expect(page.locator('.rs-kpis > .mon-kpi:last-child b + span')).toHaveText(line);
          }
        }
        const [original,actual] = await Promise.all([geometry(reference,populated,route),geometry(app,populated,route)]);
        const [a,b] = await Promise.all([reference,app].map(async (page,i) => {
          const bytes = await page.screenshot({path:directory+'/'+key+'-'+i+'.png',animations:'disabled'});
          return bytes.toString('base64');
        }));
        const comparison = await reference.evaluate(async ([a,b]) => {
          const [left,right] = await Promise.all([a,b].map(async data => {
            const img = new Image();
            img.src = 'data:image/png;base64,'+data;
            await img.decode();
            return img;
          }));
          const canvas = document.createElement('canvas');
          canvas.width = innerWidth*2;
          canvas.height = innerHeight;
          const ctx = canvas.getContext('2d')!;
          ctx.drawImage(left!,0,0);
          ctx.drawImage(right!,innerWidth,0);
          const pair = canvas.toDataURL();
          const l = ctx.getImageData(0,0,innerWidth,innerHeight).data;
          const r = ctx.getImageData(innerWidth,0,innerWidth,innerHeight).data;
          const count = (height:number) => {
            let n=0;
            for(let i=0;i<innerWidth*height*4;i+=4) {
              if(l[i]!==r[i] || l[i+1]!==r[i+1] || l[i+2]!==r[i+2]) n++;
            }
            return n;
          };
          return {pair,header:count(document.querySelector('#shell')!.clientHeight),full:count(innerHeight)};
        },[a,b]);
        await writeFile(directory+'/'+key+'-pair.png',Buffer.from(comparison.pair.split(',')[1]!,'base64'));
        const differences = original.filter((row,i) => JSON.stringify(row)!==JSON.stringify(actual[i])).map(row=>row.selector);
        if(matrix && route==='resources'){
          expect(referenceCollectionTime).toBeTruthy();
          await expect(reference.locator('.rs-toolbar .meta')).toContainText(referenceCollectionTime!);
        }
        results.push({key,route,width,height,theme,lang,queue,teamCount:teams?.length,referenceCollectionTime,previewStripRemoved:matrix,original,actual,differences,headerPixels:comparison.header,fullPixels:comparison.full});
        if(matrix&&route==='settings'){
          for(const tab of ['execution','development','knowledge','security','storage','about']){
            const shapes=await Promise.all([reference,app].map(async (page,index)=>{
              await page.locator('[data-action=stTab][data-value='+tab+']').click();
              const card=page.locator('.sys-setting-card');
              await expect(card.locator(tab==='about'?'dl':'.sys-fields')).toBeVisible();
              await card.screenshot({path:directory+'/'+key+'-'+tab+'-'+index+'.png',animations:'disabled'});
              return card.locator(tab==='about'?'dl .pair dt':'.sys-fields input,.sys-fields select').evaluateAll((nodes,about)=>
                nodes.map(node=>[node.id,node.tagName,about?null:node.getBoundingClientRect().width]),tab==='about');
            }));
            expect(shapes[1]).toEqual(shapes[0]);
            expect(await app.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);
          }
          for(const page of [reference,app]){
            await page.locator('[data-action=stTab][data-value=general]').click();
            await page.evaluate(()=>window.scrollTo({top:0,left:0,behavior:'instant'}));
          }
        }
        console.log(key,differences,comparison.header,comparison.full);
        expect(await app.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
      if (route === 'kanban') {
        for (const page of [app,reference]) await page.keyboard.press('Escape');
      }
      if (route === 'wizard') {
        await app.keyboard.press('Escape');
        await reference.reload();
        await reference.locator('#shell .brand').waitFor({timeout:5000});
      }
    }
  }
  await writeFile(directory+(['integrations','settings','logs','resources','usage','health','recovery','agents','skills','workflows','templates','history','knowledge','ci','releases','issues','branches','repository','pull-requests'].includes(route)?'/'+route+'-report.json':route === 'wiki' ? '/wiki-report.json' : route === 'prototype' ? '/prototype-report.json' : route === 'roadmap' ? '/roadmap-report.json' : route === 'prd' ? '/prd-report.json' : route === 'kanban' ? '/kanban-report.json' : route === 'wizard' ? '/wizard-report.json' : route === 'projects' ? '/projects-report.json' : populated ? '/atlas-report.json' : '/report.json'),JSON.stringify(results,null,2));
  await reference.close();
  await app.evaluate(prefs => {
    for(const key of ['theme','locale'] as const){
      const value=prefs[key];
      if(value===null)localStorage.removeItem('crewbit.'+key);
      else localStorage.setItem('crewbit.'+key,value);
    }
  },initialPrefs);
  if(initialViewport) await app.setViewportSize(initialViewport);
  if(route !== 'wizard') await app.reload();
}
