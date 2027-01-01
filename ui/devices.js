'use strict';

function createDevices({hub,send,sync,activeTab,incognito}){
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {node,button,row,heading,info,desc,body,webLink,run,navigate,linkRow}=hub.context;
  const title=t('Устройства','Devices');
  const label={project:t('Проект','Project'),theme:t('Оформление','Appearance'),settings:t('Настройки','Settings'),note:t('Конфликт заметок','Note conflict')};
  const action=(op,args={})=>send({cmd:'devices',action:{op,...args}});
  const names={
    exchanged:t('Обмен завершён','Sync complete'),failed:t('Ошибка обмена','Sync failed'),
    sent:t('Вкладка отправлена','Tab sent'),kept:t('Оставлена местная версия','Local version kept'),
    applied:t('Приняты изменения','Changes applied'),copied:t('Создана копия проекта','Project copied'),
    resolved:t('Конфликт разрешён','Conflict resolved'),withdrawn:t('Публикация данных устройства остановлена','Device sharing stopped')
  };
  const time=seconds=>new Date(seconds*1000).toLocaleString(uiLanguage==='en'?'en-US':'ru-RU');
  const isHere=()=>hub.current()==='devices';
  let section='peers',snapshot=null;
  const connect=()=>run(()=>sync.open());
  const peerName=p=>p?.name||p?.id?.slice(0,10)||title;
  function refresh(){if(isHere())action('show');}
  function reset(){
    snapshot=null;section='peers';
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
      for(const peer of v.peers)inbox(peer);
      if(!v.peers.length)body.append(desc(t('Подключите ещё одно устройство с тем же ключом и нажмите «Обновить».',
        'Connect another device with the same key and choose Sync now.')));
      for(const peer of v.peers){
        const box=node('div','hub-rule');
        box.append(row(heading(peerName(peer)),desc(peer.id.slice(0,10))));
        if(peer.receive&&v.options.receive){
          const share=button(t('Отправить вкладку','Send tab'),()=>{
            const expected={id:tab.id,url:link.url};
            action('send',{to:peer.id,tab:expected});share.disabled=true;
          },'arrowR','hub-btn hub-primary');
          share.disabled=v.busy||!link||tab?.ai;
          box.append(desc(link?link.title:t('Откройте веб-страницу для отправки.','Open a web page to send it.')),share);
          if(link)share.title=link.url;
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
        desc(t('Отзыв заменяет снимок Sync 2.0 пустым и отключает обмен. Библиотека, уже принятые данные и местные проекты сохранятся.',
          'Withdrawing replaces the Sync 2.0 snapshot with an empty one and disconnects. The library, imported data and local projects are kept.')));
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
        const fn=()=>action('choose',{token,choice});
        const btn=confirm?toggle(text,fn):button(text,fn);btn.disabled=v.busy;buttons.append(btn);
      }
      if(note){
        box.append(desc(t('Если выбрать одну версию, другая останется в архиве заметок.','If you choose one version, the other stays in the notes archive.')));
        decision(t('Обе','Keep both'),'both');decision(t('Первую','Keep first'),'first',true);decision(t('Вторую','Keep second'),'second',true);
      }else{
        decision(t('Оставить как есть','Keep local'),'keep');
        if(d.kind==='project'){
          if(d.local)decision(t('Как копию','Import copy'),'copy');
          if(d.local&&d.unique)box.append(desc(t('При замене сохранится отдельная копия местного проекта.','Replacing the project keeps a separate local copy.')));
        }
        if(d.unique!==false)decision(t('Принять','Apply'),'apply',true);
      }
      box.append(buttons);body.append(box);
    }
  }
  function history(v){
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
    snapshot=v;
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
    ['swap','Отправить вкладку на устройство','Send tab to another device',()=>navigateTo('peers')],
    ['monitor','Вкладки с других устройств','Tabs from other devices',()=>navigateTo('peers')],
    ['check','Изменения и конфликты','Review changes and conflicts',()=>navigateTo('changes')],
    ['clock','Журнал обмена','Sync history',()=>navigateTo('history')]
  ]});
  return {update,refresh,result({error}){
    if(incognito||!isHere())return;
    info(error?sync.error(error):'',!!error);
    if(!error)refresh();
  }};
}
