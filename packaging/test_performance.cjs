// Real browser chrome with an in-memory IPC stub. Only the UI assets from
// this checkout are served. No user profile, external URL or server is used.
'use strict';
const assert = require('node:assert/strict');
const { execFile } = require('node:child_process');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { promisify } = require('node:util');
const test = require('node:test');
const vm = require('node:vm');

const root = path.join(__dirname, '..');
const read = relative => fs.readFileSync(path.join(root, relative), 'utf8');
const rust = read('src/ui/mod.rs');
const assets = new Map(Array.from(rust.matchAll(
  /path: "\/([^"]+)",\s+mime: "([^"]+)",\s+bytes: include_bytes!\("\.\.\/\.\.\/([^"]+)"\)/g),
  ([,name,mime,file]) => [name,{mime,file}]));
const index = read('ui/index.html');
const initial = Array.from(index.matchAll(/(?:src|href)="([^"]+\.(?:js|css))"/g), m=>m[1]);
const optional = ['tour','agent','assistant-settings','helper','settings','planner','workbench','studio',
  'tab-map','recovery','tab-library','page-tools','versions','photo','study','devices','sync',
  'workspace','center','tasks','history','download-filters','dlpage'];

test('Startup asset budget and registrations', () => {
  assert(initial.includes('app.js') && initial.includes('styles.css'));
  assert.equal(new Set(initial).size, initial.length);
  for (const name of optional) {
    assert(assets.has(name+'.js'),name);
    assert(!initial.includes(name+'.js') && !initial.includes(name+'.css'),name+' at startup');
  }
  const bytes = initial.reduce((total,file)=>total+Buffer.byteLength(read(assets.get(file).file)),0);
  console.log('Initial JS + CSS',initial.length,'assets,',bytes,'bytes');
  assert(initial.length<=46 && bytes<=1120*1024,'Check for new eager dependencies or embeds');
  for(const name of new Set(assets.keys())){
    if(!name.endsWith('.js') || name.startsWith('profile'))continue;
    const source=read(assets.get(name).file);
    if(!source.includes('features.'))continue;
    for(const [,file] of source.matchAll(/['"]([a-z-]+\.(?:js|css))['"]/g)){
      assert(assets.has(file),name+' uses unregistered '+file);
    }
  }
});

test('Draft checks are bounded, do not scan the document and fail closed', () => {
  const script=read('src/tabs/sleep.rs').match(/pub const DRAFT_TRACKER: &str = r"([\s\S]*?)";/)[1];
  assert.match(read('src/tabs/webview.rs'),/with_initialization_script_for_main_only\(super::sleep::DRAFT_TRACKER, false\)/);
  function page(overrides={}){
    const events={},window={frames:[]},document={};
    vm.runInNewContext(script,{window,document,...overrides,addEventListener:(name,fn)=>{events[name]=fn;}});
    const input=events.input;
    return {window,dirty:window.__silqoDraft,
      focusFrame(frame){document.activeElement={contentWindow:frame};events.blur();document.activeElement=null;},
      edit:(element,isTrusted=true)=>input({isTrusted,composedPath:()=>[element]})};
  }
  const first=page();
  const field={value:'draft',isConnected:true};
  first.edit(field,false);
  assert(!first.dirty());
  first.edit(field);
  first.edit({value:'',isConnected:true});
  assert(first.dirty());
  field.value='';
  assert(!first.dirty());
  field.value='revised';
  const outer=page();
  outer.window.frames.push(first.window);
  assert(outer.dirty());
  field.isConnected=false;
  assert(!outer.dirty());
  for(let i=0;i<65;i++)first.edit({isConnected:true,value:''});
  assert(first.dirty());
  const foreign={get __silqoDraft(){throw new Error('inaccessible');}};
  const host=page();
  host.window.frames.push(foreign);
  assert(!host.dirty());
  host.focusFrame(foreign);
  assert(host.dirty());
  host.window.frames.length=0;
  assert(!host.dirty());
  const legacy=page({WeakRef:undefined});
  legacy.edit(field);
  assert(legacy.dirty());
});

test('Tab hints stop sampling after sleep, removal or minimization', () => {
  const timers = new Map(), events = {};
  const register = (fn, delay) => { timers.set(fn, delay); return fn; };
  const cancel = fn => timers.delete(fn);
  const el = {isConnected:true, dataset:{id:'4'}, closest:()=>el, querySelector:()=>pill,
    classList:{contains:()=>false, add(){}, remove(){}}};
  const pill = {classList:{toggle(){}}};
  const strip = {addEventListener:(name, fn)=>{events[name]=fn;}};
  let tab = {url:'silqo://history'}, calls=0;
  const env = {
    document:{getElementById:()=>strip}, uiText:s=>s, uiLocale:'en',
    activity:{visible:()=>true, saving:()=>false, watch:fn=>{events.minimize=fn;}},
    addEventListener(){}, setTimeout:register, setInterval:register,
    clearTimeout:cancel, clearInterval:cancel
  };
  vm.runInNewContext(read('ui/tab-memory.js'), env);
  const hint = env.createTabMem({tabById:()=>tab, send:()=>calls++});
  const hover = () => {
    events.pointerover({target:el, pointerType:'mouse'});
    for (const fn of [...timers.keys()]) { timers.delete(fn); fn(); }
  };
  hover();
  assert.equal(calls,0);
  assert.equal(timers.size,0);
  tab = {url:'https://example.test/', sleeping:true};
  hover();
  assert.equal(pill.textContent,'спит');
  assert.equal(timers.size,0);
  tab.sleeping=false;
  hint.sync();
  assert.equal(timers.size,1);
  hint.onData({per_tab:true,tabs:[{id:4,memory:42*1024*1024}]});
  assert.match(pill.textContent,/42/);
  tab.sleeping=true;
  hint.sync();
  assert.equal(timers.size,0);
  tab=undefined;
  hint.sync();
  tab={url:'https://example.test/'};
  hover();
  assert.equal(calls,1);
  assert.equal(timers.size,1);
  el.isConnected=false;
  hint.sync();
  assert.equal(timers.size,0);
  el.isConnected=true;
  hover();
  events.minimize();
  assert.equal(timers.size,0);
});

function bootstrap() {
  window.failures=[];
  addEventListener('error',e=>failures.push(e.message||'UI error'));
  addEventListener('unhandledrejection',e=>failures.push(String(e.reason)));
  window.silqoModules=Object.freeze({
    assistant:false,sync:false,tabs:false,map:false,projects:false,tools:false
  });
  window.calls=[];
  window.ipc={postMessage:s=>calls.push(JSON.parse(s))};
}

function probe() {
  const assert=(ok,message)=>{if(!ok)throw new Error(message);};
  const recv=m=>window.silqo.recv(m);
  for (const id of ['syncDialog','libraryDialog']) {
    const header = document.querySelector('#'+id+' .lib-head');
    assert(getComputedStyle(header).display==='flex',id+' requires another panel to load');
  }
  const history=document.querySelector('.nt-hist');
  assert(getComputedStyle(history).position==='absolute','New tab requires history to load');
  const started=performance.now();
  const tabs=Array.from({length:2000},(_,i)=>({
    id:i+1,space:1,url:'https://example.test/'+i,favicon:0,
    title:'Tab '+(i+1),sleeping:i!==0,volume:100,zoom:100
  }));
  recv({type:'settings',settings:{ui_language:'en',onboarded:true,appearance:{speed:0}}});
  recv({type:'system',status:{platform:'linux',browsers:[],agents:[]}});
  const full=()=>recv({type:'state',tabs,active:1,space:1,spaces:[{id:1,name:'Main',color:'blue'}],groups:[]});
  full();
  const strip=document.getElementById('tablist');
  const first=strip.querySelector('.tab.on');
  const last=strip.querySelector('[data-id="2000"]');
  assert(first?.dataset.id==='1'&&last,'Initial strip');
  const ready=performance.now();
  const observer=new MutationObserver(()=>{});
  observer.observe(strip,{attributes:true,childList:true,subtree:true});
  const patch=title=>recv({type:'tab_updated',tab:{...tabs[1999],title}});
  for(let n=0;n<40;n++)patch('Updated '+n);
  const elapsed=performance.now()-ready;
  const mutations=observer.takeRecords();
  assert(mutations.length>0&&mutations.length<700,'Excessive tab strip writes');
  assert(mutations.every(r=>last.contains(r.target)),'Touched another tab');
  assert(first===strip.querySelector('.tab.on')&&last.querySelector('.tt').textContent==='Updated 39','Selection or title');
  const power=minimized=>recv({type:'power',budget:{minimized,energy:false,keep:4}});
  power(true);
  patch('While minimized');
  assert(!observer.takeRecords().length,'Rendered background change in minimized window');
  power(false);
  assert(last.querySelector('.tt').textContent==='While minimized','Late change lost');
  observer.disconnect();
  // Deliver the next frame after the Ctrl+L command and the first input event.
  const raf=window.requestAnimationFrame, scheduled=[];
  window.requestAnimationFrame=fn=>{scheduled.push(fn);return -scheduled.length;};
  try {
    const blank={id:2001,space:1,url:'silqo://newtab',title:'New tab'};
    recv({type:'state',tabs:[tabs[0],blank],active:blank.id,space:1,spaces:[{id:1,name:'Main'}],groups:[]});
    recv({type:'hotkey',action:'focus_omnibox'});
    const address=document.getElementById('omniInput');
    address.value='@tabs guide';
    address.dispatchEvent(new Event('input',{bubbles:true}));
    window.requestAnimationFrame=raf;
    for(const frame of scheduled)frame(performance.now());
    assert(document.activeElement===address && address.value==='@tabs guide','New tab stole address focus');
  } finally { window.requestAnimationFrame=raf; }
  assert(!calls.some(c=>['agent_ask','library','page_tool','devices','sync','ai'].includes(c.cmd)),'Disabled service was used');
  assert(failures.length===0,failures.join(' '));
  return '2000 tabs '+(ready-started).toFixed(1)+'ms, 40 patches '+elapsed.toFixed(1)+'ms, '+mutations.length+' writes';
}

test('2000 tabs, incremental updates, minimized window and disabled modules', async t=>{
  const chrome=process.env.CHROME_BIN;
  if(!chrome){t.skip('Set CHROME_BIN to run the rendering checks');return;}
  const csp=rust.match(/const CSP: &str = "([\s\S]*?)";/)[1].replace(/\\\r?\n\s*/g,'');
  const scripts=new Map([['boot.js','('+bootstrap+')();'],['probe.js',
    'try{document.title="PASS "+('+probe+')()}catch(e){document.title="FAIL "+e.message}']]);
  const requested=new Set();
  const server=http.createServer((req,res)=>{
    const name=req.url.slice(1).split('?')[0];
    const asset=assets.get(name);
    if(!asset&&!scripts.has(name)){res.writeHead(404);res.end();return;}
    requested.add(name);
    res.writeHead(200,{'Content-Type':asset?.mime||'text/javascript','Content-Security-Policy':csp});
    if(name==='index.html'){
      res.end(index.replace('<script src="i18n.js"', '<script src="boot.js"></script><script src="i18n.js"')
        .replace('</body>','<script src="probe.js"></script></body>'));
    }else if(asset)res.end(fs.readFileSync(path.join(root,asset.file)));
    else res.end(scripts.get(name));
  });
  await new Promise((resolve,reject)=>server.once('error',reject).listen(0,'127.0.0.1',resolve));
  try{
    const profile=fs.mkdtempSync(path.join(process.env.RUNNER_TEMP||os.tmpdir(),'silqo-ui-'));
    const {stdout}=await promisify(execFile)(chrome,[
      '--headless','--disable-sync','--disable-extensions','--disable-background-networking',
      '--no-default-browser-check','--no-first-run','--disable-component-update',
      '--user-data-dir='+profile,'--dump-dom','http://127.0.0.1:'+server.address().port+'/index.html?lang=en'
    ],{maxBuffer:24*1024*1024,timeout:60000,windowsHide:true});
    const result=stdout.match(/<title>(.*?)<\/title>/)?.[1];
    assert.match(result||'No UI result',/^PASS /);
    for(const file of optional)assert(!requested.has(file+'.js'),'Early '+file);
    console.log(result);
  }finally{server.close();}
});
