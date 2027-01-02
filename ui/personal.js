'use strict';
// Набор сочетаний одинаков в оболочке и в src/ui/hotkeys.rs.
const personal = (() => {
  const keys = 'AYEFBPGMO', letters = keys + 'HLUS';
  const actions = ['tab_library', 'vertical_tabs', 'desk', 'focus_mode', 'bookmarks_bar','palette','projects','materials','calendar'];
  const requires={tab_library:'tabs',projects:'projects',calendar:'projects',materials:'tools'};
  const available=action=>!requires[action]||features.active[requires[action]];
  const labels = ['Библиотека вкладок', 'Вертикальные вкладки', 'Боковая панель', 'Режим концентрации', 'Панель закладок','Поиск и команды','Проекты','Материалы','Календарь задач'];
  const palette = ['mode','hue','tint','accent','oled','radius','gap','font','fontSize',
    'bgKind','bgColor','bgFrom','bgVia','bgTo','bgAngle','bgDim','bgNewtab','wallFit','wallX','wallY',
    'glass','glassBlur','depth','colTab','colOmni','colText','colIcons'];
  const zones = ['UTC','Europe/Moscow','Europe/Berlin','Europe/London','Europe/Istanbul','Asia/Dubai',
    'Asia/Almaty','Asia/Tbilisi','Asia/Tokyo','Asia/Shanghai','America/New_York','America/Chicago','America/Los_Angeles','Australia/Sydney'];
  const t = (ru, en) => uiLanguage === 'en' ? en : ru;
  function mapping(value) {
    if(typeof value!=='string'||![5,9].includes(value.length))return keys;
    const out=[...value];
    if(!out.every((k,i)=>k==='-'?value.length===9:letters.includes(k)&&out.indexOf(k)===i))return keys;
    for(const k of keys.slice(value.length)){
      out.push(out.includes(k)?[...'HLUSAYEFB'].find(v=>!out.includes(v)):k);
    }
    return out.join('');
  }
  let liveMap = keys;
  function label(letter) {
    const key=liveMap[keys.indexOf(letter)];
    return key && key!=='-'?'Ctrl+Shift+'+key:'';
  }
  function keyboard(code) {
    if (!/^Key[A-Z]$/.test(code) || !letters.includes(code[3])) return undefined;
    const action=actions[liveMap.indexOf(code[3])];
    return action&&available(action)?action:null;
  }
  function configure(a) {
    liveMap = mapping(a.shortcuts);
    for (const [id, letter] of [['libraryBtn','A'], ['deskBtn','E'], ['hubBtn','P'], ['focusStart','F'], ['focusExit','F']]) {
      const btn = document.getElementById(id);
      const hint = label(letter);
      btn.title = btn.getAttribute('aria-label') + (hint?' (' + hint + ')':'');
      if(hint)btn.setAttribute('aria-keyshortcuts', hint.replace('Ctrl', 'Control'));
      else btn.removeAttribute('aria-keyshortcuts');
    }
    const root = document.documentElement;
    root.style.setProperty('--wall-size', a.bgKind === 'image' && a.wallFit === 'contain' ? 'contain' : 'cover');
    const pct = v => (Number.isFinite(+v) ? Math.min(100, Math.max(0, +v)) : 50) + '%';
    root.style.setProperty('--wall-position', a.bgKind === 'image' ? pct(a.wallX) + ' ' + pct(a.wallY) : 'center');
  }

  function buildSettings(ax) {
    const $ = id => document.getElementById(id);
    const keyboardHost = $('keyEditor');
    if (!keyboardHost || keyboardHost.children.length) return;
    const make=(tag,cls='',text='')=>{
      const el=document.createElement(tag);el.className=cls;el.textContent=text;return el;
    };
    const table=make('div','card');
    const find=make('input','shortcut-search');
    find.type='search';
    find.placeholder=t('Найти команду или сочетание','Find a command or shortcut');
    find.setAttribute('aria-label',find.placeholder);
    const notice=make('small');
    notice.setAttribute('role','status');
    const undo=make('button','btn',t('Отменить','Undo'));
    undo.hidden=true;
    const status=make('div','shortcut-status');
    status.append(notice,undo);
    let previous,applied;
    const titles=labels.map(k=>uiText(k));
    const normalize=s=>s.toLowerCase().replace(/[\s+]+/g,'');
    const matches=s=>normalize(s).includes(normalize(find.value));
    const filter=()=>{
      let count=0;
      for(const row of table.children){
        const select=row.querySelector('select');
        row.hidden=!matches(row.querySelector('b').textContent+' '+select.selectedOptions[0]?.textContent);
        if(!row.hidden)count++;
      }
      const list=keyboardHost.parentElement.querySelector('.card.keys');
      for(const row of list?.children||[]){
        row.hidden=!matches(row.textContent);
        if(!row.hidden)count++;
      }
      if(list)list.hidden=![...list.children].some(el=>!el.hidden);
      table.hidden=![...table.children].some(el=>!el.hidden);
      if(!count)notice.textContent=t('Совпадений нет','No matches');
      else if(find.value)notice.textContent=t('Найдено','Matches')+' · '+count;
      else notice.textContent='';
    };
    const save=(value,text)=>{
      previous=mapping(ax.A.shortcuts);
      if(value===previous)return;
      applied=value;
      ax.setA('shortcuts',value);
      ax.saveSettings(true);
      for(const [i,s] of selectors.entries())s.value=value[i];
      filter();
      notice.textContent=text;
      undo.hidden=false;
    };
    const choose=(i,value)=>{
      const next=[...mapping(ax.A.shortcuts)];
      const j=value==='-'?-1:next.indexOf(value);
      if(j>=0)next[j]=next[i];
      next[i]=value;
      const msg=j>=0?t('Клавиши обменены','Swapped shortcuts')+' · '+titles[i]+' ↔ '+titles[j]:
        titles[i]+' · '+(value==='-'?t('Отключено','Disabled'):'Ctrl+Shift+'+value);
      save(next.join(''),msg);
    };
    const selectors=titles.map((name,i)=>{
      const line=make('div','srow'),text=make('b','',name);
      const box=make('select');
      box.dataset.shortcut=i;
      box.setAttribute('aria-label',name);
      box.add(new Option(t('Отключено','Disabled'),'-'));
      for(const c of letters)box.add(new Option('Ctrl+Shift+'+c,c));
      box.onchange=()=>choose(i,box.value);
      const reset=make('button','btn shortcut-one','↺');
      reset.title=t('Вернуть сочетание','Reset shortcut')+' · '+name;
      reset.setAttribute('aria-label',reset.title);
      reset.onclick=()=>choose(i,keys[i]);
      line.append(text,box,reset);
      if(available(actions[i]))table.append(line);
      return box;
    });
    find.oninput=filter;
    find.onkeydown=e=>{
      if(e.key==='Escape'&&find.value){e.stopPropagation();find.value='';filter();}
    };
    undo.onclick=()=>{
      if(mapping(ax.A.shortcuts)===applied){
        save(previous,t('Предыдущее назначение восстановлено','Previous shortcuts restored'));
      }else notice.textContent=t('Сочетания изменены в другом окне','Shortcuts changed in another window');
      undo.hidden=true;
    };
    keyboardHost.append(find,status,table);
    $('keyReset').onclick=()=>save(keys,t('Исходные сочетания восстановлены','Default shortcuts restored'));
    const tz = $('secondZone');
    for (const z of zones) tz.add(new Option(z.replaceAll('_',' '), z));
    $('savePalette').onclick = () => {
      const input = $('paletteName');
      const name = input.value.trim().slice(0, 40);
      if (!name) { input.focus(); return; }
      const current = themes(ax.A);
      if (current.some(p => p.name.toLocaleLowerCase() === name.toLocaleLowerCase())) {
        ax.toast(t('Выберите другое имя темы', 'Choose a different theme name')); return;
      }
      if (current.length >= 12) { ax.toast(t('Уже сохранено 12 тем', 'You already have 12 themes')); return; }
      input.value = '';
      ax.setA('myThemes', [...current, { name, values: colors(ax.A, ax.DEFAULTS) }]);
      ax.toast(t('Тема сохранена', 'Theme saved'));
    };
    $('paletteName').addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); $('savePalette').click(); }
    });
  }
  function colors(values, base) {
    const result = {};
    for (const k of palette) if (typeof values[k] === typeof base[k]) result[k] = values[k];
    return result;
  }
  function themes(a) {
    return (Array.isArray(a.myThemes) ? a.myThemes : []).slice(0, 12).filter(p => p
      && typeof p.name === 'string' && p.name.length <= 40 && p.values && typeof p.values === 'object');
  }
  function sync(ax) {
    if (!document.getElementById('keyEditor')) return;
    buildSettings(ax);
    const keysNow = mapping(ax.A.shortcuts);
    for (const el of document.querySelectorAll('[data-shortcut]')) el.value = keysNow[Number(el.dataset.shortcut)];
    for (const el of document.querySelectorAll('[data-keyhint]')) el.textContent = label(el.dataset.keyhint) || t('Без сочетания','Unassigned');
    const list = document.getElementById('savedPalettes');
    const current = themes(ax.A);
    const signature = JSON.stringify(current);
    if (signature === list.dataset.signature) return;
    list.dataset.signature = signature;
    list.replaceChildren();
    current.forEach(({name,values},i) => {
      const card = document.createElement('div');
      card.className = 'palette-card';
      const apply = document.createElement('button');
      apply.textContent = name;
      apply.title = t('Применить тему', 'Apply theme') + ' · ' + name;
      const chip = document.createElement('i');
      if (/^#[0-9a-f]{6}$/i.test(values.accent)) chip.style.backgroundColor = values.accent;
      apply.prepend(chip);
      apply.onclick = () => {
        const saved = colors(values, ax.DEFAULTS);
        if (saved.bgKind === 'image' && !(+ax.A.bgImage > 0)) saved.bgKind = 'theme';
        ax.mergeAppearance(saved);
        ax.saveSettings(true);
      };
      const remove = document.createElement('button');
      remove.className = 'ib sm';
      remove.innerHTML = icon('x');
      remove.setAttribute('aria-label', t('Убрать тему', 'Remove theme') + ' · ' + name);
      remove.onclick = () => ax.setA('myThemes', current.filter((_, n) => n !== i));
      card.append(apply, remove);
      list.append(card);
    });
  }
  return { configure, keyboard, sync, label, zones };
})();

function createHomeWidgets({ send, desk, tabs, incognito, hub, batch, orderOf }) {
  const root = document.getElementById('homeWidgets');
  let visible = false, settings = {}, stats = null, timer = null, requested = false;
  function card(key, text, count, line, action) {
    const node = document.createElement(action ? 'button' : 'div');
    node.className = 'home-widget';
    node.dataset.widget = key;
    const glyph=hub.context.glyph(({today:'clock',project:'work',article:'file',later:'clock',reading:'library',notes:'compose',zone:'globe',tasks:'cpu'})[key]);
    node.append(glyph);
    node.title=line;
    for (const [tag, value] of [['span', text], ['b', count], ['small', line]]) {
      const child = document.createElement(tag);
      child.textContent = String(value);
      node.append(child);
    }
    if (action) node.onclick = action;
    return node;
  }
  let previous='';
  function draw() {
    clearTimeout(timer);
    if (!visible || incognito) { root.hidden = true; previous=''; return; }
    if(!activity.visible())return;
    if((settings.homeArticle||settings.homeNotes||settings.homeReading)&&!requested){
      requested=true;
      send({cmd:'center', action:{op:'widgets'}});
    }
    const due=settings.homeToday&&hub.prefs().deadlines;
    const project=settings.homeProject&&hub.prefs().projects?.[0];
    const rows=settings.homeLater&&batch.rows();
    const clock=settings.homeZone||due?.length;
    if(clock)timer=setTimeout(draw,60050-Date.now()%60000);
    let count=0,sleeping=0;
    if(settings.homeResources)for(const tab of tabs()){
      if(/^https?:/.test(tab.url)){count++;if(tab.sleeping)sleeping++;}
    }
    const stamp=JSON.stringify([settings,stats,clock&&Math.floor(Date.now()/60000),due,project,
      rows?.length,rows?.[0],count,sleeping]);
    if(previous===stamp)return;
    previous=stamp;
    const out = [];
    const en = uiLanguage === 'en';
    if (settings.homeZone && personal.zones.includes(settings.homeZone)) {
      try {
        const time = new Intl.DateTimeFormat(uiLocale, { timeZone: settings.homeZone, hour: '2-digit', minute: '2-digit' }).format();
        out.push(card('zone', en ? 'World clock' : 'Мировое время', time, settings.homeZone.split('/').pop().replaceAll('_', ' ')));
      } catch { /* Нет данных о часовом поясе. */ }
    }
    if (settings.homeResources) {
      out.push(card('tasks', uiText('Вкладки'), count, (en ? 'Sleeping' : 'Спят') + ' · ' + sleeping, () => send({cmd:'center', action:{op:'tasks'}})));
    }
    if (settings.homeReading) out.push(card('reading', en ? 'Unread' : 'Не прочитано', stats?.reading ?? '—', stats?.article || uiText('Список чтения'), () => desk.reveal('reading')));
    if (settings.homeNotes) out.push(card('notes', uiText('Заметки'), stats?.notes ?? '—', stats?.pinned || uiText('Боковая панель'), () => desk.reveal('notes')));
    if(due?.length) {
      const now=Date.now(),tomorrow=new Date(now);
      tomorrow.setHours(24,0,0,0);
      const late=due.filter(at=>at*1000<now).length;
      const count=due.filter(at=>at*1000<tomorrow.getTime()).length;
      const when=new Date(due[0]*1000).toLocaleString(uiLocale,{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
      const line=late?(en?'Overdue':'Просрочено')+' · '+late:(en?'Next':'Ближайшая')+' · '+when;
      out.push(card('today',en?'Today':'Сегодня',count,line,()=>hub.showWork()));
    }
    if(project) {
      const summary=(en?'Tabs':'Вкладки')+' · '+project.tabs+'   '+(en?'Notes':'Заметки')+' · '+project.notes;
      const tile=card('project',en?'Continue project':'Продолжить проект',project.name,summary,()=>send({cmd:'work',action:{op:'resume',id:project.id}}));
      tile.title=project.name;
      tile.dataset.color=project.color;
      out.push(tile);
    }
    const recent=stats?.recent;
    if(settings.homeArticle && recent){
      const tile=card('article',en?'Resume reading':'Продолжить чтение',recent[1]||(en?'Article':'Статья'),Math.round(recent[2]/100)+'%',()=>send({cmd:'page_tool',action:{op:'open',saved:recent[0]}}));
      tile.title=recent[1];tile.style.setProperty('--reading',Math.round(recent[2]/100)+'%');
      out.push(tile);
    }
    if(rows?.length){
      out.push(card('later',en?'Snoozed':'Отложено',rows.length,rows[0].title||rows[0].url,()=>batch.open('list')));
    }
    const order=orderOf(settings.widgetOrder,['today','project','article','later','tasks','reading','notes','zone']);
    out.sort((a,b)=>order.indexOf(a.dataset.widget)-order.indexOf(b.dataset.widget));
    root.replaceChildren(...out);
    root.hidden = !out.length;
  }
  activity.watch(draw);
  function render(on, a) {
    const flags=features.active;
    visible=on&&!incognito;
    const homeArticle=flags.tools&&a.homeArticle;
    if(homeArticle!==settings.homeArticle||a.homeNotes!==settings.homeNotes||a.homeReading!==settings.homeReading||!visible){
      stats=null;
      requested=false;
    }
    settings={homeToday:flags.projects&&a.homeToday,homeArticle,homeLater:flags.tabs&&a.homeLater,
      homeProject:flags.projects&&a.homeProject,widgetOrder:a.widgetOrder,homeZone:a.homeZone,
      homeNotes:a.homeNotes,homeReading:a.homeReading,homeResources:a.homeResources};
    draw();
  }
  function refresh(){
    requested=false;
    if(visible)draw();
  }
  return { draw, render, refresh, result(m) { if (visible) { stats = m; draw(); } } };
}
