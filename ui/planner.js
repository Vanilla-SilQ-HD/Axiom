'use strict';

function createPlanner(ctx) {
  const {body, button, row, heading, desc, info, field, node, mark, select, watchEdits,
    linkRow, webLink, change, render, canLeave, dirty, t} = ctx;
  const lanes = [['todo',t('Планы','To do')],['doing',t('В работе','In progress')],['done',t('Готово','Done')]];
  const locale = t('ru-RU','en-GB');
  const label = t('Доска','Board'), dates = t('Календарь','Calendar');
  const when = ts => new Date(ts*1000).toLocaleString(locale,{dateStyle:'medium',timeStyle:'short'});
  const pad = n => String(n).padStart(2,'0');
  const key = d => [String(d.getFullYear()).padStart(4,'0'), pad(d.getMonth()+1), pad(d.getDate())].join('-');
  const dateValue = d => key(d)+'T'+pad(d.getHours())+':'+pad(d.getMinutes());
  const primary = 'hub-btn hub-primary';
  let mode, month, day, filter, drag;
  function reset(next) {
    mode = next;
    drag = day = filter = null;
    const now = new Date();
    month = new Date(now.getFullYear(),now.getMonth(),1);
  }
  function show(next) {
    if(!canLeave()) return;
    reset(next);
    render();
  }
  function opener(board,p) {
    const n = (board.tasks?.[p.id] || []).filter(t=>t.lane!=='done').length;
    return button(label+' · '+n,()=>show('board'),'layout');
  }
  const calendarButton = () => button(dates,()=>show('calendar'),'clock');
  const projectTasks = (board,p) => board.tasks?.[p.id] || [];
  function view(board,p) {
    if(mode==='calendar') {
      calendar(board,p);
      return true;
    }
    if(p && mode?.task){
      const id=mode.task;
      mode='board';
      queueMicrotask(()=>{
        const card=[...body.querySelectorAll('.planner-card')].find(e=>e.dataset.id===id);
        card?.querySelector('.planner-title')?.focus();card?.scrollIntoView({block:'center'});
      });
    }
    if(!p || mode!=='board') return false;
    const tasks = projectTasks(board,p);
    const add = button(t('Новая задача','New task'),()=>edit(p),'plus',primary);
    add.disabled = tasks.length>=192;
    body.append(row(button(p.name,()=>show(null),'arrowL'), calendarButton(), add));
    const grid = node('div','planner-board');
    grid.setAttribute('aria-label',label);
    for(const [lane,title] of lanes) {
      const col=node('section','planner-lane');
      col.dataset.lane=lane;
      const list=tasks.filter(c=>c.lane===lane);
      col.append(node('h3','',title+' · '+list.length));
      for(const [i,task] of list.entries()) {
        const el = card(p,task);
        el.draggable=true;
        el.ondragstart=e=>{
          drag=task.id;
          e.dataTransfer.effectAllowed='move';
          e.dataTransfer.setData('text/plain',task.id);
        };
        el.ondragend=()=>{drag=null;clear();};
        const choices=lanes.filter(([k])=>k!==lane).map(([k,name])=>[k,'→ '+name]);
        if(i>0)choices.push(['up',t('Выше','Move up')]);
        if(i+1<list.length)choices.push(['down',t('Ниже','Move down')]);
        const move=t('Переместить','Move');
        const control=select(move+' · '+task.title,[['',move+'…'],...choices],'');
        control.onchange=()=>{
          const to=control.value;
          control.value='';
          if(to==='up')return transfer(task.id,lane,list[i-1].id);
          if(to==='down')return transfer(task.id,lane,list[i+2]?.id);
          if(to)transfer(task.id,to);
        };
        el.append(control);
        col.append(el);
      }
      const clear=()=>grid.querySelectorAll('.drop-here').forEach(e=>e.classList.remove('drop-here'));
      const before=y=>[...col.querySelectorAll('.planner-card')].find(e=>{
        const r=e.getBoundingClientRect();
        return e.dataset.id!==drag && y<r.top+r.height/2;
      });
      col.ondragover=e=>{
        if(!drag)return;
        e.preventDefault();
        clear();
        (before(e.clientY)||col).classList.add('drop-here');
      };
      col.ondragleave=e=>{if(!col.contains(e.relatedTarget))clear();};
      col.ondrop=e=>{
        if(!drag)return;
        e.preventDefault();
        clear();
        transfer(drag,lane,before(e.clientY)?.dataset.id);
        drag=null;
      };
      grid.append(col);
    }
    body.append(grid,desc(t('Перетащите карточку или выберите «Переместить».','Drag a card or choose Move.')));
    return true;
    function transfer(task,lane,before=null) {
      change({kind:'move_task',id:p.id,task,lane,before},()=>refresh(task));
    }
  }
  function refresh(id) {
    const y=body.scrollTop;
    render();
    body.scrollTop=y;
    const el=[...body.querySelectorAll('.planner-card')].find(e=>e.dataset.id===id);
    el?.scrollIntoView({block:'nearest'});
  }
  function card(p,task,compact=false) {
    const el=node('article','planner-card');
    el.dataset.id=task.id;
    if(compact)el.append(node('small','',p.name+' · '+lanes.find(([k])=>k===task.lane)[1]));
    el.append(button(task.title,()=>edit(p,task),null,'planner-title'));
    if(task.due) {
      const due=node('time','',when(task.due));
      due.dateTime=new Date(task.due*1000).toISOString();
      due.classList.toggle('late',task.due*1000<Date.now()&&task.lane!=='done');
      el.append(due);
      if(task.remind && task.lane!=='done')
        el.append(node('small','',t('Напомнить','Reminder')+' · '+when(task.remind)));
    }
    if(!compact && task.body) el.append(node('p','',task.body));
    if(!compact && task.link) el.append(linkRow(task.link));
    if(task.checks.length) {
      el.append(node('small','',t('Выполнено','Completed')+' · '+task.checks.filter(c=>c.done).length+' / '+task.checks.length));
      if(!compact)task.checks.forEach((c,i)=>{
        const toggle=mark(c.text,c.done);
        toggle.firstChild.onchange=e=>{
          const done=e.target.checked;
          e.target.checked=c.done;
          const checks=task.checks.map((v,j)=>i===j?{...v,done}:v);
          change({kind:'task',id:p.id,task:{...task,checks}},()=>refresh(task.id));
        };
        el.append(toggle);
      });
    }
    if(!compact)el.append(ctx.work(p,task));
    return el;
  }

  function edit(p,task) {
    const form=node('form','hub-form planner-editor');
    const title=field(t('Название задачи','Task title'),task?.title,160);
    title.required=true;
    const details=field(t('Описание','Description'),task?.body,16384,'textarea');
    const lane=select(t('Статус','Status'),lanes,task?.lane||'todo');
    const list=node('div','planner-checks');
    const plus=button(t('Добавить пункт','Add checklist item'),()=>{
      addCheck().focus();
      dirty();
    },'plus');
    function addCheck(c) {
      const text=field(t('Пункт списка','Checklist item'),c?.text,240);
      const toggle=mark('',c?.done||false);
      toggle.firstChild.setAttribute('aria-label',t('Выполнено','Done'));
      const line=row(toggle,text,button(t('Убрать','Remove'),()=>{
        line.remove(); plus.disabled=false; dirty();
      },'minus'));
      list.append(line);
      plus.disabled=list.children.length>=32;
      return text;
    }
    task?.checks.forEach(addCheck);
    const due=field(t('Срок по местному времени','Due in local time'));
    due.type='datetime-local';
    due.min='1000-01-01T00:00';due.max='9999-12-31T23:59';
    const original=task?.due?dateValue(new Date(task.due*1000)):'';
    due.value=original;
    const options=[['',t('Не напоминать','No reminder')],['0',t('В срок','At due time')],
      ['600',t('За 10 минут','10 minutes before')],['3600',t('За час','1 hour before')],['86400',t('За сутки','24 hours before')]];
    const delay=task?.remind?String(task.due-task.remind):'';
    if(delay && !options.some(([k])=>k===delay))options.push([delay,delay+t(' сек. до срока',' seconds before')]);
    const reminder=select(t('Напоминание','Reminder'),options,delay);
    const link=webLink();
    const source=select(t('Источник','Source'),[
      ['none',t('Без ссылки','No link')],
      ...(task?.link?[['keep',t('Оставить ссылку','Keep link')+' · '+task.link.title]]:[]),
      ...(link?[['tab',t('Текущая вкладка','Current tab')+' · '+link.title]]:[])
    ],task?.link?'keep':'none');
    const save=button(t('Сохранить задачу','Save task'),null,'check',primary);
    save.type='submit';
    form.append(row(heading(p.name),button(t('Назад','Back'),()=>{if(canLeave())render();},'arrowL')),
      row(title,lane),details,source,list,plus,desc(due.placeholder),row(due,reminder),
      desc(t('Напоминания видны в этом профиле, пока Silqo открыт. Завершите задачу, чтобы отключить сигнал.',
        'Reminders appear in this profile while Silqo is open. Complete a task to stop its reminder.')),save);
    form.onsubmit=e=>{
      e.preventDefault();
      if(!title.value.trim())return title.focus();
      const date=new Date(due.value);
      if(due.value && (!Number.isFinite(date.getTime()) || dateValue(date)!==due.value)){
        info(t('Проверьте местное время.','Check the local date and time.'),true);
        return due.focus();
      }
      const ts=due.value===original?task?.due||null:due.value?date.getTime()/1000:null;
      if(reminder.value && (!ts || ts<=+reminder.value)){
        info(t('Для напоминания задайте срок.','Set a due date for the reminder.'),true);
        return due.focus();
      }
      const checks=[...list.children].map(r=>({text:r.querySelector('.hub-field').value.trim(),done:r.querySelector('input').checked})).filter(c=>c.text);
      const data={id:task?.id||'',title:title.value.trim(),lane:lane.value,checks,body:details.value,
        due:ts,remind:reminder.value?ts-Number(reminder.value):null,
        link:source.value==='keep'?task.link:source.value==='tab'?{url:link.url,title:link.title.replace(/\s+/g,' ').slice(0,400)}:null};
      change({kind:'task',id:p.id,task:data},()=>refresh(data.id));
    };
    watchEdits(form);
    body.replaceChildren(form);
    body.scrollTop=0;
    title.focus();
  }

  function calendar(board,p) {
    const all=board.projects.filter(proj=>!board.archived?.includes(proj.id));
    if(filter===null)filter=p?.id||'';
    const picker=select(t('Проект','Project'),[['',t('Все проекты','All projects')],...all.map(v=>[v.id,v.name])],filter);
    picker.onchange=()=>{filter=picker.value;day=null;render();};
    const items=all.filter(v=>!filter||v.id===filter)
      .flatMap(v=>projectTasks(board,v).filter(task=>task.due && task.lane!=='done').map(task=>({
        p:v, task, day:key(new Date(task.due*1000))
      }))).sort((a,b)=>a.task.due-b.task.due);
    const now=new Date(), grid=node('div','planner-month');
    const title=month.toLocaleDateString(locale,{month:'long',year:'numeric'});
    const format=d=>d.toLocaleDateString(locale,{dateStyle:'long'});
    const turn=n=>{
      month.setMonth(month.getMonth()+n);
      day=null;
      render();
    };
    const prev=button(t('Назад на месяц','Previous month'),()=>turn(-1),'arrowL');
    const next=button(t('Вперёд на месяц','Next month'),()=>turn(1),'arrowR');
    prev.disabled=month.getFullYear()<=1000 && !month.getMonth();
    next.disabled=month.getFullYear()>=9999 && month.getMonth()===11;
    body.append(row(button(p?label:t('Проекты','Projects'),()=>show(p?'board':null),'arrowL'),heading(dates),picker),
      row(prev,node('strong','',title),next));
    for(const text of t(['Пн','Вт','Ср','Чт','Пт','Сб','Вс'],['Mo','Tu','We','Th','Fr','Sa','Su']))
      grid.append(node('span','',text));
    for(let i=0;i<(month.getDay()+6)%7;i++)grid.append(node('span'));
    const counts=new Map();
    for(const e of items)counts.set(e.day,(counts.get(e.day)||0)+1);
    for(const d=new Date(month);d.getMonth()===month.getMonth();d.setDate(d.getDate()+1)){
      const k=key(d), count=counts.get(k)||0;
      const b=button(String(d.getDate()),()=>{day=day===k?null:k;render();});
      if(count)b.append(node('small','',count));
      if(k===key(now))b.setAttribute('aria-current','date');
      b.setAttribute('aria-pressed',String(day===k));
      b.setAttribute('aria-label',format(d)+' · '+count);
      grid.append(b);
    }
    const list=items.filter(e=>!day||e.day===day);
    body.append(grid,row(node('strong','',(day?format(new Date(day+'T12:00')):t('Все сроки','All due dates'))+' · '+list.length),
      button(t('Сегодня','Today'),()=>{month=new Date(now.getFullYear(),now.getMonth(),1);day=key(now);render();}),
      button(t('Все даты','All dates'),()=>{day=null;render();})));
    if(!list.length) body.append(desc(t('Нет открытых задач на эти даты.','No open tasks due on these dates.')));
    for(const e of list.slice(0,100))body.append(card(e.p,e.task,true));
    if(list.length>100)body.append(desc(t('Показаны первые 100 задач. Выберите проект или день.',
      'Showing the first 100 tasks. Pick a project or a date.')));
  }
  return {reset,view,opener,calendarButton};
}
