'use strict';

function createWorkspaceReview({context,t,time,request,close}) {
  const {node,button,row,heading,info,desc,body,run,mark,dirty}=context;
  const titles={
    outgoing:t('Передать это окно','Send this window'),incoming:t('Получено окно','Incoming window'),
    desks:t('Продолжить задачи','Resume tasks'),
    boards:t('Доски и задачи','Boards and tasks'),materials:t('Цитаты и теги','Quotes and tags'),
  };
  const labels={desk:t('Рабочее состояние','Task workspace'),quote:t('Цитата','Quote'),task:t('Задача','Task'),tags:t('Теги','Tags'),
    bookmark:t('Закладка','Bookmark'),note:t('Заметка','Note'),article:t('Статья','Article')};
  const lanes={todo:t('Планы','To do'),doing:t('В работе','In progress'),done:t('Готово','Done')};
  const primary='hub-btn hub-primary';
  function controls(box,peer,busy){
    const w=peer.workspace;
    if(!w)return;
    const actions=row();
    const add=(part,count,window)=>{
      const b=button(titles[part]+(count?' · '+count:''),()=>{
        b.disabled=true;
        request({peer:peer.id,part,window:window?.id});
      },window?'windows':part==='outgoing'?'arrowR':'layers');
      b.disabled=busy;
      if(window)box.append(row(b,desc(time(window.sent))));
      else actions.append(b);
    };
    for(const window of w.incoming)add('incoming',window.tabs,window);
    if(w.windows)add('outgoing');
    if(w.quotes||w.tags)add('materials',w.quotes+w.tags);
    if(w.boards)add('boards',w.boards);
    if(w.desks)add('desks',w.desks);
    if(actions.childElementCount)box.append(actions);
  }

  function preview(v){
    const {peer,part,window,token,rows,offset=0,total=rows.length}=v;
    body.replaceChildren();
    info();
    const back=button(t('Назад','Back'),()=>{dirty(false);close();},'arrowL');
    body.append(row(back,heading(titles[part]),desc(v.name||peer.slice(0,10))));
    const send=(approval,exit=false)=>{
      dirty(false);
      const data={peer,part,window,offset,apply:{token,...approval}};
      if(exit)run(()=>request(data));
      else {body.inert=true;request(data);}
    };
    if(part==='outgoing'||part==='incoming'){
      const outgoing=part==='outgoing';
      body.append(desc((outgoing?t('Передадим страницы, группы и расположение панелей. Пароли, cookies, приватные и служебные страницы исключены. Любой участник с общим ключом может прочитать файл.',
        'This sends pages, groups and pane layouts. Passwords, cookies, private and internal pages are excluded. Anyone with the shared key can read the file.'):
        t('Проверьте адреса перед открытием. Вкладки появятся в отдельном окне обычного профиля.',
          'Review the URLs before opening these tabs in a separate window of your regular profile.'))));
      const list=node('div','device-lines');
      for(const tab of rows){
        const line=node('div','device-window-tab');
        line.append(node('b','',[tab.active?'●':'',tab.space,tab.group,tab.name].filter(Boolean).join(' · ')),desc(tab.url));
        list.append(line);
      }
      const apply=button((outgoing?t('Отправить окно','Send window'):t('Открыть в новом окне','Open in new window'))+' · '+total,
        ()=>send({open:!outgoing},!outgoing),'windows',primary);
      const actions=row(apply);
      if(!outgoing)actions.append(button(t('Прочитано','Mark as read'),()=>send({open:false}),'check'));
      body.append(list,actions);
      body.scrollTop=0;
      return;
    }
    if(part==='desks'&&v.missing)body.append(desc(t('Сначала примите проекты и нужные задачи на доске. Пока недоступно','Accept the projects and their tasks on the board first. Currently unavailable')+' · '+v.missing));
    else if(v.missing)body.append(desc(t('Доски без местного проекта','Boards with no active local project')+' · '+v.missing+'. '+
      t('Примите проекты на вкладке «Изменения» или верните их из архива.',
        'Accept the projects in Review or restore them from the archive.')));
    if(!rows.length){
      body.append(desc(t('Доступные записи совпадают.','Available items match.')));
      return;
    }
    if(part==='desks')body.append(desc(t('Выбранные наборы заменят сохранённые вкладки соответствующих задач. Материалы добавятся к вашим. Окно откроется только по кнопке «Продолжить» в разделе «Сегодня».',
      'Selected workspaces replace saved tabs for those tasks. Materials are added to yours. Use Resume in Today to open the tabs.')));
    else body.append(desc(t('Отметьте нужные строки. Выбранные версии заменят совпадающие записи. Новые теги добавятся к вашим.',
      'Tick the rows to use. Selected versions replace matching entries. New tags are added to your own.')));
    const checks=[], picks=()=>checks.map((c,i)=>c.checked?offset+i:null).filter(i=>i!==null);
    const apply=button('',()=>{
      if(apply.dataset.confirm==='yes')send({indexes:picks()});
      else {apply.dataset.confirm='yes';apply.textContent=t('Подтвердить','Confirm');}
    },null,primary);
    const all=mark(t('Вся страница','All on this page'),false);
    const nav=[];
    const selected=()=>{
      const count=picks().length;
      dirty(count>0);
      all.firstChild.checked=count===rows.length;
      all.firstChild.indeterminate=count>0&&count<rows.length;
      apply.disabled=count===0;
      apply.dataset.confirm='';
      apply.textContent=t('Применить','Apply')+' · '+count;
      for(const b of nav)b.disabled=count>0;
    };
    all.firstChild.onchange=e=>{for(const c of checks)c.checked=e.target.checked;selected();};
    if(total>rows.length){
      const turn=(text,n)=>{
        const btn=button(text,()=>request({peer,part,offset:n}));
        nav.push(btn);
        return btn;
      };
      const edges=row(desc((offset+1)+'–'+(offset+rows.length)+' / '+total));
      if(offset>0)edges.append(turn(t('Предыдущие','Previous'),offset-v.page));
      if(offset+rows.length<total)edges.append(turn(t('Следующие','Next'),offset+v.page));
      body.append(edges);
    }
    const items=node('div','device-rows workspace-changes');
    for(const r of rows){
      const choose=mark(labels[r.type]+(r.name?' · '+r.name:''),false);
      choose.firstChild.onchange=selected;checks.push(choose.firstChild);
      const item=node('div','device-chapter');
      item.append(choose);
      if(r.type==='tags'){
        item.append(node('b','',labels[r.labels.kind]+' · '+r.labels.key),desc(r.existing.join(', ')),node('span','','+ '+r.labels.tags.join(', ')));
      }else{
        const pair=node('div','device-change');
        const pane=(data,label,index)=>{
          const el=node('div');
          el.append(desc(label));
          if(!data){el.append('—');return el;}
          if(r.type==='desk'){
            const d=data.desk||data,p=d.pages;
            el.append(node('strong','',time(d.saved)),desc(t('Вкладки','Tabs')+' · '+p.tabs.length));
            for(const [i,tab] of p.tabs.entries()){
              const label=[i===p.active?'●':'',tab.panes||(tab.split?'◫':''),tab.alias||tab.title].filter(Boolean).join(' · ');
              el.append(node('b','',label),desc(tab.url));
            }
            if(data.sources?.length){
              el.append(node('b','',t('Новые материалы','New materials')+' · '+data.sources.length));
              for(const m of data.sources){
                el.append(desc(m.source.url));
                if(m.quote)el.append(node('p','',m.quote));
              }
            }
            return el;
          }
          el.append(node('strong','',data.title));
          if(r.type==='quote'){
            el.append(desc(data.url),node('p','',data.text));
            if(data.comment)el.append(desc(data.comment));
            el.append(node('small','',time(data.updated)));
          }else{
            el.append(desc(lanes[data.lane]+' · '+(index+1)));
            if(data.body)el.append(node('p','',data.body));
            for(const check of data.checks)el.append(desc((check.done?'☑ ':'☐ ')+check.text));
            if(data.link)el.append(desc(data.link.url));
            if(data.due)el.append(desc(t('Срок','Due')+' · '+time(data.due)));
            if(data.remind)el.append(desc(t('Напоминание','Reminder')+' · '+time(data.remind)));
          }
          return el;
        };
        pair.append(pane(r.local,t('Здесь','Local'),r.old_index),pane(r.incoming,t('На устройстве','Remote'),r.index));
        item.append(pair);
        if(r.add?.length)item.append(node('b','','+ '+r.add.join(', ')));
      }
      items.append(item);
    }
    body.append(items,row(all,apply));
    body.scrollTop=0;
    selected();
  }
  return {controls,preview};
}
