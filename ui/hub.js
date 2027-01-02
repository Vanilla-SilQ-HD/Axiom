'use strict';

function createHub(ax) {
  const t = (ru, en) => uiLanguage === 'en' ? en : ru;
  const $ = id => document.getElementById(id);
  const send = (op, args = {}) => ax.send({ cmd: 'work', action: { op, ...args } });
  const state = ax.state;
  const dialog = $('hub'), launch = $('hubBtn');
  const label = t('Поиск и команды', 'Search and commands');
  const nav = node('nav', 'hub-nav'), body = node('div', 'hub-body'), message = node('div', 'hub-message');
  const dismiss = button(t('Закрыть', 'Close'), close, 'x', 'hub-close');
  dismiss.title = dismiss.textContent;
  dismiss.setAttribute('aria-label', dismiss.title);
  dismiss.lastChild.remove();
  dialog.append(row(nav, dismiss), body, message);
  dialog.setAttribute('aria-label', label);
  message.setAttribute('role', 'status');
  launch.setAttribute('aria-label', label);
  launch.onclick = () => ax.hotkey('palette');
  const colors = ['purple','blue','cyan','green','yellow','orange','red','pink','grey'];
  const colorNames = t(['Фиолетовый','Синий','Голубой','Зелёный','Жёлтый','Оранжевый','Красный','Розовый','Серый'],
    ['Purple','Blue','Cyan','Green','Yellow','Orange','Red','Pink','Grey']);
  const enabled=features.active;
  const pages = { search: t('Поиск', 'Search'), today:t('Сегодня','Today'), projects: t('Проекты', 'Projects'), rules: t('Правила', 'Rules') };
  const names = {task:t('Задачи','Tasks'),article:t('Статьи','Articles'),quote:t('Цитаты','Quotes'),tab:t('Вкладки','Tabs'),bookmark:t('Закладки','Bookmarks'),note:t('Заметки','Notes'),
    reading:t('Чтение','Reading list'),history:t('История','History'),project:t('Проекты','Projects'),cmd:t('Команды','Commands')};
  if(!enabled.projects){
    for(const key of ['today','projects','rules'])delete pages[key];
    delete names.project;delete names.task;
  }
  if(!enabled.tools){delete names.article;delete names.quote;}
  const lookup=createLookupDelay(140);
  let page = 'search', board, selected, editing, pending, discard, request = 0, wanted = null;
  let input, matches = [], filter = '', cursor = 0, choices = [], buttons = [];
  let prefs = { previews:false, gestures:false, pins:[] };
  const extra = new Map();
  let safe=false;

  function node(tag, cls, value) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (value != null) el.textContent = value;
    return el;
  }
  function row(...children) {
    const line = node('div', 'hub-row');
    line.append(...children);
    return line;
  }
  function glyph(name) {
    const el = node('span', 'hub-glyph');
    el.innerHTML = icon(name);
    el.setAttribute('aria-hidden', 'true');
    return el;
  }
  function button(text, fn, ic, cls) {
    const el = node('button', cls || 'hub-btn');
    el.type = 'button';
    if (ic) el.append(glyph(ic));
    el.append(text);
    el.onclick = fn;
    return el;
  }
  function info(text = '', bad = false) {
    message.classList.toggle('bad', bad);
    message.textContent = text;
    discard = false;
  }
  function heading(text) { return node('h2','',text); }
  function desc(text) { return node('p','hub-dim',text); }
  function field(hint, value = '', max = 64, tag = 'input') {
    const el = node(tag, 'hub-field');
    el.setAttribute('aria-label', hint);
    el.placeholder = hint;
    el.maxLength = max;
    el.value = value;
    return el;
  }
  function select(hint, options, val) {
    const el = node('select','hub-field');
    el.setAttribute('aria-label',hint);
    el.append(...options.map(([k,v])=>new Option(v,k)));
    el.value=val;
    return el;
  }
  function mark(text, checked) {
    const label = node('label','hub-toggle'), el = node('input');
    el.type='checkbox'; el.checked=checked;
    label.append(el, text);
    return label;
  }
  function change(edit, after) {
    if (pending) return;
    const revision = page==='tools' ? prefs.revision : board?.revision;
    if (!Number.isSafeInteger(revision)) return error('storage');
    // Rust rejects IPC messages above 256 KiB. Keep the dialog usable if
    // hundreds of individually valid addresses would exceed that limit.
    if (new TextEncoder().encode(JSON.stringify(edit)).length > 250 * 1024) {
      info(t('Слишком много данных. Выберите меньше страниц или сократите текст.',
        'Too much data. Select fewer pages or shorten the text.'),true);
      return;
    }
    pending = after || (() => render());
    body.inert = true;
    send('change',{revision,edit});
  }
  function canLeave() {
    if (pending) return false;
    if (!editing || discard) return true;
    info(t('Есть несохранённые изменения. Повторите действие, чтобы выйти без сохранения.',
      'You have unsaved edits. Repeat the action to leave without saving.'),true);
    discard = true;
    return false;
  }
  function close() {
    if (!dialog.open || !canLeave()) return;
    lookup.reset();
    ++request;
    extra.get(page)?.leave?.();
    dialog.close();
    ax.setOverlay('hub',false);
    if (!ax.private) send('dismiss');
    ++navigation;
    bench?.reset();
    bench?.noticesChanged({});
    body.replaceChildren();
    info();
    editing = board = selected = pending = input = wanted = null;
    choices=[]; matches=[]; buttons=[];
  }
  function run(fn) { close(); if (!dialog.open) fn(); }
  function open(next='search', context) {
    if (!Object.hasOwn(pages,next) || dialog.open || document.querySelector('dialog[open]')) return;
    if ((ax.private && !['search','tabs'].includes(next)) || (safe && next==='devices')) return;
    wanted=context || null;
    selected=context?.all?null:context?.project || state.spaces.find(s=>s.id===state.space)?.project || null;
    ax.setOverlay('hub',true);
    dialog.showModal();
    navigate(next,next==='today'?context?.work:context?.planner);
  }
  function navigate(next,plan) {
    if (!Object.hasOwn(pages,next) || !canLeave()) return;
    const target=++navigation;
    if((next==='projects'||next==='today')&&!bench){
      workspace.use(()=>{
        if(target===navigation&&dialog.open)navigate(next,plan);
      });
      return;
    }
    if(next==='today'||page==='today')bench?.reset(next==='today'?plan:null);
    planner?.reset(next==='projects'?plan:null);
    if(next==='projects' && plan==='calendar' && page==='search' && !wanted?.project)selected=null;
    editing=false;
    info();
    lookup.reset();
    ++request;
    if(next!==page)extra.get(page)?.leave?.();
    if(page==='devices' && next!==page)board=null;
    page=next;
    nav.replaceChildren();
    for (const [k,v] of Object.entries(pages)) {
      if ((ax.private && !['search','tabs'].includes(k))|| (safe && k==='devices')) continue;
      const b=button(v,()=>{ if (page===k && k==='projects' && !editing) selected=null; navigate(k); },null,'hub-nav-btn');
      b.setAttribute('aria-pressed',String(k===page));
      nav.append(b);
    }
    render();
    nav.querySelector('[aria-pressed=true]')?.scrollIntoView({block:'nearest',inline:'nearest'});
    if (page==='today'&&!ax.private&&!safe)send('notices');
    if (!ax.private && !board && ['projects','rules','today'].includes(page)) send('show');
  }
  function render() {
    body.replaceChildren(); body.scrollTop=0; body.inert=false;
    editing=false;
    if (page==='search') return search();
    if (extra.has(page)) return extra.get(page).render(wanted);
    if (!board) return body.append(desc(t('Загрузка…','Loading…')));
    if (page==='projects') return projects();
    if (page==='rules') return rules();
    if (page==='today') return bench.draw(board);
  }
  function commands() {
    const actions = [
      ['plus','Новая вкладка','New tab','new_tab','Ctrl+T'],
      ['windows','Новое окно','New window','new_window','Ctrl+N'],
      ['incognito','Приватное окно','Private window','new_incognito_window','Ctrl+Shift+N'],
      ['undo','Вернуть закрытую вкладку','Reopen closed tab','restore_tab','Ctrl+Shift+T'],
      ['search','Найти на странице','Find on page','find','Ctrl+F'],
      ['sliders','Настройки','Settings','settings','Ctrl+,'],
      ['layout','Вертикальные вкладки','Vertical tabs','vertical_tabs',personal.label('Y')],
      ['moon','Режим концентрации','Focus mode','focus_mode',personal.label('F')],
      ['max','Полный экран','Full screen','fullscreen','F11'],
      ['reload','Обновить страницу','Reload page','reload','Ctrl+R']
    ];
    if (!ax.private) actions.unshift(
      ['layout','Настроить главную и виджеты','Customise home and widgets',()=>run(()=>ax.customize('home'))],
      ['sliders','Редактор панели и компактный режим','Toolbar editor and compact mode',()=>run(()=>ax.customize('panel'))],
      ['palette','Галерея тем','Theme gallery',()=>run(()=>ax.customize('themes'))],
      ...enabled.projects?[
      ['clock','Сегодня и ближайшие сроки','Today and upcoming deadlines',()=>navigate('today')],
      ['layers','Входящие материалы','Materials inbox',()=>navigate('today',{view:'inbox'})],
      ['clock','Центр уведомлений','Notification centre',()=>navigate('today',{view:'notices'})],
      ...webLink()&&!safe?[['work','Сохранить в проект','Save to project',()=>keep(webLink())]]:[],
      ['work','Проекты и закладки','Projects and saved links',()=>navigate('projects'),personal.label('G')],
      ['clock','Календарь задач и напоминаний','Task calendar and reminders',()=>navigate('projects','calendar'),personal.label('O')],
      ['grp','Группировка вкладок и жесты','Tab grouping and gestures',()=>navigate('rules')]]:[],
      ...enabled.tabs?[['library','Библиотека вкладок','Tab library','tab_library',personal.label('A')]]:[],
      ['layers','Заметки и чтение','Notes and reading list','desk',personal.label('E')],
      ['cpu','Диспетчер задач','Task manager','task_manager','Shift+Esc'],
      ...safe||!enabled.sync?[]:[['swap','Синхронизация Silqo','Silqo Sync',()=>run(ax.sync)]],
      ['clock','История','History','history','Ctrl+H'],
      ['download','Загрузки','Downloads','downloads','Ctrl+J'],
      ['star','Закладка для текущей страницы','Toggle bookmark','bookmark','Ctrl+D'],
      safe?['shield','Вернуться в обычный профиль','Return to normal profile',()=>run(()=>ax.send({cmd:'diagnostic'}))]:
        ['shield','Открыть безопасный режим','Open safe mode',()=>run(()=>ax.send({cmd:'diagnostic'}))],
      ...Array.from(extra.entries()).flatMap(([k,x])=>k==='devices'&&safe?[]:x.commands?.() || []));
    return actions.map(([ic,ru,en,a,hint])=>({ic,kind:'cmd',title:t(ru,en),hint,words:ru+'\n'+en,go:typeof a==='function'?a:()=>run(()=>ax.hotkey(a))}));
  }
  function search() {
    matches=[]; filter=''; cursor=0;
    input=field(ax.private? t('Найти команду','Find a command') : t('Вкладки, закладки, заметки, история и команды','Tabs, bookmarks, notes, history and commands'),'',126);
    input.id='hubQuery';
    input.autocomplete='off';
    input.setAttribute('role','combobox');
    input.setAttribute('aria-controls','hubMatches');
    input.setAttribute('aria-expanded','true');
    const bar=row(glyph('search'),input,node('kbd','','Esc'));
    bar.classList.add('hub-search');
    const filters=node('div','hub-filters');
    if (!ax.private) {
      for (const [k,title] of [['',t('Всё','All')],...Object.entries(names)]) {
        const b=button(title,()=>{
          lookup.cancelEnter();
          filter=k;cursor=0;
          for(const btn of filters.children)btn.setAttribute('aria-pressed',String(btn===b));
          suggestions(); input.focus();
        },null,'hub-filter');
        b.setAttribute('aria-pressed',String(!k));
        filters.append(b);
      }
    }
    const list=node('div','hub-list');
    list.id='hubMatches';list.setAttribute('role','listbox');list.setAttribute('aria-label',label);
    body.append(bar,filters,list);
    input.oninput=()=>{
      ++request;
      lookup.reset();
      matches=[]; cursor=0;
      const query=input.value.trim();
      if (!ax.private && query && !query.startsWith('>')) {
        const n=request;
        lookup.schedule(()=>send('find',{request:n,query}));
      }
      suggestions();
    };
    input.onblur=lookup.cancelEnter;
    input.onkeydown=e=>{
      if(e.isComposing)return;
      if(e.key==='Enter'){
        e.preventDefault();
        if(choices[cursor])choices[cursor].go();
        else lookup.submit();
        return;
      }
      lookup.cancelEnter();
      if(!['ArrowUp','ArrowDown'].includes(e.key)||!choices.length)return;
      e.preventDefault();
      selectRow((cursor+(e.key==='ArrowDown'?1:-1)+choices.length)%choices.length,true);
    };
    suggestions();
    input.focus();
  }
  function selectRow(i,scroll) {
    buttons[cursor]?.setAttribute('aria-selected','false');
    cursor=i;
    const b=buttons[cursor];
    if(!b){input.removeAttribute('aria-activedescendant');return;}
    input.setAttribute('aria-activedescendant',b.id);
    b.setAttribute('aria-selected','true');
    if(scroll)b.scrollIntoView({block:'nearest'});
  }
  function visit(r) {
    if(r.kind==='quote'){if(!dialog.open)open('study');if(dialog.open)ax.quote(r.id);return;}
    if(r.kind==='project'||r.kind==='task'){
      const [project,task]=r.id.split(':');
      const plan=task?{task}:null;
      if(!dialog.open){open('projects',{project,planner:plan});return;}
      selected=project;navigate('projects',plan);return;
    }
    const fromHub=dialog.open;
    run(()=>{
      if(r.kind==='tab')ax.send({cmd:'library',action:{op:'focus',id:Number(r.id)}});
      else if(r.kind==='note')ax.note(r.id);
      else if(r.kind==='article')ax.send({cmd:'page_tool',action:{op:'open',saved:Number(r.id)}});
      else if(r.url)ax.send({cmd:fromHub?'new_tab':'open_or_focus',input:r.url});
    });
  }
  function suggestions() {
    const list=$('hubMatches');
    if (!input || !list) return;
    const raw=input.value.trim().toLowerCase(), commandsOnly=raw.startsWith('>');
    const parts=raw.replace(/^>/,'').trim().split(/\s+/);
    const contains=v=>parts.every(word=>v.toLowerCase().includes(word));
    let items=commands().filter(c=>contains(c.words));
    const phrase=parts.join(' ');
    if(phrase) {
      const exact=items.findIndex(c=>c.words.toLowerCase().split('\n').includes(phrase));
      if(exact>0)items.unshift(...items.splice(exact,1));
    }
    if(!commandsOnly && raw)items=[...matches.map(r=>({
      ...r,ic:({task:'layout',article:'file',quote:'compose',tab:'globe',bookmark:'star',history:'clock',note:'compose',reading:'library',project:'work'})[r.kind],
      go:()=>visit(r)
    })),...items];
    choices=filter?items.filter(r=>r.kind===filter):items;
    buttons=choices.map((it,i)=>{
      const b=node('button','hub-hit'), label=node('span','hub-hit-label');
      b.type='button'; b.tabIndex=-1;b.id='hubOpt'+i;
      b.setAttribute('role','option');b.setAttribute('aria-selected','false');
      label.append(node('b','',it.title||it.hint||it.url||names[it.kind]));
      if(it.kind!=='cmd' && it.kind!=='project' && (it.url||it.hint))
        label.append(node('small','',[it.hint,it.url].filter(Boolean).join('  ·  ')));
      b.append(glyph(it.ic),label,node('kbd','',it.kind==='cmd'?(it.hint||'↵'):names[it.kind]));
      b.onmousedown=e=>e.preventDefault();
      b.onpointermove=()=>selectRow(i,false);
      b.onclick=it.go;
      return b;
    });
    list.replaceChildren(...buttons);
    if(!buttons.length)list.append(desc(lookup.waiting()?t('Поиск…','Searching…'):
      raw?t('Ничего не найдено','No results'):t('Введите часть названия или адреса','Type part of a name or URL')));
    selectRow(Math.min(cursor,Math.max(0,buttons.length-1)),true);
  }
  function switchTo(id) {
    if (!ax.spacesOn()) {info(t('Включите рабочие пространства в разделе «Раскладка».','Enable workspaces in Layout first.'),true);return;}
    run(()=>send('switch',{id}));
  }
  const pickerBox=$('projectPicker'), quick=pickerBox.querySelector('select');
  let pickerKey='';
  function picker(){
    const projects=prefs.projects || [];
    pickerBox.hidden=!enabled.projects || ax.private || !projects.length || !ax.spacesOn();
    if (pickerBox.hidden) return;
    const project=projects.find(p=>p.id===state.spaces.find(s=>s.id===state.space)?.project);
    const key=[prefs.revision,project?.id].join('|');
    if(key===pickerKey)return;
    pickerKey=key;
    quick.replaceChildren(new Option(pages.projects,''),...projects.map(p=>new Option([p.icon,p.name].filter(Boolean).join(' '),p.id)),
      new Option(t('Все проекты…','All projects…'),'list'));
    quick.value=project?.id || '';
    quick.setAttribute('aria-label',t('Переключить проект','Switch project'));
    pickerBox.title=project?.name||quick.getAttribute('aria-label');
    pickerBox.querySelector('b').textContent=project?.name || pages.projects;
    quick.onchange=()=>{
      const id=quick.value;
      quick.value=project?.id || '';
      if (!id || id==='list') { open('projects',{all:true}); return; }
      send('resume',{id});
    };
  }
  function projectList(p) {
    const b=node('button','hub-project'), description=node('span','hub-hit-label');
    description.append(node('b','',p.name),node('small','',t('Вкладки в копии','Saved tabs')+' · '+(p.saved?.tabs.length||0)+'     '+t('Заметки','Notes')+' · '+p.notes.length));
    const symbol=node('span','hub-symbol',p.icon||p.name.slice(0,1).toUpperCase());
    symbol.dataset.color=p.color;
    b.append(symbol,description,glyph('arrowR'));
    b.onclick=()=>{selected=p.id;render();};
    return b;
  }
  function webLink() {
    const tab=ax.activeTab();
    if (!tab || tab.ai || !/^https?:\/\//.test(tab.url)) return null;
    try {
      const url=new URL(tab.url);
      if (url.username||url.password)return null;
      return {title:tab.title||url.hostname,url:tab.url};
    } catch {return null;}
  }
  function watchEdits(scope) {
    scope.addEventListener('input',()=>{editing=true;discard=false;});
  }
  function projectEdit(p) {
    const name=field(t('Название проекта','Project name'),p?.name);
    const symbol=field(t('Значок','Icon'),p?.icon,8);
    symbol.classList.add('hub-icon-field');
    const color=select(t('Цвет','Color'),colors.map((k,i)=>[k,colorNames[i]]),p?.color||'purple');
    const preview=node('span','hub-symbol',p?.icon||'S');
    color.onchange=()=>{preview.dataset.color=color.value;};
    symbol.oninput=()=>{preview.textContent=symbol.value || 'S';};
    color.onchange();
    const form=node('form','hub-form');
    const template=select(t('Шаблон проекта','Project template'),[
      ['',t('Пустой проект','Blank project')],['work',t('Работа','Work')],['study',t('Учёба','Study')],
      ['personal',t('Личные дела','Personal')]],'');
    const save=button(p?t('Сохранить','Save'):t('Создать проект','Create project'),null,'check','hub-btn hub-primary');
    save.type='submit';
    form.append(heading(p?t('Оформление проекта','Project appearance'):t('Новый проект','New project')),
      desc(t('Проект открывается в своём рабочем пространстве. Чтобы разделить аккаунты сайтов, используйте контейнеры.',
        'Each project opens in its own workspace. Use containers to keep site accounts separate.')),
      row(preview,name),row(symbol,color),...(p?[]:[desc(t('Шаблоны добавляют на доску три задачи и чек-лист.',
        'Templates add three tasks and a checklist to the board.')),template]),row(save,button(t('Назад','Back'),()=>navigate('projects'))));
    form.onsubmit=e=>{
      e.preventDefault();
      if (!name.value.trim()) { name.focus(); return; }
      const base={name:name.value.trim(),icon:symbol.value.trim(),color:color.value};
      change(template.value?{...base,kind:'template',template:template.value,english:uiLanguage==='en'}:
        {kind:p?'style':'create',...(p?{id:p.id}:{}),...base},
        m=>{selected=m.created||p?.id;planner.reset(template.value?'board':null);render();});
    };
    watchEdits(form);
    body.replaceChildren(form);
    name.focus();
  }
  function noteEdit(p,index) {
    const n=p.notes[index];
    const title=field(t('Заголовок','Note title'),n?.title);
    const text=field(t('Текст заметки','Note text'),n?.text,16384,'textarea');
    const save=()=>{
      if (!title.value.trim()) {title.focus();return;}
      change({kind:'note',id:p.id,index,title:title.value.trim(),text:text.value});
    };
    const form=node('div','hub-form');
    form.append(heading(p.name),title,text,row(button(t('Сохранить','Save'),save,'check','hub-btn hub-primary'),
      button(t('Назад','Back'),()=>navigate('projects'))));
    form.onkeydown=e=>{if(e.ctrlKey&&!e.shiftKey&&!e.altKey&&e.code==='KeyS'){e.preventDefault();save();}};
    body.replaceChildren(form);
    watchEdits(form);
    title.focus();
  }
  function projectOptions(p){
    body.replaceChildren();
    const card=node('div','hub-form');
    const home=field(t('Адрес стартовой страницы','Home page URL'),board.homes?.[p.id]||'',8192);
    home.type='url';
    const auto=mark(t('Автосохранение вкладок','Autosave tabs'),!!board.auto?.includes(p.id));
    const cancel=button(t('Назад','Back'),()=>{if(canLeave())render();},'arrowL');
    const apply=button(t('Сохранить','Save'),()=>{
      const url=home.value.trim();
      if(url && !profileLink(url)) return info(t('Укажите адрес HTTP или HTTPS без пароля.','Enter an HTTP or HTTPS address without credentials.'),true);
      change({kind:'preferences',id:p.id,home:url,auto:auto.firstChild.checked});
    },'check','hub-btn hub-primary');
    const archive=button(t('В архив','Archive project'),()=>{
      if (!canLeave())return;
      change({kind:'archive',id:p.id,archived:true},()=>{selected=null;render();});
    },'folder');
    card.append(row(cancel,archive),heading(p.name),auto,desc(t('Сохраняются веб-страницы, группы и расположение. Если проект открыт в двух окнах, приоритет у активного окна.',
      'Keeps web pages, groups and layout. If two windows show this project, the active one takes priority.')),
      heading(t('Стартовая страница','Home page')),home,
      desc(t('Открывается в пустом проекте и по Ctrl+T. Пустое поле возвращает обычную новую вкладку. Адрес остаётся локальной настройкой.',
        'Opens in an empty project and with Ctrl+T. Leave blank for the usual new tab. This setting stays on this device.')),row(apply));
    watchEdits(card);
    body.append(card);
  }
  function history(p){
    const previous=(board.timeline||[]).filter(v=>v.id===p.id);
    body.replaceChildren(button(t('Назад','Back'),render,'arrowL'),heading(p.name+' · '+t('История версий','Version history')),
      desc(t('Хранится до 12 недавних версий. Откат сохранит текущую версию в истории и приостановит автосохранение. Открытые вкладки останутся на месте.',
        'Up to 12 recent versions. Restoring keeps the current version in history and pauses autosave. Open tabs stay in place.')));
    if (!previous.length) body.append(desc(t('Пока нет прошлых версий','No previous versions yet')));
    for (const v of previous){
      const label=new Date(v.updated*1000).toLocaleString(uiLanguage==='en'?'en-GB':'ru-RU');
      const restore=button(t('Восстановить','Restore'),()=>{
        if (!restore.dataset.confirm) {
          restore.dataset.confirm='true';
          restore.textContent=t('Подтвердить откат','Confirm restore');
          return;
        }
        change({kind:'restore',id:p.id,version:v.version},()=>{
          render();
          info(t('Восстановлено. Нажмите «Открыть копию», чтобы загрузить сохранённые вкладки.','Restored. Use “Open saved tabs” to load the restored pages.'));
        });
      },'undo');
      const item=node('div','batch-item');
      item.append(row(node('strong','',v.name),node('time','',label)),row(
        desc([t('Вкладки','Tabs')+' · '+v.tabs,names.note+' · '+v.notes,names.bookmark+' · '+v.links].join('   /   ')),restore));
      body.append(item);
    }
  }
  function projects() {
    const p=board.projects.find(p=>p.id===selected);
    if(planner.view(board,board.archived?.includes(p?.id)?null:p))return;
    if(!p) {
      body.append(row(heading(pages.projects),planner.calendarButton(),button(t('Новый проект','New project'),()=>projectEdit(),'plus','hub-btn hub-primary')),
        desc(t('В каждом проекте можно хранить свои вкладки, заметки и закладки. Привяжите сайты к проектам на вкладке «Правила».',
          'Give each project its own tabs, notes and bookmarks. Use Rules to route sites into projects.')));
      const archive=node('details','hub-saved');
      archive.append(node('summary','',t('Архив','Archive')+' · '+(board.archived?.length||0)));
      for(const entry of board.projects) (board.archived?.includes(entry.id)?archive:body).append(projectList(entry));
      if(board.archived?.length) body.append(archive);
      if(!board.projects.length)body.append(desc(t('Начните с проекта для работы, учёбы или отдыха.','Start with a project for work, study or leisure.')));
      return;
    }
    const back=button(t('Все проекты','All projects'),()=>{selected=null;render();},'arrowL');
    if (board.archived?.includes(p.id)) {
      body.append(back,heading(p.name),desc(t('Проект в архиве. Его правила, автосохранение и передача на другие устройства приостановлены.',
        'Archived project. Rules, autosave and sharing are paused.')),
        button(t('Вернуть из архива','Unarchive'),()=>change({kind:'archive',id:p.id,archived:false}),'undo'));
      return;
    }
    const style=button(t('Оформление','Appearance'),()=>projectEdit(p),'palette');
    const head=projectList(p);
    head.onclick=()=>switchTo(p.id);
    const md=button(t('Экспорт в Markdown','Export Markdown'),()=>send('markdown',{project:p.id,revision:board.revision}),'download');
    md.title=t('Заметки, задачи, источники и цитаты со страниц проекта','Project notes, tasks, sources and quotes from project pages');
    body.append(row(back,style,md),head);
    const space=state.spaces.find(s=>s.project===p.id);
    const go=button(p.saved?t('Продолжить проект','Continue project'):t('Перейти в проект','Go to project'),
      ()=>p.saved?run(()=>send('resume',{id:p.id})):switchTo(p.id),'work','hub-btn hub-primary');
    const actions=row(go,button(t('Файлы проекта','Project files'),()=>run(()=>ax.send({cmd:'downloads_project',project:p.id})),'download'));
    if (space) {
      const capture=button(t('Сохранить вкладки','Save tabs'),()=>{
        if (p.saved && !capture.dataset.confirm) {
          capture.dataset.confirm='yes';
          capture.textContent=t('Заменить копию','Replace saved tabs');
          info(t('Будет обновлена копия вкладок этого проекта.','This updates the saved tabs for this project.'));
          return;
        }
        change({kind:'capture',id:p.id});
      },'tack');
      actions.append(capture);
    }
    if(p.saved) actions.append(button(t('Открыть копию','Open saved tabs'),()=>run(()=>send('reopen',{id:p.id})),'windows'));
    body.append(actions);
    const options=button(t('Запуск и сохранение','Startup and saving'),()=>projectOptions(p),'sliders');
    const versions=button(t('История версий','Version history'),()=>history(p),'clock');
    body.append(row(planner.opener(board,p),planner.calendarButton(),options,versions),bench.project(p,board));
    if (state.space!==space?.id) {
      const a=ax.activeTab();
      if(a && webLink() && !a.pinned && !a.group && !a.split && ax.spacesOn()){
        body.append(button(t('Перенести текущую вкладку в проект','Move current tab to project'),()=>run(()=>send('move',{id:p.id,tab:{id:a.id,url:a.url}})),'arrowR'));
      }
    }
    body.append(desc(t('Сохраняются веб-страницы этого пространства, пары, закрепления и группы. Копия откроется в отдельном окне.',
      'Save the web pages, splits, pins and groups in this workspace. The saved version opens in another window.')));
    if(p.saved) {
      const inspect=node('details','hub-saved');
      inspect.append(node('summary','',t('Страницы','Pages')+' · '+p.saved.tabs.length));
      for(const tab of p.saved.tabs)inspect.append(linkRow(tab));
      body.append(inspect);
    }
    for (const v of board.branches?.[p.id]||[]){
      const details=node('details','hub-saved');
      details.append(node('summary','',t('Ветка','Branch')+' · '+v.name+' · '+v.pages.tabs.length));
      details.append(button(t('Открыть ветку','Open branch'),()=>run(()=>send('open_branch',{project:p.id,key:v.key})),'windows'));
      for(const page of v.pages.tabs)details.append(linkRow(page));
      body.append(details);
    }
    body.append(row(heading(names.note),button(t('Новая заметка','New note'),()=>noteEdit(p,null),'plus')));
    for (const [i,n] of p.notes.entries()) {
      const b=button(n.title,()=>noteEdit(p,i),'compose','hub-hit');
      b.title=n.text.slice(0,300);
      body.append(b);
    }
    const links=row(heading(names.bookmark));
    const link=webLink();
    if(link && !p.links.some(l=>l.url===link.url))
      links.append(button(t('Добавить страницу','Add current page'),()=>change({kind:'bookmark',id:p.id,link}),'star'));
    body.append(links);
    for(const entry of p.links)body.append(linkRow(entry));
  }
  function linkRow(item) {
    const b=button(item.alias||item.title||item.url,()=>run(()=>ax.send({cmd:'new_tab',input:item.url})),'globe','hub-hit');
    b.title=item.url;
    return b;
  }
  function rules() {
    const card=node('div','hub-form');
    const bySite=mark(t('Группировать вкладки одного сайта','Group tabs from the same site'),board.by_site);
    const previews=mark(t('Предпросмотр при наведении на вкладку','Show previews on tab hover'),board.previews);
    const gestures=mark(t('Включить жесты мышью','Enable mouse gestures'),board.gestures);
    const list=node('div','hub-rules');
    const addRule=(r={})=>{
      const host=field(t('Домен или URL','Domain or URL'),r.host,1024);
      const group=field(t('Название группы','Group name'),r.group);
      const project=select(t('Проект','Project'),[['',t('Оставить в текущем','Keep in current workspace')],...board.projects.map(p=>[p.id,p.name])],r.project||'');
      const subdomains=mark(t('Включая поддомены','Include subdomains'),r.subdomains||false);
      const el=node('div','hub-rule');
      el.append(row(host,button(t('Убрать правило','Remove rule'),()=>{el.remove();editing=true;discard=false;},'minus')),row(group,project),subdomains);
      el.read=()=>({host:host.value.trim(),group:group.value.trim(),project:project.value,subdomains:subdomains.firstChild.checked});
      list.append(el);
      return host;
    };
    board.rules.forEach(addRule);
    const save=button(t('Сохранить','Save'),()=>{
      const rules=Array.from(list.children,el=>el.read());
      if(rules.some(r=>!r.host||(!r.group&&!r.project))) {
        info(t('Укажите сайт и группу или проект для каждого правила.','Each rule needs a site and a group or project.'),true);return;
      }
      change({kind:'rules',rules,by_site:bySite.firstChild.checked,previews:previews.firstChild.checked,gestures:gestures.firstChild.checked},
        ()=>{render();info(t('Настройки сохранены.','Settings saved.'));});
    },'check','hub-btn hub-primary');
    card.append(heading(t('Вкладки и навигация','Tabs and navigation')),...enabled.tools?[previews]:[],gestures,
      desc(t('Проведите мышью по странице с зажатым колёсиком или с Alt и левой кнопкой. Влево и вправо — назад и вперёд. Вверх и вниз — к началу и концу страницы.',
        'Drag with the middle mouse button, or with Alt and the left button. Go left or right for back and forward, up or down for the top and bottom.')),
      bySite,heading(t('Правила для сайтов','Site rules')),
      desc(t('Для каждого сайта укажите группу, проект или оба варианта. Сработает самое точное правило. Закрепления, пары и ручные группы останутся на месте.',
        'Choose a group, a project or both for a site. The most specific rule wins. Pins, split views and manual groups stay in place.')),
      list,button(t('Добавить правило','Add rule'),()=>{editing=true;discard=false;addRule().focus();},'plus'));
    const actions=row(save,button(t('Применить к открытым вкладкам','Apply to open tabs'),()=>{
      if(editing)return info(t('Сначала сохраните правила.','Save your rules first.'),true);
      send('arrange');
    },'grp'));
    actions.classList.add('hub-footer');
    card.append(actions);
    watchEdits(card);
    body.append(card);
  }
  function bind(key,title,section) { pages[key]=title; extra.set(key,section); }
  dialog.oncancel=e=>{e.preventDefault();close();};
  dialog.addEventListener('keydown', e => {
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && !e.getModifierState('AltGraph')
        && personal.keyboard(e.code) === 'palette') {
      e.preventDefault();
      close();
    }
  });
  function error(code) {
    const errors={empty:t('Нет доступных веб-страниц.','No eligible web pages.'),exists:t('Такая запись уже есть.','This entry already exists.'),
      changed:t('Данные изменились. Откройте раздел заново.','Data changed. Reopen this section.'),name:t('Проверьте название или адрес.','Check the name or address.'),
      limit:t('Проверьте длину полей и число записей.','Check field lengths and item counts.')};
    pending=null;body.inert=false;
    errors.save_copy=t('Выберите новое имя с расширением .md.','Choose a new file name ending in .md.');
    const hint=errors[code]||t('Не удалось прочитать или сохранить данные.','Could not read or save data.');
    if(dialog.open)info(hint,true);else ax.toast(hint);
  }
  function showWork(mode){
    if(ax.private)return;
    if(!enabled.projects)return;
    if(dialog.open)navigate('today',mode);else open('today',{work:mode});
  }
  let bench,planner,navigation=0;
  const workspace=features.lazy(['workbench.js','workbench.css','planner.js','planner.css'],()=>{
    bench=createWorkbench({ax,t,node,body,row,heading,field,desc,select,button,mark,info,change,send,run,webLink,linkRow,navigate,
      goProject(id,plan){selected=id;navigate('projects',plan);},show:showWork});
    planner=createPlanner({work:bench.task,body,button,row,heading,desc,info,field,node,mark,select,watchEdits,
      linkRow,webLink,change,render,canLeave,dirty:()=>{editing=true;discard=false;},t});
    return bench;
  },ax.toast);
  function keep(item,quote=''){
    if(!safe&&item?.url)showWork({view:'keep',item,quote});
  }
  return {open,close,bind,visit,commands,showWork,
    keep,
    notices(m){
      if(!dialog.open||page!=='today')return;
      bench.noticesChanged(m);
      if(!pending&&!editing&&board&&body.querySelector('.work-nav [aria-pressed=true][data-work=notices]'))render();
      else {
        const btn=body.querySelector('[data-work=notices]');
        if(btn){
          const n=m.items.filter(i=>i.id>m.seen).length;
          btn.textContent=t('Уведомления','Notifications')+(n?' · '+n:'');
        }
      }
    },
    safe:on=>{safe=on;},isSafe:()=>safe,current:()=>dialog.open?page:null,isOpen:()=>dialog.open, prefs:()=>prefs, context:{dirty:value=>{editing=value;discard=false;},node,button,row,heading,info,desc,field,mark,select,glyph,body,webLink,change,run,render,navigate,linkRow},
    picker,
    ready(m){
      prefs=m;
      picker();
      if(m.autosaved && board && m.revision===board.revision+1) {
        board.revision=m.revision;
        if(!editing && !pending && ['projects','today'].includes(page) && dialog.open)send('show');
      }else if(board && m.revision!==board.revision && !pending && !editing) {
        board=null;
        if(dialog.open && ['projects','rules','today'].includes(page))send('show');
      }
    },
    update(m) {
      if (!dialog.open || (extra.has(page) && !pending)) return;
      board=m.board;
      body.inert=false;
      info();
      if (pending && m.changed) {
        const fn=pending; pending=null; editing=false;fn(m);
      } else if (page==='search') suggestions();
      else if(!editing)render();
    },
    found(m){
      if(!dialog.open || page!=='search' || m.request!==request || !lookup.waiting())return;
      const enter=lookup.finish();
      matches=m.results;
      suggestions();
      // Не запускаем не показанную пользователю команду или внешний адрес.
      if(enter && document.hasFocus() && document.activeElement===input && choices[0]?.kind==='tab')choices[0].go();
    },
    arranged(m){info(t('Обновлено вкладок','Tabs updated')+' · '+m.count);},error,
  };
}

function createDiagnostic({hub,send,setOverlay,toast,incognito}){
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {node,button,row,heading,desc,glyph}=hub.context;
  const dialog=node('dialog');
  dialog.id='safeStart';
  document.body.append(dialog);
  function close(){
    if(!dialog.open)return;
    dialog.close();
    setOverlay('safe-start',false);
  }
  dialog.oncancel=e=>{e.preventDefault();close();};
  function show(recovery){
    if(dialog.open||document.querySelector('dialog[open]'))return;
    dialog.replaceChildren();
    const label=t('Безопасный режим','Safe mode');
    dialog.setAttribute('aria-label',label);
    const text=desc(t('В этом окне открыт временный профиль без ваших расширений, прокси и синхронизации. Основная сессия осталась в обычном профиле. Данные этого окна не переносятся.',
      'This window uses a temporary profile without your extensions, proxy or sync connection. Your regular session stays in its own profile. Changes here do not carry over.'));
    const test=button(t('Продолжить проверку','Continue testing'),close,'check');
    const back=button(t('В обычный профиль','Return to regular profile'),()=>send({cmd:'diagnostic'}),'arrowR','hub-btn hub-primary');
    const h=row(glyph('shield'),heading(label));dialog.append(h);
    if(recovery)dialog.append(desc(t('Два запуска подряд были прерваны. Silqo открыл это окно для диагностики.',
      'Silqo opened this window after two interrupted starts.')));
    dialog.append(text,row(test,back));
    setOverlay('safe-start',true);
    dialog.showModal();
  }
  function status({safe,recovery,interrupted}){
    if(interrupted)toast(t('Прошлый запуск был прерван. Безопасный режим доступен в палитре команд.',
      'Last session was interrupted. Safe mode is available in the command palette.'));
    if(!safe)return;
    hub.safe(true);
    document.body.classList.add('safe-session');
    const profile=document.getElementById('profileBtn');
    profile.title=t('Безопасный режим · обычный профиль','Safe mode · regular profile');
    profile.setAttribute('aria-label',profile.title);
    profile.replaceChildren(glyph('shield'));
    profile.addEventListener('click',e=>{e.preventDefault();e.stopImmediatePropagation();show(recovery);},true);
    if(!incognito)show(recovery);
  }
  return {status,isOpen:()=>dialog.open};
}
