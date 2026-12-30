import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {existsSync,readFileSync} from 'node:fs';
import {join,resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const require=createRequire(process.env.VT_PLAYWRIGHT_PACKAGE??'D:/Codex/VeridisTavern/src/VeridisTavern/package.json');
process.env.PLAYWRIGHT_BROWSERS_PATH??='D:/Codex/VeridisTavern/local/windows/playwright';
const {chromium}=require('playwright');
const src=resolve(dirname(fileURLToPath(import.meta.url)),'../src'),base=process.env.VT_OLD_SRC??src;
const origin='https://vt-fixture.invalid';
const browser=await chromium.launch({headless:true,args:['--disable-background-networking']});
try{
 const ctx=await browser.newContext({serviceWorkers:'block'});
 let foreign=0;
 await ctx.route('**/*',async route=>{
   const url=new URL(route.request().url());if(url.origin!==origin){foreign++;return route.abort()}
   if(url.pathname==='/')return route.fulfill({contentType:'text/html',body:'<p>Fixture</p>'});
   const name=url.pathname.slice(1);if(!/^[\w/-]+\.js$/.test(name))return route.abort();
   const path=join(src,name),file=existsSync(path)?path:join(base,name);return route.fulfill({contentType:'text/javascript',body:readFileSync(file,'utf8')});
 });
 const page=await ctx.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));await page.goto(origin);
 const proof=await page.evaluate(async()=>{
   const {registerSettingsRoutes}=await import('/tauri/main/routes/settings-routes.js');
   const registry=new Map(),resources=new Map(),stats={opens:0,reads:0,closes:0,legacy:0,maxFrame:0,inflight:0,maxInflight:0};
   const cap=128*1024;let currentGeneration=0,serial=0;
   // Typical aggregate shape, all synthetic; several large JSON-encoded
   // presets stress both IPC framing and UTF-8 boundaries.
   const make=version=>({settings:JSON.stringify({version,unknown:{kept:true}}),world_names:['one','二'],
     openai_settings:Array.from({length:18},(_,i)=>JSON.stringify({name:'Preset '+i, prompts:[{content:'角色🌙\\nquote"'.repeat(90_000)}],extensions:{fixture:'x'.repeat(20_000)}})),
     openai_setting_names:Array.from({length:18},(_,i)=>'Preset '+i),quickReplyPresets:[{name:'Fixture'}],
     tauritavern_settings_revision:{version}});
   let document=make(0),bytes=new TextEncoder().encode(JSON.stringify(document)),failNext=false;
   const total=bytes.byteLength;
   const context={
     safeInvoke:async cmd=>{if(cmd!=='get_sillytavern_settings')throw Error(cmd);stats.legacy++;return bytes.slice()},
     invokeTransport:async(cmd,args)=>{
       if(cmd==='open_sillytavern_settings_json'){const id=++serial;resources.set(id,{bytes,position:0,fail:failNext});failNext=false;stats.opens++;return id}
       const resource=resources.get(args.rid);
       if(!resource)throw Error('missing resource');
       if(cmd==='plugin:resources|close'){resources.delete(args.rid);stats.closes++;return;}
       if(cmd!=='read_bytes')throw Error(cmd);
       stats.reads++;stats.inflight++;stats.maxInflight=Math.max(stats.maxInflight,stats.inflight);
       try{
         await Promise.resolve();
         if(resource.fail&&resource.position>0)throw Error('native read failed fixture');
         const part=resource.bytes.slice(resource.position,resource.position+cap);
         resource.position+=part.byteLength;stats.maxFrame=Math.max(stats.maxFrame,part.byteLength);
         return part;
       }finally{stats.inflight--;}
     }
   };
   registerSettingsRoutes({post:(path,fn)=>registry.set(path,fn)},context,{jsonResponse:data=>new Response(JSON.stringify(data))});
   const get=registry.get('/api/settings/get');
   const assert=(v,message)=>{if(!v)throw Error(message)};
   window.__TAURITAVERN_HOST__={platform:'ios',kind:'mobile'};
   const opened=await get({});
   // A stalled consumer must not queue the complete large document.
   await new Promise(resolve=>setTimeout(resolve,30));const pausedReads=stats.reads;
   assert(pausedReads<=4,'unbounded prefetch '+pausedReads);
   const reader=opened.body.getReader();let count=0,length=0;
   const decoder=new TextDecoder();let text='';
   // Test harness accumulates text only to prove exact payload; product
   // Response.json() uses the browser's own streaming body consumption.
   for(;;){const result=await reader.read();if(result.done)break;
     count++;length+=result.value.byteLength;text+=decoder.decode(result.value,{stream:true});
   }
   text+=decoder.decode();assert(length===total,'wrong byte size');
   assert(text===JSON.stringify(document),'payload differs');assert(resources.size===0,'EOF resource leak');
   currentGeneration++;document=make(currentGeneration);bytes=new TextEncoder().encode(JSON.stringify(document));
   const next=await get({});const parsed=await next.json();
   assert(JSON.stringify(parsed)===JSON.stringify(document),'JSON or revision lost');
   assert(resources.size===0,'second response leaked');
   const cancelled=await get({});const cancelReader=cancelled.body.getReader();await cancelReader.read();await cancelReader.cancel();
   await new Promise(resolve=>setTimeout(resolve,20));assert(resources.size===0,'cancel leaked');
   failNext=true;const bad=await get({});let failure=false;
   try{await bad.json()}catch(error){failure=String(error).includes('native read failed fixture')}
   assert(failure,'read failure masked');assert(resources.size===0,'failure leaked');
   const controller=new AbortController();controller.abort();let aborted=false;
   try{await get({init:{signal:controller.signal}})}catch(error){aborted=error.name==='AbortError'}
   assert(aborted,'pre-aborted read opened');assert(resources.size===0,'pre-abort leaked');
   window.__VT_LAN_BROWSER__=true;const paired=await get({});assert((await paired.json()).world_names[1]==='二','paired response');
   delete window.__VT_LAN_BROWSER__;window.__TAURITAVERN_HOST__={platform:'windows',kind:'desktop'};
   const desktop=await get({});assert((await desktop.json()).world_names[1]==='二','desktop response');
   assert(stats.legacy===2,'legacy route changed');assert(stats.opens===4,'unexpected open count');assert(stats.closes===4,'close count');
   return {payloadBytes:total,framesFirst:count,pausedReads,...stats,remainingResources:resources.size};
 });
 assert.equal(foreign,0);assert.deepEqual(errors,[]);
 console.log(JSON.stringify({...proof,foreign,errors}));
}finally{await browser.close()}
