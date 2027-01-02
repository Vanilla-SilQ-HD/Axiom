'use strict';

// The same picker is used for tabs, reading highlights and unfiled screenshots.
// Each write includes the board revision and stable destination IDs.
function createWorkbench(cx) {
  const {ax,t,node,body,row,heading,field,desc,select,button,mark,info,change,send,run,webLink,linkRow,goProject,show}=cx;
  const primary='hub-btn hub-primary', state=ax.state;
  const labels={
    day:t('Сегодня','Today'), inbox:t('Входящие','Inbox'), all:t('Материалы','Materials'),
    pairs:t('Повторы','Duplicates'), notices:t('Уведомления','Notifications')
  };
  const names={
    created:t('Проект создан','Project created'), edited:t('Изменения проекта','Project edited'),
    pages:t('Сохранены вкладки','Pages saved'), board:t('Изменение на доске','Task updated'),
    branch:t('Новая ветка вкладок','Tab branch saved'), materials:t('Добавлен материал','Material linked'),
    task_pages:t('Сохранено рабочее состояние','Task workspace saved'), archived:t('Перенесено в архив','Archived'),
    returned:t('Возвращено из архива','Restored from archive'), imported:t('Импорт с устройства','Imported from device')
  };
  const when=ts=>new Date(ts*1000).toLocaleString(t('ru-RU','en-GB'),{dateStyle:'medium',timeStyle:'short'});
  const saveLabel=t('Сохранить в проект','Save to project');
  const same=(a,b)=>a.project===b.project&&(a.task||null)===(b.task||null);
  const titleOf=m=>m.image?t('Снимок','Screenshot'):m.quote?t('Цитата','Quote'):t('Ссылка','Link');
  const taskName=t('Задача','Task'), timeline=t('Хронология','Timeline');
  let mode={},board,projects=[],files=[],desks=[],events=[],notices=[],seen=0;
  const tasks=id=>board?.tasks?.[id]||[];
  const taskOf=to=>tasks(to.project).find(x=>x.id===to.task);
  const projectOf=id=>board.projects.find(x=>x.id===id);
  const active=id=>projects.some(x=>x.id===id);
  const caption=to=>[projectOf(to.project)?.name,taskOf(to)?.title].filter(Boolean).join(' / ');
  const forTarget=(m,to)=>m.destinations.some(d=>d.project===to.project&&(!to.task||same(d,to)));
  const target=(project,task)=>({project,...(task?{task}:{})});
  const attached=to=>show({view:'set',to});
  const tools=action=>run(()=>ax.send({cmd:'page_tool',action}));
  const take=(item,quote='',to)=>show({view:'keep',item,quote,to});
  function reset(value){mode=value||{};board=null;projects=files=desks=events=[];}
  function assign(m,to){show({view:'keep',id:m.id,to});}
  function more(root,list,make,size=24){
    let n=0;
    const next=button(t('Показать ещё','Show more'),append);
    function append(){
      next.remove();
      for(const entry of list.slice(n,n+size))root.append(make(entry));
      n+=size;
      if(n<list.length)root.append(next);
    }
    append();
  }
  function filters(){
    const nav=node('div','hub-filters work-nav');
    for(const [key,text] of Object.entries(labels)){
      const n=key==='inbox'?files.filter(m=>!m.destinations.length).length:
        key==='notices'?notices.filter(m=>m.id>seen).length:0;
      const b=button(text+(n?' · '+n:''),()=>show({view:key}),null,'hub-filter');
      b.dataset.work=key;
      b.setAttribute('aria-pressed',String((mode.view||'day')===key));
      nav.append(b);
    }
    body.append(nav);
  }
  function day(){
    const now=new Date(),end=new Date(now),limit=new Date(now);
    end.setHours(24,0,0,0);limit.setHours(24*8,0,0,0);
    const dayLabel=now.toLocaleDateString(t('ru-RU','en-GB'),{weekday:'long',day:'numeric',month:'long'});
    const open=projects.flatMap(p=>tasks(p.id).filter(k=>k.lane!=='done').map(k=>({p,k})));
    const dated=open.filter(x=>x.k.due).sort((a,b)=>a.k.due-b.k.due);
    const buckets=[
      [t('Просрочено','Overdue'),dated.filter(({k})=>k.due*1000<now),'late'],
      [t('До конца дня','Due today'),dated.filter(({k})=>k.due*1000>=now&&k.due*1000<end),'due'],
      [t('Ближайшие 7 дней','Coming week'),dated.filter(({k})=>k.due*1000>=end&&k.due*1000<limit),'soon'],
      [t('В работе без близкого срока','In progress without an imminent deadline'),open.filter(({k})=>k.lane==='doing'&&(!k.due||k.due*1000>=limit)),'doing']
    ];
    const top=node('div','work-lead');
    const actions=row(button(t('Календарь','Calendar'),()=>goProject(null,'calendar'),'clock'));
    if(webLink())actions.prepend(button(saveLabel,()=>take(webLink()),'plus',primary));
    top.append(row(heading(dayLabel),actions));
    const numbers=row();
    for(const [label,list,kind] of buckets.slice(0,3)){
      const group=node('div','work-stat');
      group.dataset.kind=kind;
      group.append(node('b','',list.length),node('span','',label));
      numbers.append(group);
    }
    top.append(numbers);
    body.append(top);
    for(const [label,list,kind] of buckets)if(list.length){
      body.append(heading(label));
      more(body,list,({p,k})=>{
        const to=target(p.id,k.id);
        const item=node('article','work-entry');
        const go=button(k.title,()=>goProject(p.id,{task:k.id}),'work','work-name');
        const line=row(go,button(t('Открыть задачу','Open task'),()=>attached(to),'arrowR'));
        const desk=desks.find(d=>same(d.target,to));
        if(desk)line.append(resume(desk));
        const subtitle=desc([p.name,k.due?when(k.due):'',k.checks.length?k.checks.filter(c=>c.done).length+' / '+k.checks.length:''].filter(Boolean).join(' · '));
        item.dataset.kind=kind;
        item.append(subtitle,line);
        return item;
      },8);
    }
    if(!buckets.some(([,list])=>list.length))body.append(desc(t('На ближайшую неделю сроков нет. Откройте проект, чтобы запланировать задачу.',
      'No deadlines this week. Open a project to schedule a task.')),button(t('Проекты','Projects'),()=>goProject(null),'work'));
    const recent=desks.filter(d=>active(d.target.project)&&taskOf(d.target)?.lane!=='done').sort((a,b)=>b.saved-a.saved).slice(0,5);
    if(recent.length)body.append(heading(t('Продолжить работу','Pick up where you left off')));
    for(const d of recent)body.append(row(button(caption(d.target),()=>attached(d.target),'layers','work-name'),resume(d)));
  }
  function excerpt(m){
    const card=node('article','work-entry');
    card.append(row(node('strong','',m.source.title||m.source.url),node('small','',titleOf(m)+(m.created?' · '+when(m.created):''))),
      node('small','work-path',m.source.url));
    if(m.quote)card.append(node('blockquote','work-quote',m.quote));
    return card;
  }
  function keep(){
    const found=mode.id&&files.find(m=>m.id===mode.id);
    const item=mode.item;
    const source=item&&{title:Array.from((item.title||'').replace(/\s+/g,' ')).slice(0,400).join(''),url:item.url};
    if(!found&&!source)return info(t('Материал недоступен.','Material unavailable.'),true);
    const existing=found||files.find(m=>!m.image&&m.source.url===source.url&&m.quote===(mode.quote||''));
    const m=existing||{source,quote:mode.quote||'',destinations:[]};
    body.append(heading(saveLabel),excerpt(m));
    if(m.destinations.length)body.append(desc(t('Уже добавлено','Already filed')+' · '+m.destinations.map(caption).join(', ')));
    const defaultProject=mode.to?.project||state.spaces.find(s=>s.id===state.space)?.project;
    const pick=select(t('Проект','Project'),[['',labels.inbox],...projects.map(p=>[p.id,p.name])],
      active(defaultProject)?defaultProject:existing?projects[0]?.id||'':'');
    const box=node('div','work-pick'), submit=button('',commit,'check',primary);
    const back=button(t('Назад','Back'),()=>mode.to?attached(mode.to):show({view:existing?'all':'day'}),'arrowL');
    let which;
    const dest=()=>pick.value?target(pick.value,which?.value):null;
    function sync(){
      const to=dest();
      submit.disabled=to?m.destinations.some(d=>same(d,to)):!!existing;
      submit.lastChild.textContent=submit.disabled?t('Уже сохранено','Already saved'):!to?t('Во входящие','Save to inbox'):
        to.task?t('Прикрепить к задаче','Attach to task'):saveLabel;
    }
    function selectTask(){
      which=select(taskName,[['',t('Весь проект','Project only')],...tasks(pick.value).map(k=>[k.id,k.title])],
        pick.value===mode.to?.project?mode.to.task||'':'');
      which.disabled=!pick.value;
      which.onchange=sync;
      box.replaceChildren(pick,which);
      sync();
    }
    function commit(){
      if(submit.disabled)return;
      const to=dest();
      const edit=existing?{kind:'attach',id:existing.id,to}:{kind:'collect',source,quote:m.quote,to};
      change(edit,()=>{
        if(to)attached(to);else show({view:'inbox'});
        info(t('Сохранено','Saved')+' · '+(to?caption(to):labels.inbox));
      });
    }
    pick.onchange=selectTask;
    selectTask();
    body.append(box,desc(t('Входящие хранят материалы без проекта. После привязки они останутся в общем списке.',
      'Unfiled items stay in the inbox. Once assigned, they remain in Materials.')),row(back,submit));
    if(!projects.length)body.append(button(t('Создать проект','Create a project'),()=>goProject(null),'plus'));
  }
  function entry(m){
    const card=excerpt(m),actions=row();
    if(features.active.tools&&m.image)actions.append(button(t('Посмотреть снимок','View screenshot'),()=>tools({op:'material_image',id:m.id}),'frame'));
    if(features.active.tools&&m.quote)actions.append(button(t('К фрагменту','Show passage'),()=>tools({op:'locate',material:m.id}),'search'));
    actions.append(button(t('Открыть источник','Open source'),()=>run(()=>ax.send({cmd:'new_tab',input:m.source.url})),'arrowR'),
      button(saveLabel,()=>assign(m),'work'));
    if(m.destinations.length){
      const links=row();
      for(const to of m.destinations){
        const b=button(caption(to),()=>attached(to),null,'hub-filter');
        b.disabled=!active(to.project);
        links.append(b);
      }
      card.append(links);
    }
    card.append(actions);
    return card;
  }
  function sources(view,to){
    const pool=files.filter(m=>to?forTarget(m,to):view!=='inbox'||!m.destinations.length);
    const pairs=view==='pairs';
    if(!to){
      const header=row(heading(labels[view]));
      if(webLink())header.append(button(saveLabel,()=>take(webLink()),'plus',primary));
      body.append(header);
      if(pairs)body.append(desc(t('Совпадения по полному адресу. Объединение складывает записи в группу и сохраняет все оригиналы и связи.',
        'Matches use the complete URL. Bundling keeps each original and all its links.')));
      if(view==='inbox')body.append(desc(t('Сюда попадают сохранённые без проекта ссылки, цитаты и снимки. Снимки остаются только на этом устройстве.',
        'Unfiled links, quotes and screenshots appear here. Images stay on this device.')));
    }
    if(!pool.length){body.append(desc(t('Здесь пока нет материалов.','No materials here yet.')));return;}
    const fieldText=field(t('Поиск по названию, адресу или цитате','Search title, URL or quote'),'',160);
    const list=node('div','work-list');
    const groups=new Map();
    for(const m of pool){
      const key=pairs?m.source.url:m.bundle||m.id;
      if(!groups.has(key))groups.set(key,[]);
      groups.get(key).push(m);
    }
    function repaint(){
      const term=fieldText.value.trim().toLowerCase();
      const sets=[...groups.values()].filter(ms=>(!pairs||ms.length>1)&&ms.some(m=>[m.source.title,m.source.url,m.quote].join('\n').toLowerCase().includes(term)));
      list.replaceChildren();
      if(!sets.length)list.append(desc(pairs?t('Совпадений нет','No duplicates found'):t('Ничего не найдено','No results')));
      more(list,sets,ms=>{
        if(ms.length===1)return entry(ms[0]);
        const joined=!!ms[0].bundle&&ms.every(m=>m.bundle===ms[0].bundle);
        const box=node('details','hub-saved work-group');
        box.append(node('summary','',(ms[0].source.title||ms[0].source.url)+' · '+ms.length+(joined?t(' · группа',' · bundled'):'')));
        box.ontoggle=()=>{
          if(!box.open||box.children.length>1)return;
          if(pairs)box.append(button(joined?t('Разгруппировать','Unbundle'):t('Объединить','Bundle'),()=>{
            change({kind:'bundle',ids:ms.map(m=>m.id),together:!joined},()=>{
              show({view:joined?'pairs':'all'});
              info(joined?t('Группа разделена','Bundle split'):t('Материалы объединены в группу','Materials bundled'));
            });
          },'layers',primary));
          more(box,ms,entry);
        };
        return box;
      });
    }
    fieldText.oninput=repaint;
    body.append(fieldText,list);repaint();
  }
  function history(project){
    const list=events.filter(e=>e.project===project);
    const wrap=node('details','hub-saved work-group');
    wrap.append(node('summary','',timeline+' · '+list.length));
    wrap.ontoggle=()=>{
      if(!wrap.open||wrap.children.length>1)return;
      if(!list.length)wrap.append(desc(t('Здесь появятся следующие изменения проекта.','Future changes to this project will appear here.')));
      more(wrap,list,e=>{
        const item=row(node('time','',when(e.time)),node('span','',names[e.event]||names.edited));
        const task=taskOf(e);
        if(task&&active(project))item.append(button(task.title,()=>attached(target(project,task.id)),null,'hub-filter'));
        return item;
      });
    };
    return wrap;
  }
  function resume(d){
    const n=d.pages.tabs.length;
    return button(t('Продолжить','Resume')+' · '+n,()=>run(()=>send('open_desk',{target:d.target})),'windows','hub-btn work-resume');
  }
  function desk(to){
    const saved=desks.find(d=>same(d.target,to));
    const section=node('section','work-entry');
    const title=row(heading(t('Рабочее состояние','Task workspace')));
    section.append(title);
    if(saved){
      title.append(resume(saved));
      const details=node('details','hub-saved');
      details.append(node('summary','',when(saved.saved)+' · '+t('Вкладки','Tabs')+' · '+saved.pages.tabs.length));
      for(const tab of saved.pages.tabs)details.append(linkRow(tab));
      section.append(details);
    }
    const chooser=node('details','hub-saved work-select');
    chooser.append(node('summary','',saved?t('Обновить вкладки и панели','Update tabs and panes'):t('Сохранить вкладки и панели','Save tabs and panes')));
    section.append(chooser);
    chooser.ontoggle=()=>{
      if(!chooser.open||chooser.children.length>1)return;
      const pages=state.tabs.filter(tab=>{
        if(tab.ai||!ax.inSpace(tab)||!/^https?:\/\//i.test(tab.url))return false;
        try{const u=new URL(tab.url);return !u.username&&!u.password;}catch{return false;}
      });
      if(!pages.length){chooser.append(desc(t('Откройте веб-страницу в этом пространстве.','Open a web page in this workspace.')));return;}
      chooser.append(desc(t('Выберите страницы текущего пространства. Для восстановления раскладки отметьте все её панели. Копия откроется в новом окне.',
        'Select pages from the current workspace. Include all panes to restore a layout. The copy opens in a new window.')));
      const choices=pages.map(tab=>{
        const label=mark(tab.alias||tab.title||tab.url,tab.id===state.active);
        label.append(node('small','work-path',tab.url));
        return {label,input:label.firstChild,id:tab.id,url:tab.url};
      });
      const boxes=node('div','work-list work-checks');
      boxes.append(...choices.map(x=>x.label));
      const go=button('',commit,'check',primary);
      const all=button(t('Выбрать все','Select all'),()=>{for(const x of choices)x.input.checked=true;sync();});
      const none=button(t('Снять отметки','Clear selection'),()=>{for(const x of choices)x.input.checked=false;sync();});
      const checked=()=>choices.filter(x=>x.input.checked);
      let confirm=false;
      function sync(){
        confirm=false;
        const n=checked().length;
        go.disabled=n===0||n>500;
        go.lastChild.textContent=t('Сохранить','Save')+' · '+n;
        info();
        if(n>500)info(t('Не более 500 страниц на задачу.','Up to 500 pages per task.'),true);
      }
      function commit(){
        if(saved&&!confirm){
          confirm=true;
          go.lastChild.textContent=t('Заменить копию','Replace saved copy');
          info(t('Будет заменён только этот набор вкладок.','Only this saved tab set will be replaced.'));
          return;
        }
        const tabs=checked().map(({id,url})=>({id,url}));
        change({kind:'save_desk',target:to,tabs,replace:!!saved},()=>{
          attached(to);info(t('Вкладки сохранены для задачи.','Task workspace saved.'));
        });
      }
      boxes.onchange=sync;
      sync();chooser.append(row(all,none),boxes,go);
    };
    body.append(section);
  }
  function set(){
    const to=mode.to;
    if(!active(to.project)||to.task&&!taskOf(to))return body.append(desc(t('Задача или проект недоступны.','Task or project unavailable.')));
    const back=button(to.task?t('К доске','Back to board'):t('К проекту','Back to project'),
      ()=>goProject(to.project,to.task?{task:to.task}:null),'arrowL');
    body.append(row(back,heading(caption(to))));
    if(to.task)desk(to);
    else body.append(history(to.project));
    const head=row(heading(labels.all));
    if(webLink())head.append(button(t('Добавить страницу','Add current page'),()=>take(webLink(),'',to),'plus',primary));
    const eligible=files.filter(m=>!m.destinations.some(d=>same(d,to)));
    if(eligible.length){
      const list=node('details','hub-saved work-group');
      list.append(node('summary','',t('Прикрепить из материалов','Attach existing material')+' · '+eligible.length));
      list.ontoggle=()=>{
        if(!list.open||list.children.length>1)return;
        const input=field(t('Фильтр материалов','Filter materials'),'',160),out=node('div','work-list');
        function draw(){
          const q=input.value.trim().toLowerCase();
          out.replaceChildren();
          more(out,eligible.filter(m=>[m.source.title,m.source.url,m.quote].join(' ').toLowerCase().includes(q)),m=>{
            const b=button([titleOf(m),m.source.title||m.source.url,m.quote.slice(0,90)||when(m.created)].join(' · '),
              ()=>change({kind:'attach',id:m.id,to},()=>attached(to)),'plus','work-name');
            b.title=[m.source.url,m.quote].join('\n');
            return b;
          });
        }
        input.oninput=draw;
        list.append(input,out);draw();
      };
      body.append(head,list);
    }else body.append(head);
    sources('all',to);
  }
  function alerts(){
    const texts={
      download:t('Загрузка завершена','Download completed'),download_error:t('Загрузка прервана','Download interrupted'),
      update:t('Доступно обновление Silqo','Silqo update available'),update_error:t('Не удалось проверить или загрузить обновление','Failed to check or download update'),
      sync:t('Синхронизация завершена','Sync completed'),sync_error:t('Проверьте синхронизацию','Check sync'),
      task:t('Напоминание о задаче','Task reminder'),reminder:t('Пора вернуться к вкладке','Tab reminder'),
      watch:t('На странице есть изменения','Page changed'),watch_error:t('Не удалось проверить страницу','Failed to check page'),
      material:t('Материал сохранён','Material saved'),workspace:t('Рабочее состояние сохранено','Task workspace saved'),
      import:t('Данные добавлены','Data imported')
    };
    const head=row(heading(labels.notices));
    if(notices.some(m=>m.id>seen)){
      head.append(button(t('Прочитано','Mark all as read'),()=>send('read_notices',{through:notices[0].id}),'check'));
    }
    body.append(head,desc(t('Последние 100 событий этого профиля. В журнале нет имён файлов, адресов и текстов страниц.',
      'The last 100 events for this profile. Filenames, URLs and page text stay out of this log.')));
    if(!notices.length)body.append(desc(t('Уведомлений пока нет.','No notifications yet.')));
    more(body,notices,m=>{
      const kind=m.kind.split('_')[0];
      const action={
        download:()=>run(()=>ax.hotkey('downloads')),update:()=>run(()=>ax.hotkey('settings')),
        sync:features.active.sync&&(()=>run(ax.sync)),task:()=>goProject(null,'calendar'),reminder:features.active.tabs&&(()=>cx.navigate('tabs')),
        watch:features.active.tools&&(()=>cx.navigate('tools')),material:()=>show({view:'all'}),workspace:()=>show({view:'day'})
      }[kind];
      const entry=row(node('time','',when(m.time)),node('span','',texts[m.kind]||labels.notices));
      entry.classList.add('work-alert');
      entry.classList.toggle('work-unread',m.id>seen);
      if(action)entry.append(button(t('Открыть','Open'),action,'arrowR'));
      return entry;
    });
  }
  function draw(data){
    board=data;
    projects=board.projects.filter(p=>!board.archived?.includes(p.id));
    files=board.extras?.materials||[];
    desks=board.extras?.desks||[];
    events=board.extras?.events||[];
    filters();
    switch(mode.view){
      case 'keep':return keep();
      case 'set':return set();
      case 'inbox':case 'all':case 'pairs':return sources(mode.view);
      case 'notices':return alerts();
      default:return day();
    }
  }
  function project(p,data){
    board=data;
    projects=board.projects.filter(p=>!board.archived?.includes(p.id));
    events=board.extras?.events||[];
    const n=(data.extras?.materials||[]).filter(m=>forTarget(m,target(p.id))).length;
    return row(button(labels.all+' · '+n,()=>attached(target(p.id)),'layers'),history(p.id));
  }
  function task(p,k){
    return button(t('Материалы и вкладки','Materials and tabs'),()=>attached(target(p.id,k.id)),'layers','hub-btn work-task');
  }
  function noticesChanged(data){notices=data.items||[];seen=data.seen||0;}
  return {draw,reset,task,project,take,noticesChanged};
}
