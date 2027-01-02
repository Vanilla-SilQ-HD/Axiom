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
  assert(initial.length<=36 && bytes<=1100*1024,'Check for new eager dependencies or embeds');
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
    assistant:false,sync:false,tabs:location.search.includes('library=1'),map:false,projects:false,tools:false
  });
  window.calls=[];
  window.ipc={postMessage:s=>calls.push(JSON.parse(s))};
}

// Simulate actual save replies, including a second edit while the first is in flight.
function checkNoteClose(recv, assert) {
  const el=id=>document.getElementById(id);
  const close=tab=>recv({type:'finish_notebook',tab});
  const save=()=>calls.filter(c=>c.cmd==='notebook'&&c.action.op==='save').at(-1);
  const unsaved=()=>calls.filter(c=>c.cmd==='notebook'&&c.action.op==='unsaved').map(c=>c.action.value);
  const closing=()=>calls.filter(c=>c.cmd==='close_tab'||(c.cmd==='window'&&c.action==='close'));
  const input=text=>{
    el('noteBody').value=text;
    el('noteBody').dispatchEvent(new Event('input',{bubbles:true}));
  };
  const open=()=>{
    el('deskBtn').click();
    document.querySelector('#deskNav [data-view="notes"]').click();
    recv({type:'notebook',entries:[]});
    el('deskAdd').click();
  };
  const reply=(call,error)=>recv({type:'notebook_change',request:call.request,error,
    entry:error?null:{...call.action,id:'local',version:'v'+call.request}});
  open();
  input('First');
  close(null);
  const first=save();
  assert(first?.action.body==='First'&&!closing().length,'Window closed before save');
  input('Final');
  close(null);
  reply(first);
  const last=save();
  assert(last.action.id==='local'&&last.action.body==='Final'&&!closing().length,'Pending note changes were lost');
  reply(last,'storage');
  assert(unsaved().join()==='true','Update could restart over unsaved changes');
  assert(!closing().length&&el('noteBody').value==='Final'&&!el('deskMessage').hidden,'Lost draft after write error');
  close(null);
  reply(save());
  assert(closing().length===1&&closing()[0].action==='close','Failed to close after retry');
  assert(unsaved().join()==='true,false','Successful retry left unsaved marker');
  const stop=calls.findLastIndex(c=>c.cmd==='notebook'&&c.action.op==='watch'&&!c.action.open);
  assert(stop>0&&stop<calls.indexOf(closing()[0]),'Repeated close request would loop');
  open();
  input('Conflict');
  close(1);
  reply(save(),'changed');
  assert(closing().length===1&&!el('deskDiscard').hidden&&el('noteBody').value==='Conflict','Closed conflicted note');
  el('deskSave').click();
  assert(!save().action.id&&save().action.body==='Conflict','Lost conflict copy');
  close(1);
  reply(save());
  assert(closing().length===2&&closing()[1].cmd==='close_tab'&&closing()[1].id===1,'Wrong tab closed');
}

// Exercise a real lazy dialog in a separate window with the tab module enabled.
function probeLibrary() {
  const recv=window.silqo.recv;
  const power=minimized=>recv({type:'power',budget:{minimized,energy:false,keep:4}});
  const tab={id:1,window:1,here:true,web:true,url:'https://example.test/',title:'Inbox'};
  const list=()=>recv({type:'library_tabs',tabs:[{...tab}],recent:[]});
  const update=title=>recv({type:'library_title',id:1,title});
  const rows=document.getElementById('libraryRows');
  list();
  const first=rows.querySelector('.lib-main');
  if(!first)throw new Error('Library did not open');
  first.focus();
  power(true);
  const observer=new MutationObserver(()=>{});
  observer.observe(rows,{attributes:true,childList:true,subtree:true});
  for(let i=0;i<60;i++)update('Unread '+i);
  if(observer.takeRecords().length)throw new Error('Updated a minimized library');
  power(false);
  if(document.activeElement!==first || first.querySelector('b').textContent!=='Unread 59' ||
    observer.takeRecords().length>2)throw new Error('Lost library focus or replayed intermediate titles');
  observer.disconnect();
  power(true);
  update('Stale');
  list();
  power(false);
  if(rows.querySelector('b').textContent!=='Inbox')throw new Error('Outdated title after a full refresh');
  const search=document.getElementById('libraryQuery');
  search.value='pending';
  search.dispatchEvent(new Event('input'));
  if(rows.querySelector('.lib-row'))throw new Error('Unexpected search match');
  update('Pending');
  if(rows.querySelector('.lib-main b')?.textContent!=='Pending')throw new Error('Search result missing');
  if(failures.length)throw new Error(failures.join(' '));
  return 'library titles and focus';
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
  assert(!document.getElementById('content').classList.contains('nt') &&
    !document.getElementById('clock').textContent && !calls.some(c=>c.cmd==='theme_colors'),
    'Rendered a placeholder before settings and session restoration');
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
  const title=(id,title)=>recv({type:'tab_title',id,title});
  first.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:120,clientY:45}));
  const menu=document.querySelector('#tabm.on');
  const caption=menu?.querySelector('.tm-caption');
  assert(caption,'Missing tab menu');
  menu.scrollTop=24;
  const scroll=menu.scrollTop;
  observer.takeRecords();
  const addressBar=new MutationObserver(()=>{});
  addressBar.observe(document.getElementById('omni'),{attributes:true,childList:true,subtree:true});
  for(let n=0;n<40;n++)title(1,'Inbox '+n);
  const titleWrites=observer.takeRecords();
  assert(titleWrites.length>0&&titleWrites.length<=120&&titleWrites.every(r=>first.contains(r.target)&&
    (r.type!=='attributes'||r.attributeName==='data-label'||r.attributeName==='title')),
    'Title counter affected other tabs');
  assert(!addressBar.takeRecords().length,'Title counter rewrote the address bar');
  addressBar.disconnect();
  assert(caption.isConnected&&caption.textContent==='Inbox 39'&&menu.scrollTop===scroll,'Recreated or scrolled tab menu');
  title(1,'Inbox 39');
  title(2001,'Already closed');
  assert(!observer.takeRecords().length&&first.querySelector('.tt').textContent==='Inbox 39','Stale title patch');
  document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',code:'Escape',bubbles:true}));
  observer.takeRecords();
  const power=minimized=>recv({type:'power',budget:{minimized,energy:false,keep:4}});
  power(true);
  patch('While minimized');
  title(1,'Updated offline');
  assert(!observer.takeRecords().length,'Rendered background change in minimized window');
  power(false);
  assert(last.querySelector('.tt').textContent==='While minimized','Late change lost');
  assert(first.querySelector('.tt').textContent==='Updated offline','Minimized title lost');
  observer.disconnect();
  checkNoteClose(recv,assert);
  const input=document.activeElement;
  recv({type:'toast',text:'Не удалось сохранить вкладки. Проверьте доступ к профилю и место на диске.'});
  const notice=document.getElementById('omniMsg');
  const rect=notice.getBoundingClientRect();
  assert(notice.clientWidth>0&&rect.left>=0&&rect.top>=0&&rect.right<=innerWidth+1&&rect.bottom<=innerHeight+1&&
    notice.scrollWidth<=notice.clientWidth+1&&notice.scrollHeight<=notice.clientHeight+1,'Clipped profile warning');
  assert(input===document.activeElement,'Warning stole keyboard focus');
  // Deliver the next frame after the Ctrl+L command and the first input event.
  const raf=window.requestAnimationFrame, scheduled=[];
  window.requestAnimationFrame=fn=>{scheduled.push(fn);return -scheduled.length;};
  try {
    const blank={id:2001,space:1,url:'silqo://newtab',title:'New tab'};
    const top_sites=[{url:location.origin+'/guide',title:'Guide',pinned:true}];
    recv({type:'state',tabs:[tabs[0],blank],active:blank.id,space:1,spaces:[{id:1,name:'Main'}],groups:[],top_sites});
    recv({type:'hotkey',action:'focus_omnibox'});
    const address=document.getElementById('omniInput');
    address.value='@tabs guide';
    address.dispatchEvent(new Event('input',{bubbles:true}));
    window.requestAnimationFrame=raf;
    for(const frame of scheduled)frame(performance.now());
    assert(document.activeElement===address && address.value==='@tabs guide','New tab stole address focus');
  } finally { window.requestAnimationFrame=raf; }
  const tile=document.querySelector('#tiles .tile.pinned');
  tile.querySelector('.tile-x').click();
  document.querySelector('#ntUndo [data-undo]').click();
  assert(!tile.classList.contains('out')&&!calls.some(c=>c.cmd==='pin_site'||c.cmd==='unpin_site'),
    'Undo sent before the pending unpin');
  recv({type:'tiles_error'});
  assert(!document.querySelector('#ntUndo.on')&&notice.textContent.includes('save new tab shortcuts'),
    'New tab write error hidden');
  recv({type:'settings',settings:{ui_language:'en',onboarded:true,appearance:{layout:'two',speed:0,island:true}}});
  const movie={...tabs[1],id:2010,sleeping:false,audible:true};
  recv({type:'state',tabs:[tabs[0],movie],active:1,space:1,spaces:[{id:1,name:'Main'}],groups:[]});
  const player=title=>recv({type:'media',id:movie.id,info:{title,video:true,playing:true,toggle:true}});
  player('First chapter');
  const label=document.querySelector('.isl-t');
  assert(label.textContent==='First chapter','Background player missing');
  const playerUpdates=new MutationObserver(()=>{});
  for(const node of [document.querySelector('.isl'),strip]){
    playerUpdates.observe(node,{subtree:true,attributes:true,childList:true});
  }
  for(let n=0;n<40;n++)player('First chapter');
  assert(!playerUpdates.takeRecords().length,'Unchanged player moved the tab strip');
  playerUpdates.disconnect();
  player('Second chapter');
  assert(label.textContent==='Second chapter','Player metadata ignored');
  assert(!calls.some(c=>['agent_ask','library','page_tool','devices','sync','ai'].includes(c.cmd)),'Disabled service was used');
  assert(failures.length===0,failures.join(' '));
  return titleWrites.length+' title writes, 2000 tabs '+(ready-started).toFixed(1)+'ms, 40 patches '+elapsed.toFixed(1)+'ms, '+mutations.length+' writes';
}

test('2000 tabs, live titles, minimization, notes, undo, media and disabled modules', async t=>{
  const chrome=process.env.CHROME_BIN;
  if(!chrome){t.skip('Set CHROME_BIN to run the rendering checks');return;}
  const csp=rust.match(/const CSP: &str = "([\s\S]*?)";/)[1].replace(/\\\r?\n\s*/g,'');
  const scripts=new Map([['boot.js','('+bootstrap+')();'],['probe.js',
    checkNoteClose+'\n'+probeLibrary+'\n'+probe+`
    function run(fn){
      try{document.title='PASS '+fn();}catch(e){document.title='FAIL '+e.message;}
    }
    if(window.silqoModules.tabs){
      document.getElementById('libraryBtn').click();
      addEventListener('load',()=>run(probeLibrary));
    }else run(probe);
    `]]);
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
  async function check(query){
    const profile=fs.mkdtempSync(path.join(process.env.RUNNER_TEMP||os.tmpdir(),'silqo-ui-'));
    const {stdout}=await promisify(execFile)(chrome,[
      '--headless','--window-size=1440,800','--disable-sync','--disable-extensions','--disable-background-networking',
      '--no-default-browser-check','--no-first-run','--disable-component-update',
      '--user-data-dir='+profile,'--dump-dom','http://127.0.0.1:'+server.address().port+'/index.html?lang=en'+query
    ],{maxBuffer:24*1024*1024,timeout:60000,windowsHide:true});
    const result=stdout.match(/<title>(.*?)<\/title>/)?.[1];
    assert.match(result||'No UI result',/^PASS /);
    console.log(result);
  }
  try{
    await check('');
    for(const file of optional)assert(!requested.has(file+'.js'),'Early '+file);
    await check('&library=1');
    assert(requested.has('tab-library.js'),'Library module was not loaded');
  }finally{server.close();}
});
