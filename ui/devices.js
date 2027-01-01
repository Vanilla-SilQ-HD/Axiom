'use strict';

function createDevices({hub,send,sync,activeTab,incognito,toast}){
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {node,button,row,heading,info,desc,body,webLink,run,navigate,linkRow}=hub.context;
  const title=t('Устройства','Devices');
  const label={project:t('Проект','Project'),theme:t('Оформление','Appearance'),settings:t('Настройки','Settings'),note:t('Конфликт заметок','Note conflict')};
  const action=(op,args={})=>send({cmd:'devices',action:{op,...args}});
  const names={
    exchanged:t('Обмен завершён','Sync complete'),failed:t('Ошибка обмена','Sync failed'),
    merged:t('Проекты объединены','Projects merged'),restored:t('Состояние восстановлено','Local state restored'),
    sent:t('Вкладки отправлены','Tabs sent'),kept:t('Оставлена местная версия','Local version kept'),
    applied:t('Приняты изменения','Changes applied'),copied:t('Создана копия проекта','Project copied'),
    resolved:t('Конфликт разрешён','Conflict resolved'),withdrawn:t('Публикация данных устройства остановлена','Device sharing stopped')
  };
  const time=seconds=>new Date(seconds*1000).toLocaleString(uiLanguage==='en'?'en-US':'ru-RU');
  const isHere=()=>hub.current()==='devices';
  let section='peers',snapshot=null,picked=[],sending=false,undoing=false;
  const diffs=new Map();
  let reviewing=false;
  const work=createWorkspaceReview({context:hub.context,t,time,request:request=>action('workspace',{request}),
    close:()=>{reviewing=false;update(snapshot);refresh();}});
  const connect=()=>run(()=>sync.open());
  const peerName=p=>p?.name||p?.id?.slice(0,10)||title;
  function refresh(){if(isHere())action('show');}
  function reset(){
    reviewing=false;snapshot=null;section='peers';picked=[];sending=false;undoing=false;diffs.clear();
  }
  function show(){
    body.append(desc(t('Проверяем состояние…','Checking status…')));
    refresh();
  }
  function toggle(text,fn){
    const buttonEl=button(text,()=>{
      if(buttonEl.dataset.confirm){fn();return;}
      buttonEl.dataset.confirm='yes';
      buttonEl.textContent=t('Подтвердить','Confirm');
    });
    return buttonEl;
  }
  function navigateTo(page){
    section=page;
    navigate('devices');
  }
  function sendTabs(tabs){
    if(incognito||!tabs.length)return;
    const refs=tabs.map(({id,url})=>({id,url}));
    if(refs.length>32||new TextEncoder().encode(JSON.stringify(refs)).length>250*1024)
      return info(t('За один раз можно отправить до 32 вкладок. Выберите меньше адресов.',
        'Send up to 32 tabs at a time. Select fewer links.'),true);
    if(tabs.some(tab=>tab.ai||!profileLink(tab.url)))
      return info(t('Выберите только обычные веб-страницы.','Select regular web pages only.'),true);
    picked=refs;
    navigateTo('peers');
  }
  function inbox(peer){
    for(const message of peer.messages){
      const box=node('div','hub-rule'),link=message.link;
      box.append(heading(t('Получена вкладка','Incoming tab')+' · '+peerName(peer)),
        desc(link.title),desc(link.url),desc(time(message.sent)));
      const mark=()=>action('read',{id:message.id});
      box.append(row(button(t('Открыть','Open'),()=>{mark();run(()=>send({cmd:'new_tab',input:link.url}));},'globe'),
        button(t('Прочитано','Mark as read'),mark,'check')));
      body.append(box);
    }
  }
  function peers(v){
    const link=webLink(),tab=activeTab(),me=v.options.name||v.id?.slice(0,10);
    if(v.connected){
      body.append(row(heading(me||title),button(v.busy?t('Синхронизация…','Syncing…'):t('Обновить','Sync now'),
        ()=>send({cmd:'sync',action:{op:'run'}}),'reload')));
      body.lastChild.lastChild.disabled=v.busy;
    }
    if(!v.connected||!v.advanced){
      body.append(desc(v.connected?
        t('Чтобы обмениваться вкладками и проектами, подключитесь заново и отметьте категории в разделе «Устройства и вкладки».',
          'Reconnect and select categories under Devices and tabs to share tabs and projects.'):
        t('Подключите общую папку или личный сервер на каждом устройстве. Включите нужные категории в разделе «Устройства и вкладки».',
          'Connect a shared folder or your server on each device. Select what to share under Devices and tabs.')),
          button(t('Синхронизация Silqo','Silqo Sync'),connect,'swap','hub-btn hub-primary'));
    }else{
      if(picked.length){
        body.append(row(heading(t('Выбрано вкладок','Selected tabs')+' · '+picked.length),
          button(t('Сбросить','Clear'),()=>{picked=[];update(v);})));
        if(!v.options.receive||!v.peers.some(p=>p.receive)){
          body.append(desc(t('Включите отправку и приём вкладок на обоих устройствах.',
            'Turn on sending and receiving tabs on both devices.')));
        }
      }
      for(const peer of v.peers)inbox(peer);
      if(!v.peers.length)body.append(desc(t('Подключите ещё одно устройство с тем же ключом и нажмите «Обновить».',
        'Connect another device with the same key and choose Sync now.')));
      for(const peer of v.peers){
        const box=node('div','hub-rule');
        box.append(row(heading(peerName(peer)),desc(peer.id.slice(0,10))));
        if(peer.receive&&v.options.receive&&picked.length){
          const share=button(t('Отправить выбранные','Send selected tabs')+' · '+picked.length,()=>{
            if(sending)return;
            sending=true;share.disabled=true;
            action('send_tabs',{to:peer.id,tabs:picked});
          },'arrowR','hub-btn hub-primary');
          share.disabled=v.busy||sending;
          box.append(share);
        }else if(peer.receive&&v.options.receive){
          const share=button(t('Отправить вкладку','Send tab'),()=>{
            const expected={id:tab.id,url:link.url};
            action('send',{to:peer.id,tab:expected});share.disabled=true;
          },'arrowR','hub-btn hub-primary');
          share.disabled=v.busy||!link||tab?.ai;
          box.append(desc(link?link.title:t('Откройте веб-страницу для отправки.','Open a web page to send it.')),share);
          if(link)share.title=link.url;
        }
        work.controls(box,peer,v.busy);
        for(const c of peer.articles||[]){
          const card=node('div','device-chapter');
          const progress=Math.round(c.place.cursor.progress/100)+'%';
          const open=button(t('Продолжить чтение','Continue reading')+' · '+progress,
            ()=>run(()=>action('read_article',{peer:peer.id,token:c.token})),'library');
          open.disabled=v.busy;
          card.append(node('b','',c.caption.title),desc(c.caption.url),desc(time(c.place.updated)),open);
          box.append(card);
        }
        if(peer.tabs.length){
          const details=node('details','device-section');
          details.append(node('summary','',t('Открытые вкладки','Open tabs')+' · '+peer.tabs.length));
          const lines=node('div','device-lines');
          details.ontoggle=()=>{
            if(details.open&&!lines.childElementCount)lines.append(...peer.tabs.map(linkRow));
          };
          details.open=peer.tabs.length<=6;
          if(details.open)lines.append(...peer.tabs.map(linkRow));
          details.append(lines);box.append(details);
        }
        body.append(box);
      }
      body.append(desc(t('Получатель увидит ссылку при следующем обмене. Она доступна семь дней. Общий ключ даёт доступ ко всем данным группы.',
        'Links appear on the next sync and expire after seven days. The shared key gives access to all data in this group.')));
      const stop=toggle(t('Отозвать данные устройства','Withdraw shared device data'),()=>action('withdraw'));
      stop.disabled=v.busy;
      body.append(row(button(t('Подключение','Connection'),connect,'swap'),stop),
        desc(t('Silqo отзовёт данные устройства во включённых каналах и отключит обмен. Библиотека и местные данные сохранятся.',
          'Withdraw shared device data from enabled channels and disconnect. Your library and local data stay in place.')));
    }
    if(v.startup)body.append(button(t('Отключить подключение при запуске','Turn off connection at startup'),()=>action('stop_startup')));
  }
  function describe(target,kind){
    const card=node('div');
    if(!target){card.append(desc(t('Пока нет','None yet')));return card;}
    if(kind==='project'){
      card.append(node('b','',target.title),
        desc(t('Заметки','Notes')+' · '+target.notes),desc(t('Вкладки','Tabs')+' · '+target.tabs),
        desc(t('Закладки','Bookmarks')+' · '+target.links),desc(time(target.updated)));
    }else if(kind==='note'){
      card.append(node('b','',target.title),desc(target.text),desc(time(target.modified)));
    }else if(kind==='settings'){
      const energy={battery:t('От батареи','On battery'),always:t('Всегда','Always'),off:t('Выключена','Off')};
      card.append(desc(t('Экономия памяти','Memory saver')+' · '+(target.memory_saver?t('Да','On'):t('Нет','Off'))),
        desc(t('Экономия энергии','Energy saver')+' · '+(energy[target.energy_saver]||'—')),
        desc(t('Параметры интерфейса','Interface options')+' · '+Object.keys(target.appearance).length));
    }else{
      const names={light:t('Светлая','Light'),dark:t('Тёмная','Dark'),system:t('Системная','System')};
      card.append(desc(names[target.mode]||t('Тема','Theme')));
      if(/^#[\da-f]{6}$/i.test(target.accent)){
        const sample=node('div','sample');sample.style.backgroundColor=target.accent;card.append(sample);
      }
      if(target.myThemes)card.append(desc(target.myThemes.map(x=>x.name).join(' · ')));
    }
    return card;
  }
  function diff({token,comparison}){
    const target=diffs.get(token);
    if(!isHere()||!target?.isConnected)return;
    target.replaceChildren();
    const names=[t('Вкладки','Tabs'),t('Закладки','Bookmarks'),t('Заметки','Notes')];
    const column=(item,label)=>{
      const el=node('div');
      el.append(desc(label));
      if(!item){el.append('—');return el;}
      const before=[item.position,item.group,item.pin?t('Закреплена','Pinned'):'',item.active?t('Активна','Active'):'',
        item.panes?t('Панелей','Panes')+' · '+item.panes:''].filter(Boolean).join(' · ');
      if(before)el.append(desc(before));
      el.append(node('b','',item.name),desc(item.text+(item.more?'…':'')));
      return el;
    };
    const picks=[new Set(),new Set(),new Set()];
    const count=()=>picks.reduce((n,set)=>n+set.size,0);
    const apply=toggle(t('Добавить выбранное','Add selected'),()=>{
      const [tabs,links,notes]=picks.map(set=>[...set]);
      action('merge_rows',{token,rows:{tabs,links,notes}});
    });
    const refresh=()=>{
      apply.disabled=count()===0;
      delete apply.dataset.confirm;
      apply.textContent=t('Добавить выбранное','Add selected')+' · '+count();
    };
    refresh();
    comparison.forEach((rows,i)=>{
      if(!rows.length)return;
      const area=node('div','device-rows');
      target.append(heading(names[i]+' · '+rows.length),area);
      let index=0;
      const show=()=>{
        const end=Math.min(rows.length,index+15);
        for(;index<end;index++){
          const item=rows[index];
          const pair=node('div','device-change');
          pair.append(column(item.local,t('Здесь','Local')),column(item.remote,t('На устройстве','Remote')));
          if(Number.isSafeInteger(item.pick)){
            const take=hub.context.mark(t('Добавить','Add'),false);
            take.firstChild.onchange=e=>{
              if(e.target.checked)picks[i].add(item.pick);else picks[i].delete(item.pick);
              refresh();
            };
            pair.lastChild.append(take);
          }
          area.append(pair);
        }
        if(index<rows.length){
          const more=button(t('Ещё','Show more')+' · '+(rows.length-index),()=>{more.remove();show();});
          area.append(more);
        }
      };
      show();
    });
    if(comparison.some(rows=>rows.some(item=>Number.isSafeInteger(item.pick)))){
      target.append(desc(t('Добавьте только нужные строки. Ваши страницы и заметки сохранятся, автосохранение проекта приостановится.',
        'Add just the selected items. Your existing pages and notes stay. Project autosave will pause.')),apply);
    }
    if(!target.childElementCount)target.append(desc(t('Содержимое совпадает.','Contents match.')));
  }
  function changes(v){
    if(!v.offers.length)body.append(desc(t('Нет изменений для проверки.','No changes to review.')));
    for(const {token,details:d} of v.offers){
      const box=node('div','hub-rule');
      const from=d.peer?peerName(v.peers.find(p=>p.id===d.peer)):null;
      const note=d.kind==='note';
      const compare=node('div','device-change');
      const local=describe(d.local,d.kind),remote=describe(d.remote,d.kind);
      local.prepend(node('strong','',note?t('Первая','First'):t('Здесь','Local')),node('br'));
      remote.prepend(node('strong','',note?t('Вторая','Second'):from),node('br'));
      compare.append(local,remote);
      box.append(heading(label[d.kind]),compare);
      if(d.kind==='settings'||d.kind==='theme'){
        const more=node('details','device-section'),lines=node('div','device-lines');
        const src=d.remote.appearance||d.remote,dst=d.local.appearance||d.local;
        more.append(node('summary','',t('Изменения интерфейса','Interface changes')));
        for(const [k,val] of Object.entries(src)){
          if(JSON.stringify(dst[k])===JSON.stringify(val))continue;
          const repr=x=>x===undefined?'—':JSON.stringify(x);
          const line=node('p','');line.append(node('b','',k),node('br'),repr(dst[k])+' → '+repr(val));lines.append(line);
        }
        if(lines.childElementCount){more.append(lines);box.append(more);}
      }
      const buttons=row();
      function decision(text,choice,confirm=false){
        const fn=()=>choice==='resume'?run(()=>action('choose',{token,choice})):action('choose',{token,choice});
        const btn=confirm?toggle(text,fn):button(text,fn);btn.disabled=v.busy;buttons.append(btn);
      }
      if(note){
        box.append(desc(t('Если выбрать одну версию, другая останется в архиве заметок.','If you choose one version, the other stays in the notes archive.')));
        decision(t('Обе','Keep both'),'both');decision(t('Первую','Keep first'),'first',true);decision(t('Вторую','Keep second'),'second',true);
      }else{
        decision(t('Оставить как есть','Keep local'),'keep');
        if(d.kind==='project'){
          const details=node('details','device-section'),view=node('div','device-diff');
          details.append(node('summary','',t('Сравнить содержимое','Compare contents')),view);
          details.ontoggle=()=>{
            if(!details.open||view.childElementCount||v.busy)return;
            diffs.set(token,view);action('compare',{token});
          };
          if(!d.position_only)box.append(details);
          if(d.resume){
            const progress=Number.isFinite(d.progress)?' · '+Math.round(d.progress/100)+'%':'';
            if(d.article)box.append(desc(t('Вернуться к чтению','Resume reading')+' · '+d.article+progress));
            box.append(desc(d.position_only?t('Проекты совпадают. В новом окне откроются те же вкладки и более свежая позиция чтения.',
              'Projects match. Open these tabs in a new window at your more recent reading position.'):
              t('При продолжении проект сохранится и его вкладки откроются в новом окне.',
              'Continue to save this project and open its tabs in a new window.')));
            decision(t('Продолжить проект','Continue project'),'resume');
          }
          if(d.merge){
            box.append(desc(t('При объединении сохранятся местная раскладка и оба текста спорных заметок. Новые адреса добавятся в конец. Автосохранение приостановится.',
              'Merging keeps your layout and both versions of edited notes. New links are appended. Autosave will pause.')));
            decision(t('Объединить','Merge'),'merge',true);
          }
          if(d.local&&!d.position_only)decision(t('Как копию','Import copy'),'copy');
          if(d.local&&d.unique&&!d.position_only)box.append(desc(t('При замене сохранится отдельная копия местного проекта.','Replacing the project keeps a separate local copy.')));
        }
        if(d.unique!==false&&!d.position_only)decision(t('Принять','Apply'),'apply',true);
      }
      box.append(buttons);body.append(box);
    }
  }
  function history(v){
    const points=v.points||(v.restore?[v.restore]:[]);
    if(points.length){
      const labels={projects:t('Проекты','Projects'),bookmarks:t('Закладки','Bookmarks'),library:t('Библиотека','Library'),
        notes:t('Записи','Notes'),reading:t('Чтение','Reading'),materials:t('Материалы','Materials'),appearance:t('Настройки','Settings')};
      body.append(heading(t('Восстановление','Restore')),
        desc(t('Выберите состояние разделов до обмена. Другие разделы останутся прежними. Silqo проверит, что нет более свежих местных правок, и остановит автоматический обмен.',
          'Restore the listed sections to their state before a sync. Other sections stay as they are. Silqo checks for newer local edits and stops automatic sync.')));
      points.forEach((point,i)=>{
        const items=Object.keys(point.scope).filter(k=>point.scope[k]).map(k=>labels[k]).join(' · ');
        const undo=toggle(i===0?t('Отменить последнее изменение','Undo latest change'):t('Вернуться к точке','Restore this point'),()=>{
          undoing=true;action('undo',{token:point.token});
        });
        undo.disabled=v.busy;
        const el=node('div','hub-rule');
        el.append(row(node('strong','',items),desc(time(point.time))),undo);
        body.append(el);
      });
    }
    if(!v.history.length)body.append(desc(t('Обменов пока не было.','No sync activity yet.')));
    for(const item of v.history){
      const line=node('div','hub-rule');
      line.append(row(node('strong','',names[item.result]),desc(time(item.time))));
      if(item.peers)line.append(desc(t('Устройств','Devices')+' · '+ item.peers +'    '+t('Новых записей и правок','New or updated items')+' · '+item.changed));
      body.append(line);
    }
  }
  function update(v){
    if(!isHere())return;
    snapshot=v;diffs.clear();
    if(reviewing && v.connected)return;
    reviewing=false;
    body.inert=false;
    body.replaceChildren();
    const nav=row();nav.classList.add('device-switches');
    const choices={peers:t('Обмен','Sharing'),changes:t('Изменения','Review')+(v.offers.length?' · '+v.offers.length:''),history:t('Журнал','History')};
    for(const [k,label] of Object.entries(choices)){
      const b=button(label,()=>{section=k;body.scrollTop=0;update(snapshot);});
      b.setAttribute('aria-pressed',String(k===section));nav.append(b);
    }
    body.append(nav);
    if(v.error)body.append(desc(sync.error(v.error)));
    ({peers,changes,history})[section](v);
  }
  hub.bind('devices',title,{render:show,leave:reset,commands:()=>[
    ['windows','Передать окно на устройство','Send window to another device',()=>navigateTo('peers')],
    ['swap','Отправить вкладку на устройство','Send tab to another device',()=>navigateTo('peers')],
    ['monitor','Вкладки с других устройств','Tabs from other devices',()=>navigateTo('peers')],
    ['check','Изменения и конфликты','Review changes and conflicts',()=>navigateTo('changes')],
    ['clock','Журнал обмена','Sync history',()=>navigateTo('history')]
  ]});
  return {update,refresh,sendTabs,diff,
    preview(v){
      if(!isHere()||section!=='peers')return;
      reviewing=true;
      work.preview(v);
    },
    result({error}){
    reviewing=false;
    if(incognito)return;
    if(!isHere()){if(error)toast(sync.error(error));return;}
    const stale=undoing&&error==='changed';
    info(stale?t('В этих разделах уже есть новые правки. Данные не изменены.',
      'These sections have newer edits. Nothing was changed.'):error?sync.error(error):'',!!error);
    if(sending&&!error)picked=[];
    sending=false;undoing=false;
    refresh();
  }};
}
