'use strict';

// Флаги передаёт Rust до выполнения скриптов окна. Старое окружение без
// настроек сохраняет все прежние возможности.
const features = (() => {
  const keys=['assistant','sync','tabs','projects','map','tools'];
  const preset=n=>Object.fromEntries(keys.map((key,i)=>[key,i<n]));
  const presets={Lite:preset(0),Standard:preset(3),Pro:preset(6)};
  const active=Object.freeze(window.silqoModules||presets.Pro);
  const equal=(a,b)=>keys.every(k=>a[k]===b[k]);
  const name=flags=>Object.keys(presets).find(p=>equal(flags,presets[p]));
  const translate=(ru,en)=>uiLanguage==='en'?en:ru;
  for(const key of keys)document.documentElement.classList.toggle('without-'+key,!active[key]);

  // Только статические имена локальных ресурсов самого интерфейса.
  const loading=new Map();
  function asset(file){
    if(loading.has(file))return loading.get(file);
    const promise=new Promise((resolve,reject)=>{
      const css=file.endsWith('.css');
      const el=document.createElement(css?'link':'script');
      if(css){el.rel='stylesheet';el.href=file;}
      else {el.async=false;el.src=file;}
      el.onload=()=>resolve();
      el.onerror=()=>{loading.delete(file);reject(new Error('Silqo UI '+file));};
      document.head.append(el);
    });
    loading.set(file,promise);
    return promise;
  }

  function lazy(files,create,toast){
    let instance, pending;
    function use(run){
      if(instance)return run(instance);
      if(!pending){
        pending=Promise.all(files.map(asset)).then(()=>{
          instance=create();
          return instance;
        }).catch(e=>{
          pending=null;
          console.error(e);
          toast(translate('Не удалось открыть инструмент. Повторите попытку.','Could not open this tool. Try again.'));
        });
      }
      pending.then(value=>{if(value)run(value);});
    }
    return {use,peek:()=>instance};
  }
  function dialog(files,create,toast){
    const {use,peek}=lazy(files,create,toast);
    return {use,peek,open:(...args)=>use(v=>v.open(...args)),isOpen:()=>!!peek()?.isOpen()};
  }
  // У внутренних страниц всегда один владелец, активная вкладка.
  // Поздний ответ загрузчика не должен перехватывать фокус после перехода.
  function internal(files,create,toast,alive){
    const {use,peek}=lazy(files,create,toast);
    let shown=false,owner;
    const run=fn=>{
      const id=owner;
      use(view=>{if(shown&&owner===id)fn(view);});
    };
    return {
      peek,use,run,
      render(on,id){
        if(!on){
          if(shown)peek()?.render(false);
          shown=false;
          // Пока вкладка просто скрыта, сохраняем прокрутку, выбор и фильтры.
          if(owner!==undefined&&!alive(owner)){
            owner=undefined;
            peek()?.release();
          }
          return;
        }
        shown=true;
        owner=id;
        run(view=>view.render(true,id));
      },
      focus:query=>run(view=>view.focus(query)),
    };
  }
  return {keys,presets,active,equal,name,translate,lazy,dialog,internal};
})();

// Некоторые сообщения о состоянии приходят до первого открытия настроек.
// Храним только последнее значение каждого типа, без загрузки экрана.
function deferredPanels(factory,toast,helperEnabled){
  const files=['tour.js','tour.css','settings.js','features.css'];
  if(features.active.assistant)files.unshift('agent.js','assistant-settings.js','helper.js');
  const state=new Map();
  let section=null, generation=0, provider=false;
  const panel=features.lazy(files,()=>{
    const view=factory();
    for(const [key,value] of state)view[key](value);
    state.clear();
    return view;
  },toast);
  const current=panel.peek,use=panel.use;
  const buffer=key=>value=>{
    if(current())current()[key](value);
    else state.set(key,value);
  };
  return {
    use,ready:()=>!!current(),
    isOpen:()=>!!current()?.isOpen(),
    currentSection:()=>current()?.currentSection()||section,
    sync:()=>current()?.sync(),
    syncModules:()=>current()?.syncModules(),
    open(id){
      if(id)section=id;
      const request=++generation;
      use(view=>{
        if(generation!==request)return;
        view.open(section);
        section=null;
      });
    },
    hide(){++generation;section=null;current()?.hide();},
    close(){++generation;section=null;current()?.close();},
    leave(done){++generation;section=null;if(current())current().leave(done);else done();},
    openOnboarding:n=>use(view=>view.openOnboarding(n)),
    bugSoon:()=>use(view=>view.bugSoon()),
    importSoon:id=>use(view=>view.importSoon(id)),
    helperPanel:(...args)=>current().helperPanel(...args),
    assistantEnabled:()=>features.active.assistant&&(current()?.assistantEnabled()??(provider&&helperEnabled())),
    agentConfig(m){
      if(!features.active.assistant)return;
      provider=!!m.config?.model;
      buffer('agentConfig')(m);
    },
    agentReply:m=>current()?.agentReply(m),
    onProxy:buffer('onProxy'),onExtensions:buffer('onExtensions'),setPower:buffer('setPower'),
    onSystem:()=>current()?.onSystem(),onImported:m=>current()?.onImported(m),
    onInstalled:m=>current()?.onInstalled(m),onWallpaper:m=>current()?.onWallpaper(m),
  };
}

// Регистрируем только названия разделов и команд. Если до загрузки файла
// пользователь закрыл диалог или перешёл дальше, оставляем его там.
function deferredDevices(ax){
  const {hub}=ax;
  const panel=features.lazy(['workspace.js','devices.js','sync.js','sync.css'],()=>{
    const errors=syncErrors();
    return createDevices({...ax,sync:{open:ax.openSync,error:code=>errors[code]||errors.network}});
  },ax.toast);
  if(!features.active.sync||ax.incognito)return panel;
  const title=features.translate('Устройства','Devices');
  const show=()=>panel.use(view=>{if(hub.current()==='devices')view.show();});
  const navigateTo=next=>{
    const from=hub.current();
    panel.use(view=>{if(from===hub.current())view.navigateTo(next);});
  };
  hub.bind('devices',title,{render:()=>show(),leave:()=>panel.peek()?.reset(),commands:()=>[
    ['windows','Передать окно на устройство','Send window to another device',()=>navigateTo('peers')],
    ['swap','Отправить вкладку на устройство','Send tab to another device',()=>navigateTo('peers')],
    ['monitor','Вкладки с других устройств','Tabs from other devices',()=>navigateTo('peers')],
    ['check','Изменения и конфликты','Review changes and conflicts',()=>navigateTo('changes')],
    ['clock','Журнал обмена','Sync history',()=>navigateTo('history')]
  ]});
  return panel;
}

function deferredTools(ax){
  const {hub,activeTab}=ax;
  const {navigate}=hub.context;
  const t=features.translate,title=t('Инструменты','Tools');
  const actions=[
    ['reader','layers','Режим чтения','Reader mode'],
    ['capture','frame','Снимок страницы','Screenshot'],
    ['full','frame','Снимок всей страницы','Full page screenshot'],
    ['edit','pen','Снимок с правками','Capture and edit'],
    ['qr','qr','QR-код страницы','Page QR code']
  ];
  const panel=features.lazy(['page-tools.js','page-tools.css','versions.js','study.js','study.css'],
    ()=>createPageTools({...ax,actions}),ax.toast);
  if(!features.active.tools||ax.private)return {peek:panel.peek,use:()=>{}};
  const visit=(page,fn)=>panel.use(view=>{if(hub.current()===page)fn(view);});
  function command(fn){
    const from=hub.current(),tab=activeTab();
    visit(from,view=>{
      const current=activeTab();
      if(tab?.id===current?.id && tab?.url===current?.url)fn(view);
    });
  }
  const tool=op=>command(v=>v.tool(op));
  hub.bind('tools',title,{render:()=>visit("tools",v=>v.tools()),leave:()=>panel.peek()?.leave(),commands:()=>[
    ...actions.map(([op,ic,ru,en])=>[ic,ru,en,()=>tool(op)]),
    ['clock','Версии и изменения страницы','Versions and changes',()=>command(v=>v.versions.open())],
    ['plus','Сохранить версию страницы','Save page version',()=>tool('version')],
    ...features.active.projects?[['tack','Закреплённые сайты на панели','Pinned websites on sidebar',()=>navigate('tools')]]:[],
    ['file','Страницы без сети','Offline pages',()=>navigate('tools')]
  ]});

  hub.bind('study',t('Материалы','Materials'),{render:context=>visit('study',v=>v.study.panel(context)),leave:()=>panel.peek()?.study.leave(),commands:()=>[
    ['compose','Цитаты, теги и комментарии','Quotes, tags and comments',()=>navigate('study')],
    ['compose','Сохранить цитату из выделения','Save quote from selection',()=>tool('select_quote')]
  ]});

  // Сопоставление только в текстовой копии. Навигация сайта не раскрывает
  // странице, какие отрывки пользователь сохранил.
  return panel;
}

// Окно WebView не всегда посылает visibilitychange при сворачивании.
// Оба источника должны разрешить обновления видимых элементов.
const activity=(()=>{
  let minimized=false, energy=false, visible=!document.hidden;
  const observers=new Set();
  function update(budget){
    const was=visible, saving=energy;
    if(budget){
      minimized=!!budget.minimized;
      energy=!!budget.energy;
    }
    visible=!minimized&&!document.hidden;
    if(was===visible&&saving===energy)return;
    document.documentElement.classList.toggle('power-saving',energy);
    document.documentElement.classList.toggle('window-hidden',!visible);
    for(const fn of observers)fn(visible,energy);
  }
  document.addEventListener('visibilitychange',()=>update());
  return {update,watch:fn=>observers.add(fn),visible:()=>visible,saving:()=>energy};
})();
