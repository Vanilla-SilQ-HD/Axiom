// Execute the same RU/EN dictionary as the WebView, with no user profile or network.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const list = (dir, ext) => fs.readdirSync(path.join(root, dir))
  .filter(name => name.endsWith(ext)).map(name => dir + '/' + name);

function language(lang) {
  const document = {
    documentElement: {},
    createTreeWalker: () => ({ nextNode: () => false }),
    querySelectorAll: () => [],
  };
  const ctx = { URLSearchParams, location: { search: '?lang=' + lang }, document, NodeFilter: { SHOW_TEXT: 4 } };
  vm.runInNewContext(read('ui/i18n.js'), ctx);
  assert.equal(document.documentElement.lang, lang);
  return ctx;
}

test('English captions and native notifications have a translation', () => {
  const en = language('en');
  const missing = new Set();
  for (const file of list('ui', '.js')) {
    if (file === 'ui/i18n.js') continue;
    for (const [, , source] of read(file).matchAll(/\buiText\((['"])([^'"\r\n]+)\1\)/g)) {
      if (/[а-яё]/iu.test(source) && en.uiText(source) === source) missing.add(source);
    }
  }
  for (const file of ['src/app.rs', ...list('src/app', '.rs')]) {
    for (const [, source] of read(file).matchAll(/\btext:\s*"([^"\\\n]+)"/g)) {
      if (/[а-яё]/iu.test(source) && en.uiNotice(source) === source) missing.add(source);
    }
  }
  assert.deepEqual([...missing], []);
});

test('Notice translation preserves user text and filenames', () => {
  const en = language('en');
  const ru = language('ru');
  const filename = 'Снимок страницы №7.png';
  assert.equal(en.uiNotice('Скачано: ' + filename), 'Downloaded: ' + filename);
  assert.equal(en.uiNotice('Скачивается ' + filename), 'Downloading ' + filename);
  assert.equal(ru.uiNotice('Скачивается ' + filename), 'Скачивается ' + filename);
  assert.equal(en.uiText(filename), filename);
  assert.equal(en.uiNotice('сервер вернул HTTP 502'), 'The server returned HTTP 502');
  assert.match(en.uiNotice('SHA256SUMS.txt и контрольная сумма GitHub не совпали'), /GitHub checksum/);
  assert.equal(en.uiNotice(''), '');
  assert.equal(en.uiNotice('Ошибка сети'), 'Network error');
  assert.equal(en.uiNotice('Добавлено 2, обновлено 0, пропущено 1. Пропущены: строка 4 — пустой пароль.'),
    'Added 2, updated 0, skipped 1. Skipped: Row 4 — empty password.');
  assert.ok(en.uiNotice(`Выгружено записей: 1 — в файл «${filename}». Пароли в нём не зашифрованы: удалите его, когда перенесёте их.`)
    .startsWith(`Exported 1 entries to “${filename}”`));
  assert.equal(en.uiPlural(22, 'пароль', 'пароля', 'паролей'), 'passwords');
  assert.equal(ru.uiPlural(22, 'пароль', 'пароля', 'паролей'), 'пароля');
});

test('Reading progress survives a zero-width WebKit window and a resize before the scroll event', () => {
  const calls = [];
  let align, moved, done = false;
  const ctx = {
    uiLanguage:'en', clearTimeout, setTimeout, requestAnimationFrame:cb=>cb(),
    ResizeObserver:class {
      constructor(fn){ align=fn; }
      observe(){}
      disconnect(){ done=true; }
    }
  };
  vm.runInNewContext(read('ui/study.js'), ctx);
  const study = ctx.createStudy({
    hub:{bind(){},context:{button:()=>({})}},send:(op,data)=>calls.push({op,data})
  });
  const scroll = {
    isConnected:true, clientWidth:0, clientHeight:96, scrollTop:0, scrollHeight:182000,
    querySelectorAll:()=>blocks, querySelector:()=>({}),
    getBoundingClientRect:()=>({top:12}),
    addEventListener(name, fn){ if (name==='scroll') moved=fn; }
  };
  const blocks = Array.from({length:62},(_,i)=>({
    getBoundingClientRect(){
      const height=scroll.scrollHeight/62;
      const top=12+i*height-scroll.scrollTop;
      return {top,bottom:top+height,height};
    }
  }));
  study.reader({article:{caption:{url:'https://example.test/reader'}},
    cursor:{block:31,offset:500,progress:5300},scroll,controls:{append(){}},style(){}});
  assert.equal(scroll.scrollTop,0);
  Object.assign(scroll,{clientWidth:938, clientHeight:731, scrollHeight:6200});
  align();
  moved();
  assert.equal(scroll.scrollTop,3105);
  Object.assign(scroll,{clientWidth:1220, scrollHeight:3100, scrollTop:2369});
  moved();
  align();
  assert.equal(scroll.scrollTop,1552.5);
  assert.equal(calls.length,0);
  scroll.scrollTop=1800;
  moved();
  study.done();
  assert(done);
  assert.equal(calls.length,1);
  assert.equal(calls[0].op,'remember');
  assert.equal(calls[0].data.cursor.block,36);
  assert.equal(calls[0].data.cursor.offset,0);
});

test('Website selection excludes editable fields, forms and hidden descendants', () => {
  const script=read('src/tabs/quote.js');
  const select=({field=false,inside=false,empty=false}={})=>{
    const root={ nodeType:1, closest:()=>inside,querySelectorAll:()=>[{}] };
    const sel={isCollapsed:empty,rangeCount:1,toString:()=> '  field notes  ',
      getRangeAt:()=>({commonAncestorContainer:root,intersectsNode:()=>field})};
    return vm.runInNewContext(script,{window:{getSelection:()=>sel}});
  };
  assert.equal(select(),'field notes');
  assert.equal(select({inside:true}),null);
  assert.equal(select({field:true}),null);
  assert.equal(select({empty:true}),null);
});

test('A quote spans paragraph breaks without moving the highlight into adjacent text', () => {
  const ctx={uiLanguage:'en', clearTimeout, requestAnimationFrame:cb=>cb(),
    ResizeObserver:class {observe(){} disconnect(){}}};
  vm.runInNewContext(read('ui/study.js'),ctx);
  const study=ctx.createStudy({hub:{bind(){},context:{
    button:()=>({}),node:(tag,cls,text)=>({tag,text,dataset:{}})
  }}});
  const blocks=['🔭   Mercury  and Venus', 'are  visible now.', 'Next: Saturn.'].map(textContent=>({
    textContent,nodes:[],replaceChildren(){this.nodes=[];},append(...nodes){this.nodes.push(...nodes);}
  }));
  const scroll={isConnected:true,clientWidth:0,querySelectorAll:()=>blocks,querySelector:()=>({}),addEventListener(){}};
  study.reader({article:{caption:{url:'https://example.test/sky'}},scroll,controls:{append(){}},style(){},
    quotes:[{text:'Mercury\tand Venus\n\nare visible',color:'sky',comment:'West'},
      {text:'Missing text',color:'gold'},{text:'Next:\u00a0  Saturn.',color:'rose'}]});
  assert.deepEqual(blocks.map(b=>b.nodes.map(n=>n.text??n).join('')),blocks.map(b=>b.textContent));
  assert.deepEqual(blocks.map(b=>b.nodes.find(n=>n.tag==='mark').text),['Mercury  and Venus','are  visible','Next: Saturn.']);
  assert.equal(blocks[1].nodes[1].title,'West');
  assert.equal(blocks[2].nodes[1].dataset.tint,'rose');
  study.done();
});

test('Wake completed short documents without revealing blank or loading pages', () => {
  const script=read('src/tabs/waking.rs').match(/const PROBE: &str = "([\s\S]*?)";/)[1];
  function ready(innerText,readyState='complete',visible=false,painted=true){
    const body={querySelectorAll:()=>[],innerText};
    const document={body,readyState,visibilityState:visible?'visible':'hidden'};
    const performance={getEntriesByType:()=>painted?[{name:'first-contentful-paint'}]:[]};
    return vm.runInNewContext(script,{document,performance});
  }
  assert.equal(ready('Index'),true);
  assert.equal(ready('Индекс','complete',true),true);
  assert.equal(ready('Index','loading'),false);
  assert.equal(ready('  '),false);
  assert.equal(ready('Loading','complete',true,false),false);
  assert.equal(ready('long text '.repeat(7),'interactive'),true);
});

test('Pane dividers follow independent cuts, including stacked and narrow grids', () => {
  const ui=language('en');
  vm.runInNewContext(read('ui/panes.js'),ui);
  const grid={ratio:.6,layout:{stacked:false,cross:[.3,.75]}};
  const page=(n,w=1008,h=808)=>ui.paneGeometry([1,2,3,4].slice(0,n),grid,w,h);
  assert.equal(page(2).bars.length,1);
  assert.equal(page(3).cells[0].h,808);
  assert.equal(page(4).cells[0].h,240);
  assert.equal(page(4).cells[1].h,600);
  assert.equal(page(4,408).cells[0].w,200);
  grid.layout.stacked=true;
  assert.equal(page(4).cells[0].w,300);
  assert.equal(page(4).cells[1].w,750);
  assert.equal(page(4).cells[3].y,488);
  assert.equal(page(3).bars[2].horizontal,false);
});

test('Page comparison retains duplicates, punctuation, and the original order of both editions', () => {
  const ui=language('ru');
  vm.runInNewContext(read('ui/versions.js'),ui);
  const a=['Введение','A','A','B','C','last'], b=['Введение','A','B','D','C','last.'];
  const rows=Array.from(ui.compareParagraphs(a,b));
  assert.deepEqual(rows.filter(([op])=>op!=='added').map(([,s])=>s),a);
  assert.deepEqual(rows.filter(([op])=>op!=='removed').map(([,s])=>s),b);
  assert.deepEqual(rows.filter(([op])=>op==='added').map(([,s])=>s),['D','last.']);
  assert.throws(()=>ui.compareParagraphs(Array(1401).fill(''),[]));
});

test('The shortcut editor preserves legacy letters, shows swaps and supports unassigned actions', () => {
  const ui = language('en');
  const controls = new Map();
  ui.document.documentElement.style = { setProperty() {} };
  ui.document.getElementById = id => {
    if (!controls.has(id)) controls.set(id, {
      getAttribute() { return id; },
      setAttribute(k,v) { this[k] = v; },
      removeAttribute(k) { delete this[k]; },
    });
    return controls.get(id);
  };
  const editor = vm.runInNewContext(read('ui/personal.js') + '\npersonal', ui);
  editor.configure({shortcuts:'GPBFA'});
  assert.equal(editor.keyboard('KeyG'), 'tab_library');
  assert.equal(editor.keyboard('KeyP'), 'vertical_tabs');
  assert.equal(editor.keyboard('KeyH'), 'palette');
  assert.equal(editor.keyboard('KeyL'), 'projects');
  assert.equal(editor.keyboard('KeyE'), null);
  const hub = controls.get('hubBtn');
  assert.equal(hub['aria-keyshortcuts'], 'Control+Shift+H');
  editor.configure({shortcuts:'AYEFB----'});
  assert.equal(editor.label('O'), '');
  assert.equal(editor.keyboard('KeyP'), null);
  assert.equal(hub['aria-keyshortcuts'], undefined);
  for (const shortcuts of ['AYEFBPPMO', 'AYEFBPTMO', 'GPB--', undefined]) {
    editor.configure({shortcuts});
    assert.equal(editor.label('P'), 'Ctrl+Shift+P');
    assert.equal(editor.keyboard('KeyO'), 'calendar');
    assert.equal(editor.keyboard('KeyT'), undefined);
  }
});

test('Calendar groups deadlines by local day and skips archived projects and completed tasks', () => {
  const ui = language('en'), elements = [];
  const now=new Date(2028,1,29,12);
  ui.Date=class extends Date {
    constructor(...args){ super(...(args.length ? args : [now.getTime()])); }
    static now(){ return now.getTime(); }
  };
  const node = (tag, cls, text) => {
    const el = {tag, cls, text, children:[], dataset:{}, classList:{toggle(){}},
      setAttribute(k,v){ this[k]=v; }, append(...items){ this.children.push(...items); }};
    elements.push(el);
    return el;
  };
  const planner = vm.runInNewContext(read('ui/planner.js')+'\ncreatePlanner',ui)({
    t:(ru,en)=>en, body:node('div'), node, row:()=>node('row'), heading:()=>node('h1'),
    desc:()=>node('small'), select:()=>node('select'), button:(s,onclick,i,cls)=>{
      const el=node('button',cls,s); el.onclick=onclick; return el;
    }
  });
  const at=(hour,minute)=>new Date(now.getFullYear(),now.getMonth(),now.getDate(),hour,minute).getTime()/1000;
  const task=(title,lane,h,m)=>({title, lane, due:at(h,m), checks:[]});
  const board={projects:[{id:'p',name:'A'},{id:'r',name:'R'}], archived:['r'], tasks:{
    p:[task('Evening','doing',23,59),task('First','todo',0,1),task('Finished','done',9,0)],
    r:[task('Archived','todo',8,30)]}};
  planner.reset('calendar');
  assert.equal(planner.view(board),true);
  const day=elements.find(el=>el['aria-current']==='date');
  assert.equal(day.text,'29');
  assert.equal(day.children[0].text,2);
  assert.deepEqual(elements.filter(el=>el.cls==='planner-title').map(el=>el.text),['First','Evening']);
  assert.equal(planner.opener(board,board.projects[0]).text,'Board · 2');
});
