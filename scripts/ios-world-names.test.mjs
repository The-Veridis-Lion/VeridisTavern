import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {existsSync,readFileSync} from 'node:fs';
import {join,resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const require=createRequire(process.env.VT_PLAYWRIGHT_PACKAGE??'D:/Codex/VeridisTavern/src/VeridisTavern/package.json');
process.env.PLAYWRIGHT_BROWSERS_PATH??='D:/Codex/VeridisTavern/local/windows/playwright';
const {chromium}=require('playwright');
const src=resolve(dirname(fileURLToPath(import.meta.url)),'../src'),base=process.env.VT_OLD_SRC??src;
const read=name=>readFileSync(existsSync(join(src,name))?join(src,name):join(base,name),'utf8');
const origin='https://vt-fixture.invalid';
const browser=await chromium.launch({headless:true,args:['--disable-background-networking']});
try {
 const ctx=await browser.newContext({serviceWorkers:'block'});
 let foreign=0;
 await ctx.route('**/*',async route=>{
   const url=new URL(route.request().url());if(url.origin!==origin){foreign++;return route.abort()}
   if(url.pathname==='/')return route.fulfill({contentType:'text/html',body:'<p>Fixture</p>'});
   const name=url.pathname.slice(1);if(!/^[\w/-]+\.js$/.test(name))return route.abort();
   return route.fulfill({contentType:'text/javascript',body:read(name)});
 });
 const page=await ctx.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));await page.goto(origin);
 // Extract only the small actual built-in callback; the whole world editor
 // would initialize unrelated app UI and third-party services.
 const srcText=read('scripts/world-info.js'),start=srcText.indexOf('export async function updateWorldInfoList()');
 const end=srcText.indexOf('function replaceWorldInfoOptions',start);
 assert.ok(start>=0&&end>start);
 const body=srcText.slice(start,end).replace('export async','async');
 const proof=await page.evaluate(async source=>{
   const {registerSettingsRoutes}=await import('/tauri/main/routes/settings-routes.js');
   const routes=new Map(),names=['Book 2','书🙂','Book 10'],invokes=[],paths=[],applied=[];
   const aggregate={world_names:names,openai_settings:Array.from({length:5},()=> 'SYNTHETIC'.repeat(100000))};
   const context={
     safeInvoke:async cmd=>{invokes.push(cmd);if(cmd==='get_world_info_names')return names;
       if(cmd==='get_sillytavern_settings')return new TextEncoder().encode(JSON.stringify(aggregate));throw Error(cmd)},
     invokeTransport:()=>{throw Error('unexpected streaming/read')},
   };
   registerSettingsRoutes({post:(path,fn)=>routes.set(path,fn)},context,{jsonResponse:(value,status=200)=>new Response(JSON.stringify(value),{status})});
   const fetch=async(path,init)=>{paths.push(path);return routes.get(path)({init})};
   const replaceWorldInfoOptions=names=>applied.push(names);
   const getRequestHeaders=()=>({});
   const update=Function('fetch','replaceWorldInfoOptions','getRequestHeaders',source+'\nreturn updateWorldInfoList')(fetch,replaceWorldInfoOptions,getRequestHeaders);
   window.__TAURITAVERN_HOST__={platform:'ios',kind:'mobile'};
   await update();
   const bytes=new TextEncoder().encode(JSON.stringify(names)).length;
   const legacyBytes=new TextEncoder().encode(JSON.stringify(aggregate)).length;
   window.__VT_LAN_BROWSER__=true;await update();
   const denied=await routes.get('/api/settings/world-names')();
   delete window.__VT_LAN_BROWSER__;
   window.__TAURITAVERN_HOST__={platform:'windows',kind:'desktop'};await update();
   return {paths,invokes,applied,names,bytes,legacyBytes,denied:denied.status};
 },body);
 assert.deepEqual(proof.paths,['/api/settings/world-names','/api/settings/get','/api/settings/get']);
 assert.deepEqual(proof.invokes,['get_world_info_names','get_sillytavern_settings','get_sillytavern_settings']);
 assert.deepEqual(proof.applied,[proof.names,proof.names,proof.names]);assert.equal(proof.denied,403);assert.equal(foreign,0);assert.deepEqual(errors,[]);
 console.log(JSON.stringify({names:proof.names.length,projectedBytes:proof.bytes,legacyAggregateBytes:proof.legacyBytes,nativeNarrow:true,pairedDenied:true,otherHostsUnchanged:true,foreign,errors}));
}finally{await browser.close()}
