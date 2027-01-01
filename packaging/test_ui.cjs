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
