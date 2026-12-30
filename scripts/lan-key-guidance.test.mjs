import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {existsSync,readFileSync} from 'node:fs';
import {join,resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const require=createRequire(process.env.VT_PLAYWRIGHT_PACKAGE??'D:/Codex/VeridisTavern/src/VeridisTavern/package.json');
process.env.PLAYWRIGHT_BROWSERS_PATH??='D:/Codex/VeridisTavern/local/windows/playwright';
const {chromium}=require('playwright');
const src=resolve(dirname(fileURLToPath(import.meta.url)),'../src'),base=process.env.VT_OLD_SRC??src;
const origin='https://vt-key-fixture.invalid';
const browser=await chromium.launch({headless:true,args:['--disable-background-networking']});
const read=path=>readFileSync(existsSync(join(src,path))?join(src,path):existsSync(join(base,path))?join(base,path):join(process.env.VT_OLD_BUILT_SRC??base,path),'utf8');
import {runInNewContext} from 'node:vm';
import {guardPairedConnection} from '../src/scripts/util/lan-key-policy.js';
// Exercise actual patched connection callbacks without executing the rest of
// the app or its provider/network paths.
globalThis.__VT_LAN_BROWSER__=true;
try {
 const names=[
    ['openai.js','async function onConnectButtonClick(e) {','\nfunction toggleChatCompletionForms()'],
    ['textgen-settings.js',"    $('#api_button_textgenerationwebui').on('click', async function (e) {", '\n    });'],
    ['nai-settings.js',"    $('#api_button_novel').on('click', async function (e) {", '\n    });'],
    ['horde.js',"    $('#horde_api_key_button').on('click', async function (e) {", '\n    });']
 ];
 for (const [name,start,end] of names) {
    const code=read('scripts/'+name),from=code.indexOf(start);
    assert.ok(from>=0,name);
    const limit=code.indexOf(end,from+start.length);assert.ok(limit>from,name);
    const openai=name==='openai.js';
    const source=code.slice(from,limit)+(openai?'':'\n    });');
    let callback,notices=0,attempts=0;
    const denied=()=>{attempts++;throw Error('must not reach desktop connection path')};
    const vm={$:()=>({on:(_name,fn)=>{callback=fn}}),guardPairedConnection,isConnectionValidationSuspended:()=>false,
      toastr:{info:message=>{assert.match(message,/API key/i);notices++},error:denied,warning:denied},
      readSecretState:denied,writeSecret:denied,getStatusOpen:denied,getStatusTextgen:denied,getStatusNovel:denied,getStatusHorde:denied};
    if(openai)callback=runInNewContext(source+'\nonConnectButtonClick',vm);else runInNewContext(source,vm);
    assert.equal(typeof callback,'function',name);
    await callback({stopPropagation(){},originalEvent:{isTrusted:false}});
    await callback({stopPropagation(){},originalEvent:{isTrusted:true}});
    assert.equal(attempts,0,name);assert.equal(notices,1,name);
 }
} finally {delete globalThis.__VT_LAN_BROWSER__}

let foreign=0,managerReceipts=0;
try{
 const ctx=await browser.newContext({locale:'en-US',serviceWorkers:'block'});
 await ctx.route('**/*',async route=>{
   const url=new URL(route.request().url());
   if(url.origin!==origin){foreign++;return route.abort()}
   if(url.pathname==='/')return route.fulfill({contentType:'text/html',body:'<button id="connect">Connect</button><input id="api-key" readonly><p id="notice"></p>'});
   if(url.pathname==='/key-manager'){
     const page=read('tauri/web-host/key-manager.html').replaceAll('VT_KEY_GRANT','fixture-grant').replaceAll('VT_SCRIPT_NONCE','fixture-nonce').replace('VT_KEY_SCRIPT',()=>read('tauri/web-host/key-manager.mjs'));
     return route.fulfill({contentType:'text/html',body:page});
   }
   if(url.pathname==='/key-manager/api'){
     const body=route.request().postDataJSON();
     assert.equal(route.request().headers()['x-vt-csrf'],'fixture-grant');
     assert.equal(body.key,'api_key_openai');
     assert.ok(['list','add'].includes(body.action));
     if(body.action==='add'){
       assert.equal(body.value,'FIXTURE-NOT-A-REAL-KEY');managerReceipts++;
     }
     return route.fulfill({contentType:'application/json',body:JSON.stringify({keys:managerReceipts?[{id:'fixture-id',label:'Fixture',configured:true,active:true}]:[]})});
   }
   const path=url.pathname.slice(1);if(!/^[\w./-]+\.(?:m?js|json)$/.test(path)||path.includes('..'))return route.abort();
   return route.fulfill({contentType:'text/javascript',body:read(path)});
 });
 const page=await ctx.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));await page.goto(origin);
 await page.evaluate(async()=>{
   Object.defineProperty(window,'__VT_LAN_BROWSER__',{value:true});
   const {installWebHost}=await import('/tauri/web-host/install.js');
   const {guardPairedConnection,lanKeyGuidance}=await import('/scripts/util/lan-key-policy.js');
   window.audit={writes:0,backend:[],notices:0,lanKeyGuidance};
   installWebHost({identity:{platform:'ios',kind:'mobile'},backend:{async handle(request){
     audit.backend.push(request.url);
     if(request.url==='/api/secrets/read')return{status:200,headers:{'content-type':'application/json'},body:JSON.stringify({api_key_openai:[{id:'browser-provider',value:'MASK',active:true}]})};
     throw Error('unexpected route '+request.url);
   }},store:{load:()=>null,save:()=>{audit.writes++}}});
   document.querySelector('#connect').onclick=e=>{
     if(guardPairedConnection(e.isTrusted?message=>{audit.notices++;document.querySelector('#notice').textContent=message}:undefined))return;
     audit.writes++;
   };
 });
 await page.locator('#connect').evaluate(el=>el.click());
 assert.equal(await page.evaluate(()=>audit.notices),0);
 await page.locator('#connect').click();
 assert.match(await page.locator('#notice').textContent(),/Manage API Keys.*return control/);
 const result=await page.evaluate(async()=>{
   const out=[];
   for(const cmd of ['write_secret','delete_secret','rotate_secret','rename_secret','write-secret']){
     try{await window.__TAURI__.core.invoke(cmd,{dto:{key:'api_key_openai',value:'SYNTHETIC-NEVER-LOG'}});out.push(false)}
     catch(error){out.push(error.Unsupported)}
   }
   const state=await window.__TAURI__.core.invoke('read_secret_state');
   let other;try{await window.__TAURI__.core.invoke('unrelated')}catch(error){other=error.Unsupported}
   return {out,state,other,...audit,http:audit.lanKeyGuidance({protocol:'http:',language:'en'})};
 });
 assert.ok(result.out.every(x=>typeof x==='string'&&x.includes('Manage API Keys')&&!x.includes('SYNTHETIC')));
 assert.deepEqual(result.backend,['/api/secrets/read']);assert.equal(result.writes,0);
 assert.match(result.other,/Web Host does not support unrelated/);
 assert.match(result.http,/HTTP cannot edit API keys/);
 assert.equal(result.state.api_key_openai[0].value,'MASK');
 // Actual existing isolated manager document and script; local mocked receipt.
 await page.goto(origin+'/key-manager#api_key_openai');
 await page.locator('#key-add').click();
 await page.locator('#key-label').fill('Fixture');
 await page.locator('#key-value').fill('FIXTURE-NOT-A-REAL-KEY');
 await page.locator('#key-save').click();
 await page.waitForFunction(()=>document.querySelector('#key-status').textContent.includes('reconnect'));
 assert.equal(managerReceipts,1);assert.equal(await page.locator('#key-value').inputValue(),'');
 assert.equal(await page.getByText('FIXTURE-NOT-A-REAL-KEY',{exact:true}).count(),0);
 assert.equal(foreign,0);assert.deepEqual(errors,[]);
 console.log(JSON.stringify({actualConnectHandlers:4,hostMutationCommandsBlocked:5,presenceOnly:true,trustedConnectGuidance:true,syntheticQuiet:true,managerWriteReceipt:1,reconnectGuidance:true,noEcho:true,foreign,errors}));
}finally{await browser.close()}
