import { expect, type Page } from '@playwright/test';
import { pathToFileURL } from 'node:url';
import { mkdir, writeFile } from 'node:fs/promises';

const directory = '../.internal-state/shell-evidence';
const source = '/Users/muhammadabid/Project/Crewbit/sc/docs/design-reference/Crewbit-Design-Source/index.html';

async function geometry(page: Page, populated:boolean,route:string) {
  return page.evaluate(async ({populated,route}) => {
    await document.fonts.ready;
    return ['#shell','.top-line','.brand','.project-picker','.primary-nav','.tools','.under-line','.context-tabs','.page-heading',...(route === 'kanban' ? ['.board-page','.board-meta','.toolbar','#board-q','.board-grid','.lane','.task-card'] : route === 'wizard' ? ['dialog[open]','dialog[open] .dialog-head','dialog[open] .dialog-body',...(document.querySelector('#field-name') ? ['#field-name','#field-goal','#field-output'] :
      document.querySelector('#field-knowledgeId') ? ['#field-knowledgeId'] :
      document.querySelector('#field-repo') ? ['#field-owner','#field-repo'] : ['dialog[open] dl']),'dialog[open] .dialog-foot'] : route === 'projects' ? ['.toolbar','#projects-q','.project-grid','.project-card','.project-title','.proj-meta'] : populated ? ['.overview-grid','.metrics','.stat-tile','.attention','.recent'] : ['.empty'])].map(selector => {
      const el = document.querySelector(selector)!;
      const {x,y,width,height} = el.getBoundingClientRect();
      const {fontFamily,fontSize,color,backgroundColor,display,gap,padding} = getComputedStyle(el);
      return {selector,tag:el.tagName,parent:el.parentElement?.className.trim(),x,y,width,height,fontFamily,fontSize,color,backgroundColor,display,gap,padding};
    });
  },{populated,route});
}

// Local opt-in: the immutable export and screenshots never enter the production bundle.
export async function compareShell(app: Page,populated=false,route='overview') {
  await mkdir(directory, {recursive:true});
  const reference = await app.context().newPage();
  await reference.goto(pathToFileURL(source).href+'?preview=1#/'+(route === 'wizard' ? 'projects' : route));
  await reference.locator('#shell .brand').waitFor({timeout:5000});
  const results = [];
  for (const width of [390,1440]) {
    for (const page of [app,reference]) await page.setViewportSize({width,height:900});
    for (const theme of ['light','dark']) for (const lang of ['en','id']) {
      await reference.evaluate(({theme,lang,populated,route}) => {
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
            level:'high',checks:['Local check'],events:[],met:0
          }));
        }
        cb.pref.theme = theme;
        cb.pref.lang = lang;
        document.documentElement.dataset.theme = theme;
        document.documentElement.lang = lang;
        cb.render(false);
      },{theme,lang,populated,route});
      await app.evaluate(({theme,lang}) => {
        localStorage.setItem('crewbit.theme',theme);
        localStorage.setItem('crewbit.locale',lang);
      },{theme,lang});
      await app.reload();
      await app.locator(route === 'kanban' ? '.task-card:first-of-type' : route !== 'overview' ? '.project-card' : populated ? '#work .attention .empty' : '#work .empty').first().waitFor();
      if (route === 'wizard') {
        for (const page of [app,reference]) {
          await page.locator('.page-heading [data-action="createProject"]').click({timeout:3000});
          await page.locator('#field-name').waitFor({timeout:3000});
          await page.evaluate(() => Promise.all(document.getAnimations().filter(a=>a.effect?.getTiming().iterations !== Infinity).map(a=>a.finished.catch(()=>{}))));
        }
      }
      const steps = route === 'wizard' ? 4 : 1;
      for (let step = 1; step <= steps; step++) {
        if (step > 1) {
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
        const key = (route === 'kanban' ? 'kanban-' : route === 'wizard' ? 'wizard-'+step+'-' : route === 'projects' ? 'projects-' : populated ? "atlas-" : "")+[width,theme,lang].join('-');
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
        results.push({key,original,actual,differences,headerPixels:comparison.header,fullPixels:comparison.full});
        console.log(key,differences,comparison.header,comparison.full);
        expect(await app.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
      if (route === 'wizard') {
        await app.keyboard.press('Escape');
        await reference.reload();
        await reference.locator('#shell .brand').waitFor({timeout:5000});
      }
    }
  }
  await writeFile(directory+(route === 'kanban' ? '/kanban-report.json' : route === 'wizard' ? '/wizard-report.json' : route === 'projects' ? '/projects-report.json' : populated ? '/atlas-report.json' : '/report.json'),JSON.stringify(results,null,2));
  await reference.close();
}
