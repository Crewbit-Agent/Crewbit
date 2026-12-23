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
    return ['#shell','.top-line','.brand','.project-picker','.primary-nav','.tools','.under-line','.context-tabs',['prd','roadmap','prototype','wiki'].includes(route) ? '.studio-head' : '.page-heading',...(['integrations','notifications','settings'].includes(route)?['.sys-page','.sys-heading','.sys-page .context-tabs',route==='settings'?'.sys-setting-card':'.sys-toolbar',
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
  if(route==='notifications'){
    const response=await app.request.get('/api/v1/notifications');
    expect(response.ok()).toBe(true);
    notices=(await response.json() as Notice[]).filter(n=>!n.archived);
  }
  const teams=route==='agents'?await teamSnapshot(app):undefined;
  const queue=route==='resources' ? await queueSnapshot(app) : undefined;
  const reference = await app.context().newPage();
  await reference.goto(pathToFileURL(source).href+'?preview=1#/'+(route === 'wizard' ? 'projects' : route));
  await reference.locator('#shell .brand').waitFor({timeout:5000});
  const results = [];
  const matrix = process.env.CREWBIT_COMPARE_MATRIX === '1';
  const sizes = matrix || !['overview','projects','wizard','kanban'].includes(route)
    ? [[1920,1080],[1440,900],[1280,720],[1024,768],[768,1024],[390,844],[360,800]] as const
    : [[390,900],[1440,900]] as const;
  for (const [width,height] of sizes) {
    for (const page of [app,reference]) await page.setViewportSize({width,height});
    for (const theme of ['light','dark']) for (const lang of ['en','id']) {
      const referenceCollectionTime=await reference.evaluate(({theme,lang,populated,route,matrix,queue,teams,notices}) => {
        const cb = Reflect.get(window,'CB');
        cb.db.projects = populated ? [{...cb.db.projects[0],id:'atlas',name:'Atlas',stage:'active',setup:5,goal:'Objective: Plan a local map',tasks:[],updated:'2026-12-01'}] : [];
        cb.S.pid = 'all';
        if (route === 'kanban') {
          cb.S.pid = 'atlas';
          cb.S.route = 'kanban';
          cb.S.board.mode = 'board';
          cb.S.board.lane = '';
          const project = cb.db.projects[0];
          project.approved = true;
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
        if(['integrations','notifications','settings'].includes(route)){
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
        }
        if(route==='logs'||route==='resources'){
          cb.S.route=route;
          cb.db.projects=[{id:'telemetry-atlas',name:'telemetry-atlas',tasks:[],stage:'draft'}];
          cb.S.pid='telemetry-atlas';
          const m=cb.mon.store();
          m.logs=[];
          m.ui.logsPaused=true;
          m.resources.connected=false;
          if(matrix && route==='resources'){
            // Local wall time: OpenDesign formats the sample in the browser's zone.
            m.resources.lastCollected=new Date(2026,11,22,12,0).toISOString();
          }
          Object.assign(m.resources.current,queue ?? {queueWaiting:0,queueRunning:0,queuePaused:0});
        }
        if(route==='usage'){
          cb.S.route='usage';
          cb.db.projects=[{id:'usage-atlas',name:'usage-atlas',tasks:[],stage:'draft'}];
          cb.S.pid='usage-atlas';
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
        if(matrix && route==='resources'){
          return cb.mon.when(cb.mon.store().resources.lastCollected) as string;
        }
      },{theme,lang,populated,route,matrix,queue,teams,notices});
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
      await app.locator(['integrations','notifications','settings'].includes(route)?'.sys-heading':route==='resources'?'.rs-kpis':['logs','usage','health','recovery'].includes(route)?'.mon-page .empty':['agents','skills','workflows'].includes(route)?'.aw-page .empty':['templates','history'].includes(route)?'#k-results .empty':route==='knowledge'?'.k-reader':['ci','releases','issues','branches','repository','pull-requests'].includes(route)?'.git-work .empty':route === 'wiki' ? '#md-output' : route === 'prototype' ? '#ed-frame h2' : route === 'roadmap' ? '.phase-bar' : route === 'prd' ? '#md-output' : route === 'kanban' ? '.task-card:first-of-type' : route !== 'overview' ? '.project-card' : populated ? '#work .attention .empty' : '#work .empty').first().waitFor();
      if (route === 'wizard') {
        for (const page of [app,reference]) {
          await page.locator('.page-heading [data-action="createProject"]').click({timeout:3000});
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
        const key = (['integrations','notifications','settings','logs','resources','usage','health','recovery','agents','skills','workflows','templates','history','knowledge','ci','releases','issues','branches','repository','pull-requests'].includes(route)?route+'-':route === 'wiki' ? 'wiki-' : route === 'prototype' ? 'prototype-' : route === 'roadmap' ? 'roadmap-' : route === 'prd' ? 'prd-' : route === 'kanban' ? 'kanban-'+step+'-' : route === 'wizard' ? 'wizard-'+step+'-' : route === 'projects' ? 'projects-' : populated ? "atlas-" : "")+[width,theme,lang].join('-');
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
  await writeFile(directory+(['integrations','notifications','settings','logs','resources','usage','health','recovery','agents','skills','workflows','templates','history','knowledge','ci','releases','issues','branches','repository','pull-requests'].includes(route)?'/'+route+'-report.json':route === 'wiki' ? '/wiki-report.json' : route === 'prototype' ? '/prototype-report.json' : route === 'roadmap' ? '/roadmap-report.json' : route === 'prd' ? '/prd-report.json' : route === 'kanban' ? '/kanban-report.json' : route === 'wizard' ? '/wizard-report.json' : route === 'projects' ? '/projects-report.json' : populated ? '/atlas-report.json' : '/report.json'),JSON.stringify(results,null,2));
  await reference.close();
}
