'use strict';

// После клика адрес выделяется в следующем кадре. Если до него уже
// начался ввод, выделение затрёт первые символы, включая локальный префикс @.
function selectAddressOnFocus(field) {
  let frame = null;
  function cancel() {
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
  }
  field.addEventListener('focus', () => {
    cancel();
    frame = requestAnimationFrame(() => {
      frame = null;
      if (document.activeElement === field) field.select();
    });
  });
  for (const event of ['blur', 'input', 'compositionstart']) field.addEventListener(event, cancel);
}

// Enter может прийти до ответа локального поиска. Ускоряем ожидающий
// запрос, но не переносим нажатие на другой текст или в другое окно.
function createLookupDelay(ms) {
  let timer, dispatch, waiting=false, submitted=null;
  function cancelEnter(){submitted=null;}
  function reset(){
    clearTimeout(timer);
    dispatch=null;
    waiting=false;
    cancelEnter();
  }
  function schedule(send){
    reset();
    waiting=true;
    dispatch=()=>{
      clearTimeout(timer);
      dispatch=null;
      send();
    };
    timer=setTimeout(dispatch,ms);
  }
  function submit(){
    if(!waiting)return false;
    submitted=performance.now();
    dispatch?.();
    return true;
  }
  function finish(){
    const enter=submitted!==null && performance.now()-submitted<2000;
    reset();
    return enter;
  }
  return {schedule,submit,finish,cancelEnter,reset,waiting:()=>waiting};
}

function otherKeyboard(text) {
  const latin="`qwertyuiop[]asdfghjkl;'zxcvbnm,.", russian='ёйцукенгшщзхъфывапролджэячсмитьбю';
  const low=text.toLowerCase();
  if(!/[a-zа-яё]/.test(low) || (/[a-z]/.test(low) && /[а-яё]/.test(low))) return '';
  const [a,b]=/[a-z]/.test(low)?[latin,russian]:[russian,latin];
  return Array.from(low,c=>a.includes(c)?b[a.indexOf(c)]:c).join('');
}

function searchShortcutOK(key,template) {
  if(!/^[a-z][a-z0-9-]{0,15}$/.test(key)||!template.startsWith('https://')||
     /[\s\\#]/.test(template)||template.split('%s').length!==2||
     new TextEncoder().encode(template).length>1024||!searchTemplateOk(template))return false;
  const u=new URL(template.replace('%s','word'));
  return !u.username && !u.password;
}

function shortcutSettings(box,ax) {
  const root=box.querySelector('#addressShortcuts');
  if(!root)return;
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const list=root.querySelector('.prefix-list'),key=root.querySelector('#prefixKey'),url=root.querySelector('#prefixURL');
  const current=()=>ax.B.search_shortcuts||[];
  const draw=()=>{
    list.replaceChildren();
    for(const entry of current()){
      if(!searchShortcutOK(entry.key,entry.template))continue;
      const row=document.createElement('div'), label=document.createElement('button'),remove=document.createElement('button');
      row.className='prefix-row';
      label.className='prefix-item btn';
      label.textContent=entry.key+'  ·  '+new URL(entry.template).hostname;
      label.title=entry.template;
      label.onclick=()=>{key.value=entry.key;url.value=entry.template;url.focus();};
      remove.textContent=t('Убрать','Remove');remove.className='btn';
      remove.setAttribute('aria-label',remove.textContent+' '+entry.key);
      remove.onclick=()=>{
        ax.B.search_shortcuts=current().filter(item=>item.key!==entry.key);
        ax.saveSettings(true);draw();
      };
      row.append(label,remove);list.append(row);
    }
    root.dataset.value=JSON.stringify(current());
  };
  if(root.dataset.value!==JSON.stringify(current()))draw();
  const apply=()=>{
    const k=key.value.trim().toLowerCase(),template=url.value.trim();
    const rows=current().filter(entry=>entry.key!==k);
    if(!searchShortcutOK(k,template)){
      ax.toast(t('Введите сокращение латиницей и HTTPS-адрес с одной меткой %s.','Use a Latin keyword and an HTTPS URL with one %s placeholder.'));
      return;
    }
    if(rows.length>=24)return ax.toast(t('Доступно до 24 сокращений.','Up to 24 shortcuts.'));
    ax.B.search_shortcuts=rows.concat({key:k,template});
    ax.saveSettings(true);key.value=url.value='';draw();
    ax.toast(t('Сокращение сохранено','Shortcut saved'));
  };
  root.querySelector('#prefixSave').onclick=apply;
  key.onkeydown=url.onkeydown=e=>{
    if(e.key==='Enter'&&!e.isComposing){e.preventDefault();if(e.target===key)url.focus();else apply();}
  };
}

function createAddressTools({hub,send,privateMode,prefs,redraw,modules}) {
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const scopes=[
    ['tabs','вкладки','tab','windows',t('Вкладки','Tabs')],
    ['bookmarks','закладки','bookmark','star',t('Закладки','Bookmarks')],
    ['history','история','history','clock',t('История','History')],
    ['notes','заметки','note','compose',t('Заметки','Notes')],
    ...modules.projects?[
    ['tasks','задачи','task','layout',t('Задачи','Tasks')],
    ['projects','проекты','project','work',t('Проекты','Projects')]]:[],
    ...modules.tools?[['quotes','цитаты','quote','compose',t('Цитаты','Quotes')]]:[]
  ];
  const lookup=createLookupDelay(45);
  let request=2147483648, active=null,entries=[],used=false;
  const status=title=>({kind:'status',title,ic:'search',sub:''});
  const empty=()=>[status(t('Ничего не найдено','No results'))];
  function reset(closing=false) {
    lookup.reset();
    active=null;entries=[];
    request=request>=4294967294?2147483648:request+1;
    if(closing&&used){send({cmd:'work',action:{op:'dismiss'}});used=false;}
  }
  function find(query) {
    used=true;
    send({cmd:'work',action:{op:'find',request,scope:active.scope[2],query:Array.from(query).slice(0,125).join('')}});
  }
  function accept(m) {
    if(!active||request!==m.request)return;
    const [, ,kind,ic,title]=active.scope;
    entries=m.results.filter(r=>r.kind===kind).slice(0,8).map(r=>({
      kind:'result',ic,title:r.title||r.url,sub:r.hint||r.url||title,input:r.url,
      act:()=>hub.visit(r)
    }));
    if(!entries.length && active.alternative) {
      const q=active.alternative;active.alternative='';request++;find(q);return;
    }
    if(!entries.length)entries=empty();
    active=null;
    redraw(lookup.finish() && kind==='tab');
  }
  function start(value) {
    reset();
    const q=value.trim(),low=q.toLowerCase();
    if(q.startsWith('>')){
      const phrase=low.slice(1).trim();
      const actions=hub.commands();
      const get=term=>actions.filter(it=>term.split(/\s+/).every(word=>it.words.toLowerCase().includes(word)));
      let rows=get(phrase);
      if(!rows.length&&otherKeyboard(phrase))rows=get(otherKeyboard(phrase));
      const exact=rows.findIndex(it=>it.words.toLowerCase().split('\n').includes(phrase));
      if(exact>0)rows.unshift(...rows.splice(exact,1));
      entries=rows.slice(0,8).map(it=>({kind:'command',ic:it.ic,title:it.title,sub:it.hint||t('Команды','Commands'),act:()=>{
        hub.open();
        if(hub.current()==='search')it.go();
      }}));
      if(!entries.length)entries=empty();
    }else if(q.startsWith('@')){
      if(privateMode){entries=[status(t('Поиск по профилю недоступен в приватном окне.','Profile search is unavailable in private windows.'))];return true;}
      const tag=low.slice(1).split(/\s+/)[0], query=q.slice(tag.length+1).trim();
      const corrected=otherKeyboard(tag);
      const scope=scopes.find(([en,ru])=>en===tag||ru===tag||en===corrected||ru===corrected);
      if(scope&&query){
        entries=[status(t('Поиск…','Searching…'))];
        active={scope,alternative:otherKeyboard(query)};
        lookup.schedule(()=>find(query));
      }else {
        entries=scopes.filter(([en,ru])=>en.startsWith(tag)||ru.startsWith(tag)||(corrected&&(en.startsWith(corrected)||ru.startsWith(corrected)))).map(([en,ru,,ic,title])=>({
          kind:'prefix',ic,title,sub:'@'+en,fill:'@'+(uiLanguage==='en'?en:ru)+' '
        }));
        if(!entries.length)entries=empty();
      }
    }else{
      const k=low.split(/\s+/)[0];
      const entry=prefs().search_shortcuts?.find(r=>r.key===k);
      if(!entry||!searchShortcutOK(k,entry.template))return false;
      const term=q.slice(k.length).trim(),host=new URL(entry.template).hostname;
      if(term) {
        let input='';
        try { input=entry.template.replace('%s',encodeURIComponent(term)); }
        catch { entries=empty(); return true; }
        entries=input.length<=8192?[{kind:'go',ic:'search',title:term,sub:host,input}]:
          [status(t('Слишком длинный запрос.','Query too long.'))];
      }else entries=[{kind:'prefix',ic:'search',title:host,sub:t('Введите запрос','Type a query'),fill:k+' '}];
    }
    return true;
  }
  return {start,accept,reset,items:()=>entries,submit:lookup.submit,cancelEnter:lookup.cancelEnter};
}
