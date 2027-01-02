'use strict';

function createTabBatch({state, private:incognito, send, hub, inSpace, spacesOn, layout, toast, sendTabs}) {
  const t = (ru, en) => uiLanguage === 'en' ? en : ru;
  const {node, button, row, heading, desc, info, field, select, body, mark, render, navigate} = hub.context;
  const strip = document.getElementById('tablist');
  const bar = document.getElementById('batchBar');
  const picked = new Set();
  const regular = () => !incognito && !hub.isSafe();
  const ok = tab => tab && !tab.ai && inSpace(tab) && profileLink(tab.url);
  const local = () => state.tabs.filter(ok);
  const selected = () => local().filter(tab => picked.has(tab.id));
  const current = () => local().find(tab => tab.id === state.active);
  let rows = [], pending, anchor, timer, mode, lastContext, targets = [], due = 0, hiddenUntil = 0;
  let previousBar, agenda=[], tasks=0, lastTask=0,lastTab=0;
  const dueText = () => t('Пора открыть', 'Due now') + ' · ' + due;
  const countText = n => t('Выбрано', 'Selected') + ' · ' + n;
  const title = t('Вкладки', 'Tabs');

  const enabled=features.active;
  const canMap=()=>enabled.map&&regular();
  const map=features.lazy(['tab-map.js','tab-map.css'],()=>createTabMap({state,hub,send,local,submit}),toast);
  const panes=createPaneManager({state,hub,send,regular,open});
  function refresh() {
    panes.update();
    map.peek()?.refresh();
    if(!enabled.tabs&&!enabled.projects)return;
    if (picked.size) {
      const allowed = new Set(local().map(t => t.id));
      for (const id of picked) if (!allowed.has(id)) picked.delete(id);
    }
    const show = (due || tasks) && regular() && Date.now() >= hiddenUntil;
    const key = [picked.size, show ? due : 0, show ? tasks : 0].join('/');
    if (key !== previousBar) {
      previousBar = key;
      bar.replaceChildren();
      bar.hidden = !picked.size && !show;
      if (picked.size) {
        bar.append(button(countText(picked.size), () => open(), 'layers'));
        if (picked.size >= 2 && picked.size <= 4) {
          const grid = button(t('Рядом','Tile'), () => submit('grid', {}, selected()), 'split');
          grid.classList.add('batch-extra');
          bar.append(grid);
        }
        bar.append(button(t('Снять выделение', 'Deselect'), clear, 'x'));
      }
      if (show) {
        const bell = button(dueText(), () => open('list'), 'clock');
        bell.classList.add('batch-bell');
        const hide = button(t('Позже', 'Later'), () => { hiddenUntil = Date.now() + 15 * 60 * 1000; alarm(); });
        hide.title = t('Напомнить через 15 минут', 'Remind again in 15 minutes');
        if(due)bar.append(bell);
        if(tasks){
          const openTasks=button(t('Задачи','Tasks')+' · '+tasks,
            ()=>hub.open('projects',{all:true,planner:'calendar'}),'clock');
          openTasks.classList.add('batch-bell');
          bar.append(openTasks);
        }
        bar.append(hide);
      }
      layout();
    }
    if (enabled.tabs&&(picked.size || strip.querySelector('.batch-picked'))) {
      for (const el of strip.querySelectorAll('.tab')) {
        const id=+el.dataset.id, on=picked.has(id);
        el.classList.toggle('batch-picked', on);
        const value=String(picked.size?on:id===state.active);
        if(el.getAttribute('aria-selected')!==value)el.setAttribute('aria-selected',value);
      }
    }
  }

  function clear() { picked.clear(); anchor = null; refresh(); }
  function pointer(e, id) {
    if (!enabled.tabs || e.button !== 0 || e.target.closest('.tx,.ta')) return false;
    if (!e.ctrlKey && !e.shiftKey && !e.metaKey) { if(picked.size)clear(); return false; }
    e.preventDefault();
    const ids = [...strip.querySelectorAll('.tab:not(.gx):not(.wsx):not(.out)')].map(el => +el.dataset.id);
    const valid = new Set(local().map(tab => tab.id));
    if (!valid.has(id)) { toast(t('Выбери обычную веб-страницу','Choose a regular web page')); return true; }
    if (!anchor || !ids.includes(anchor)) anchor = valid.has(state.active) && ids.includes(state.active) ? state.active : id;
    if (e.shiftKey) {
      if (!e.ctrlKey && !e.metaKey) picked.clear();
      const a = ids.indexOf(anchor), b = ids.indexOf(id);
      for (const i of ids.slice(Math.min(a,b), Math.max(a,b)+1)) if (valid.has(i)) picked.add(i);
    } else {
      if (!picked.size && anchor !== id) picked.add(anchor);
      if (picked.has(id)) picked.delete(id); else picked.add(id);
      anchor = id;
    }
    refresh();
    return true;
  }
  strip.setAttribute('aria-multiselectable','true');
  if(enabled.tabs)document.addEventListener('keydown', e => {
    if (e.key === 'Escape' && picked.size && !document.querySelector('dialog[open]')) clear();
  });

  function alarm() {
    clearTimeout(timer);
    const now = Date.now();
    due = rows.filter(r => r.when * 1000 <= now).length;
    const future = rows.find(r => r.when * 1000 > now);
    tasks = agenda.filter(r=>r.at*1000<=now).length;
    if(regular()){
      const a=tasks?agenda[tasks-1].at:0, b=due?rows[due-1].when:0;
      if(a>lastTask){lastTask=a;send({cmd:'work',action:{op:'alarm',task:true,at:a}});}
      if(b>lastTab){lastTab=b;send({cmd:'work',action:{op:'alarm',task:false,at:b}});}
    }
    const nextTask = agenda.find(r=>r.at*1000>now);
    const wake = Math.min(future?.when * 1000 || Infinity, nextTask?.at * 1000 || Infinity,
      hiddenUntil > now ? hiddenUntil : Infinity);
    if (Number.isFinite(wake)) timer = setTimeout(alarm, Math.max(50, Math.min(2147483647, wake - now + 50)));
    refresh();
  }
  function reminders(entries) {
    if (!enabled.tabs||!regular()) return;
    rows = [...entries].sort((a,b) => a.when - b.when);
    alarm();
    if (hub.current()==='tabs' && mode==='list') render();
  }
  function open(next, tab) {
    const group = selected();
    const take = tab && !picked.has(tab.id) ? [tab] : group.length ? group : [tab || current()].filter(Boolean);
    hub.open('tabs',{tabs:take, mode:next,mapTab:tab});
  }
  function switchTo(next) {
    mode = next;
    info();
    render();
  }
  function submit(op, args = {}, tabs = targets) {
    if (pending) return;
    const cmd = {cmd:'tab_batch', action:{op, ...args}, tabs:tabs.map(({id,url}) => ({id,url}))};
    if (new TextEncoder().encode(JSON.stringify(cmd)).length > 250 * 1024) return fail(t('Выбери меньше вкладок','Select fewer tabs'));
    pending = {op, size:tabs.length, open:args.open};
    send(cmd);
  }
  function fail(text) { if (hub.current()==='tabs') info(text, true); else toast(text); }
  function result({count,error}) {
    if (!pending) return;
    const {op,size,open} = pending;
    pending = null;
    if (error) {
      if (error==='exists') return fail(t('Такое название уже есть.','This name is taken.'));
      if (error==='name') return fail(t('Проверь длину и символы названия','Check the name and its length'));
      if (error==='storage' || error==='limit') return fail(t('Не удалось сохранить. Проверь место и размер списка.','Could not save. Check free space and list size.'));
      return fail(t('Проверь выбор. Добавь всю сетку, исключи закреплённые или занятые вкладки.',
        'Check the selection. Include entire tiles and exclude pinned or busy tabs.'));
    }
    if (op==='remind' && !open) return;
    clear();
    if (hub.current()==='tabs') hub.close();
    if (op==='branch') toast(t('Ветка сохранена','Branch saved')+' · '+count);
    if (op==='sleep') toast(t('Запрошено усыпление','Sleep requested') + ' · ' + count + ' / ' + size);
    if (op==='later') toast(t('Напоминание сохранено','Reminder saved'));
  }
  const go = (text, fn, ic) => button(text, fn, ic, 'hub-btn batch-primary');
  function list() {
    body.append(heading(t('Отложенные вкладки','Snoozed tabs')));
    if (!rows.length) body.append(desc(t('Пока нет напоминаний','No reminders yet')));
    for (const item of rows) {
      const due = item.when * 1000 <= Date.now();
      const box = node('div','batch-item');
      const date = new Date(item.when*1000).toLocaleString(uiLanguage==='en'?'en-GB':'ru-RU');
      box.append(node('b','',item.title || item.url),desc(item.url));
      const act = open => submit('remind',{id:item.id,url:item.url,open},[]);
      box.append(row(node('time',due?'batch-due':'',date),row(
        button(t('Готово','Done'),()=>act(false)), go(t('Открыть','Open'),()=>act(true),'globe'))));
      body.append(box);
    }
  }
  function later() {
    const date = field(t('Дата и время','Date and time'));
    date.type = 'datetime-local';
    const localDate = d => new Date(+d - d.getTimezoneOffset()*60000).toISOString().slice(0,16);
    const now = new Date();
    date.min = localDate(new Date(+now+60000));
    const set = d => {date.value = localDate(d);};
    const hour = () => set(new Date(Date.now()+3600000));
    hour();
    const tomorrow = () => { const d = new Date(); d.setDate(d.getDate()+1); d.setHours(9,0,0,0); set(d); };
    const close = mark(t('Закрыть после сохранения ссылок','Close after saving links'),false);
    body.append(heading(t('Напомнить о вкладках','Remind me about these tabs')),
      row(button(t('Через час','In an hour'),hour),button(t('Завтра в 9 утра','Tomorrow at 9 am'),tomorrow)),date,
      desc(t('По местному времени. Если браузер закрыт, напоминание появится при запуске.','Local time. If the browser is closed, you’ll see a reminder at startup.')),
      close,desc(t('Введённый на странице текст в ссылке не сохраняется.','The link does not save text entered on the page.')),
      go(t('Сохранить напоминание','Save reminder'),()=>{
        const when = Math.floor(new Date(date.value).getTime()/1000);
        if (!Number.isSafeInteger(when) || when<=Date.now()/1000 || when>Date.now()/1000+5*366*86400)
          return fail(t('Укажи время в ближайшие пять лет','Choose a future time within five years'));
        submit('later',{when,close:close.querySelector('input').checked});
      },'clock'));
  }

  function view(context) {
    if (!lastContext || (context && context !== lastContext)) {
      lastContext = context || true;
      targets = Array.isArray(context?.tabs) && context.tabs || (selected().length ? selected() : [current()].filter(Boolean));
      mode = context?.mode;
    }
    const n = targets.length;
    if(!enabled.tabs&&!(mode==='map'&&canMap()))mode='panes';
    const nav=row();
    if(enabled.tabs)nav.append(button(title,()=>switchTo(null),'layers'));
    if (enabled.tabs&&regular()) nav.append(button(t('Отложенные','Snoozed')+' · '+rows.length,()=>switchTo('list'),'clock'));
    if(canMap())nav.append(button(t('Карта вкладок','Tab map'),()=>switchTo('map'),'grp'));
    nav.append(button(panes.label,()=>switchTo('panes'),'split'));
    body.append(nav);
    if(mode==='map'&&canMap())return map.use(view=>{
      if(nav.isConnected&&mode==='map'&&hub.current()==='tabs')view.view(context?.mapTab);
    });
    map.peek()?.leave();
    if (mode==='panes') return panes.view();
    if (mode==='list' && regular()) return list();
    if (!n) {
      body.append(desc(t('Выбери веб-страницы с помощью Ctrl или Shift на панели вкладок.',
        'Ctrl-click or Shift-click web pages in the tab strip.')));
      return;
    }
    if (mode==='later' && regular()) return later();
    if (mode==='rename' || mode==='group') {
      const rename = mode==='rename';
      const text = rename ? t('Название вкладки','Tab name') : t('Название новой группы','New group name');
      const input = field(text,rename ? targets[0].alias || targets[0].title.slice(0,96) : '',rename?96:64);
      const save = () => submit(mode, {name:input.value.trim()});
      input.onkeydown = e => { if (e.key==='Enter' && !e.isComposing) save(); };
      body.append(heading(text),input,go(t('Сохранить','Save'),save));
      if (rename) body.append(button(t('Вернуть заголовок сайта','Use page title'),()=>submit('rename',{name:''})));
      input.focus(); input.select();
      return;
    }
    if (mode==='move') {
      const destination=select(t('Пространство','Space'),[['',t('Новое пространство','New space')],
        ...state.spaces.filter(s=>s.id!==state.space).map(s=>[s.id,s.name || title])],'');
      body.append(heading(t('Переместить в пространство','Move to space')),destination,
        go(t('Переместить','Move'),()=>submit('move',{space: Number(destination.value)||null})));
      return;
    }
    body.append(heading(countText(n)));
    const pane = node('div','batch-cards');
    const add = (name,ic,fn) => pane.append(button(name,fn,ic));
    if (n===1) add(t('Переименовать вкладку','Rename tab'),'pen',()=>switchTo('rename'));
    if (n>=2 && n<=4) add(t('Открыть рядом','Tile tabs') + ' · ' + n,'split',()=>submit('grid'));
    if (spacesOn()) add(t('Переместить','Move'),'layers',()=>switchTo('move'));
    add(t('В новую группу','New group'),'grp',()=>switchTo('group'));
    add(t('Усыпить фоновые','Sleep background tabs'),'moon',()=>submit('sleep'));
    if (regular()) {
      add(t('Отложить','Snooze'),'clock',()=>switchTo('later'));
      if (sendTabs) add(t('На устройство','Send to device'),'swap',()=>sendTabs(targets));
    }
    body.append(pane,desc(t('Ctrl добавляет вкладку к выбору, Shift выделяет диапазон. Видимые, занятые и защищённые вкладки остаются активными.',
      'Ctrl-click to toggle a tab, Shift-click to select a range. Visible, busy and protected tabs stay awake.')));
    const names = node('div','batch-names');
    for (const tab of targets) {
      const el = node('div','',tab.title || tab.url);
      el.title=tab.url;
      names.append(el);
    }
    body.append(names);
  }
  function commands() {
    const command = next => () => { lastContext = null; mode=next; navigate('tabs'); switchTo(next); };
    const result = enabled.tabs?[['layers','Действия с вкладками','Tab actions',command(null)]]:[];
    if(canMap())result.push(['grp','Карта вкладок','Tab map',command('map')]);
    if (enabled.tabs&&regular()) {
      result.push(['clock','Отложенные вкладки','Snoozed tabs',command('list')]);
      if (current()) result.push(['clock','Отложить вкладку','Snooze tab',command('later')]);
    }
    result.push(['split','Панели и шаблоны','Panes and layouts',command('panes')]);
    if (panes.allowed()) result.push(['split','Следующая ссылка рядом','Next link beside this page',panes.next,'Alt + Click']);
    if (state.split) result.push(state.split.focus?['split','Вернуть сетку','Restore grid',panes.focus]:
      ['split','Развернуть страницу','Expand page',panes.focus]);
    if (enabled.tabs&&current()) result.push(['edit','Переименовать вкладку','Rename tab',()=>{clear();command('rename')();}]);
    return result;
  }
  hub.bind('tabs', title, {render:view,commands,leave:()=>{map.peek()?.leave();panes.leave();lastContext=null;targets=[];}});
  function setAgenda(entries) {
    if(!enabled.projects||!regular())return;
    agenda=entries||[];
    alarm();
  }
  return {open,map,panes,pointer,refresh,reminders,result,selected,rows:()=>rows,setAgenda};
}
