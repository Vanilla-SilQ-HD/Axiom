'use strict';

// Настройки меняются только по кнопке «Применить». Закрытие возвращает
// пользователя к той же странице и не затирает изменения другого окна.
function createStudio({hub,read,save,defaults,orderOf,setOverlay,advanced}) {
  const {node,button,row,heading,desc,glyph,select}=hub.context;
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const dialog=node('dialog'), nav=node('div','studio-nav'), content=node('div','studio-content');
  const label=t('Оформление Silqo','Customise Silqo');
  const pages={home:t('Главная','Home'),panel:t('Панель','Toolbar'),themes:t('Темы','Themes')};
  const widgets={
    today:['clock',t('Сегодня','Today'),'homeToday'],
    project:['work',t('Продолжить проект','Continue project'),'homeProject'],
    article:['file',t('Продолжить чтение','Resume reading'),'homeArticle'],
    later:['clock',t('Отложенные вкладки','Snoozed tabs'),'homeLater'],
    tasks:['cpu',t('Вкладки и память','Tabs and memory'),'homeResources'],
    reading:['library',t('Прочитать позже','Read later'),'homeReading'],
    notes:['compose',t('Заметки','Notes'),'homeNotes'],
    zone:['globe',t('Мировое время','World clock')],
  };
  const sections={
    nav:['back',t('Навигация','Navigation'),'showNav'],tabs:['layout',t('Вкладки','Tabs')],
    omni:['search',t('Адрес','Address')],acts:['chevrons',t('Кнопки','Actions')]
  };
  const actions={
    dl:['download',t('Загрузки','Downloads')],ext:['puzzle',t('Расширения','Extensions')],net:['net',t('Прокси','Proxy'),'showNetBtn'],
    ai:['sparkles',t('Помощник','Assistant'),'showAiBtn'],tasks:['cpu',t('Диспетчер задач','Task manager'),'showTasks'],
    history:['clock',t('История','History'),'showHistory'],sync:['swap',t('Синхронизация','Sync'),'showSync'],
    palette:['command',t('Команды','Commands')],desk:['layers',t('Боковая панель','Side panel'),'showDesk'],
    library:['library',t('Библиотека','Library'),'showLibrary'],profiles:['profile',t('Профили','Profiles')],set:['sliders',t('Настройки','Settings')]
  };
  const enabled=features.active;
  const requires={today:'projects',project:'projects',later:'tabs',article:'tools',ai:'assistant',library:'tabs',sync:'sync'};
  const available=id=>!requires[id]||enabled[requires[id]];
  const gallery=[
    [t('Полярная ночь','Polar night'),'dark',260,'#90cbff','#101c39','#23335a','#285d72'],
    [t('Сиреневый сад','Lilac garden'),'light',307,'#7244bd','#eadfff','#fff5fd','#f1e2fb'],
    [t('Лагуна','Lagoon'),'dark',182,'#6edccc','#0c2628','#10384a','#224645'],
    [t('Солнечное утро','Morning sun'),'light',70,'#a54517','#ffe6cc','#fff7dc','#ffd6bb'],
    [t('Фиалка','Violet'),'dark',299,'#c7a6ff','#211934','#392451','#272442'],
    [t('Северный лёд','Glacier'),'light',220,'#0e647e','#d1ecef','#eff8ff','#e1e9fa'],
    [t('Сумерки','Twilight'),'dark',358,'#ffa69a','#251c29','#482c3d','#30344c'],
    [t('Зелёный чай','Green tea'),'light',134,'#3b7048','#dbead7','#fbf9ed','#ddeedb'],
  ];
  let page,patch,preview;
  const current=k=>Object.hasOwn(patch,k)?patch[k]:read()[k];
  const apply=(k,v)=>{patch[k]=v;};
  dialog.id='studio';
  dialog.setAttribute('aria-label',label);
  const close=()=>{dialog.close();setOverlay('studio',false);content.replaceChildren();patch={};};
  const cancel=button(t('Отмена','Cancel'),close);
  const done=button(t('Применить','Apply'),()=>{const changes=patch;close();save(changes);},'check','studio-save');
  const reset=button(t('Сбросить раздел','Reset section'),()=>{
    const fields=page==='home'?['homeClock','homeDate','homeSearch','homeTiles','homeLinks','homeZone','widgetOrder',...Object.values(widgets).map(w=>w[2])] :
      page==='panel'?['controlSize','compactChrome','barOrder','actsOrder',...Object.values({...sections,...actions}).map(w=>w[2])]:Object.keys(theme(gallery[0]));
    for(const key of fields.filter(Boolean))apply(key,defaults[key]);
    render();
  },'undo');
  const brand=node('span','studio-title',label);
  const head=row(brand,nav);
  const foot=row(reset,row(cancel,done));
  dialog.append(head,content,foot);
  document.body.append(dialog);
  dialog.oncancel=e=>{e.preventDefault();close();};
  function show(next='home'){
    if(dialog.open||document.querySelector('dialog[open]'))return;
    patch={};page=next;
    setOverlay('studio',true);
    render();
    dialog.showModal();
  }
  function toggle(key,text){
    const option=node('label','studio-toggle'), check=node('input');
    check.type='checkbox';check.checked=!!current(key);check.dataset.flag=key;
    check.onchange=()=>{apply(key,check.checked);preview?.();};
    option.append(check,text);
    return option;
  }
  function reorder(key,names) {
    const list=node('div','studio-sort');
    list.dataset.sort=key;
    const fullOrder=()=>orderOf(current(key),Object.keys(names));
    const order=()=>fullOrder().filter(available);
    function move(id,to){
      const ids=order(),i=ids.indexOf(id);
      if(to<0||to>=ids.length||to===i)return;
      ids.splice(i,1);ids.splice(to,0,id);
      let next=0;
      apply(key,fullOrder().map(id=>available(id)?ids[next++]:id));
      const children=[...list.children];
      list.insertBefore(children[i],children[i<to?to+1:to]||null);
      preview?.();
    }
    for (const id of order()){
      const [ic,name,flag]=names[id];
      const item=node('div','studio-unit'),handle=button(name,null,ic,'studio-handle');
      handle.title=t('Перетащите или используйте стрелки','Drag or use arrow keys');
      handle.dataset.move=id;
      handle.onkeydown=e=>{
        const step={ArrowLeft:-1,ArrowRight:1,ArrowUp:-1,ArrowDown:1}[e.key];
        if(!step)return;
        e.preventDefault();move(id,order().indexOf(id)+step);handle.focus();
      };
      handle.onpointerdown=e=>{
        if(e.button!==0)return;
        handle.setPointerCapture(e.pointerId);
        item.classList.add('studio-grab');
        handle.onpointermove=ev=>{
          const el=document.elementFromPoint(ev.clientX,ev.clientY)?.closest('.studio-unit');
          if(el && el!==item && el.parentNode===list){
            const to=[...list.children].indexOf(el);
            move(id,to);
            if(handle.isConnected && ev.buttons)handle.setPointerCapture(e.pointerId);
          }
        };
        const release=()=>{item.classList.remove('studio-grab');handle.onpointermove=null;};
        handle.onpointerup=handle.onpointercancel=release;
      };
      item.append(handle);
      if(flag){
        const knob=toggle(flag,'');
        knob.firstChild.setAttribute('aria-label',name);
        item.append(knob);
      }
      list.append(item);
    }
    return list;
  }
  const tip=()=>desc(t('Перетащите за название или используйте стрелки. Флажок меняет видимость.',
    'Drag a label or use the arrow keys to reorder. Tick a box to show an item.'));
  function home(){
    const choices=node('div','studio-options');
    for(const [key,name] of [['homeClock',t('Часы','Clock')],['homeDate',t('Дата','Date')],['homeSearch',t('Поиск','Search')],['homeTiles',t('Сайты','Sites')],['homeLinks',t('Быстрые ссылки','Quick links')]])choices.append(toggle(key,name));
    const zones=select(widgets.zone[1],[['',t('Без дополнительных часов','No extra clock')],...personal.zones.map(z=>[z,z.replaceAll('_',' ')])],current('homeZone'));
    zones.onchange=()=>apply('homeZone',zones.value);
    content.append(choices,heading(t('Виджеты','Widgets')),tip(),reorder('widgetOrder',widgets),
      desc(t('Проект, отложенные вкладки и статья видны, когда есть что открыть.','Project, snoozed tabs and reading cards appear when content is available.')),row(node('span','',widgets.zone[1]),zones),
      button(t('Все настройки главной','All home settings'),()=>{close();advanced();},'sliders'));
  }
  function panel(){
    const sample=node('div','studio-sample');
    const size=t('Размер элементов','Control size');
    const sizes=Array.from({length:9},(_,i)=>85+i*5).map(v=>[String(v),v+'%']);
    const scale=select(size,sizes,String(current('controlSize')));
    scale.onchange=()=>{apply('controlSize',+scale.value);preview();};
    preview=()=>{
      sample.style.setProperty('--sample-scale',Number(scale.value)/100 || 1);
      sample.classList.toggle('tight',!!current('compactChrome'));
      const icons=orderOf(current('actsOrder'),Object.keys(actions)).filter(available).filter(id=>!actions[id][2]||current(actions[id][2]));
      sample.replaceChildren(...icons.map(id=>{const el=glyph(actions[id][0]);el.title=actions[id][1];return el;}));
    };
    preview();
    content.append(row(heading(t('Размер интерфейса','Interface size')),toggle('compactChrome',t('Компактный режим','Compact mode'))),
      row(node('span','',size),scale), sample,tip(),reorder('barOrder',sections),heading(t('Порядок кнопок','Button order')),reorder('actsOrder',actions));
  }

  function theme([,mode,hue,accent,bgFrom,bgVia,bgTo]){
    return {preset:'custom',mode,hue,accent,tint:.026,oled:false,bgFrom,bgVia,bgTo,bgAngle:126,bgKind:'gradient',bgNewtab:true,
      glass:.42,bgDim:.16,radius:12,colTab:'',colOmni:'',colText:'',colIcons:''};
  }
  function themes(){
    const grid=node('div','studio-gallery');
    for (const [i,p] of gallery.entries()){
      const card=button('',()=>{
        Object.assign(patch,theme(p));
        for(const other of grid.children)other.setAttribute('aria-pressed',String(card===other));
      },null,'studio-theme');
      const [name,mode,,accent,from,via,to]=p;
      card.dataset.theme=i;
      const frame=node('span','studio-art');
      frame.dataset.shade=mode;
      const pane=node('span','studio-pane');
      pane.style.background=`linear-gradient(126deg,${from},${via},${to})`;
      pane.style.setProperty('--swatch',accent);
      pane.append(node('b','', '10:24'),node('i'),node('i'));
      frame.append(pane);
      card.append(frame,row(node('b','',name),node('span','studio-swatch')));
      card.style.setProperty('--swatch',accent);
      card.setAttribute('aria-pressed',String(current('bgKind')==='gradient'&&current('bgFrom')===from && current('bgTo')===to));
      grid.append(card);
    }
    content.append(heading(t('Галерея тем','Theme gallery')),grid,
      desc(t('Меняются фон, акцент и цвета панели. Сохранённые темы остаются в настройках.','Changes the wallpaper, accent and toolbar colours. Saved themes remain in Settings.')));
  }
  function render(){
    content.replaceChildren();nav.replaceChildren();preview=null;
    for(const [key,text] of Object.entries(pages)){
      const opt=button(text,()=>{page=key;render();});
      opt.dataset.studio=key;opt.setAttribute('aria-pressed',String(key===page));nav.append(opt);
    }
    ({home,panel,themes})[page]();
    content.scrollTop=0;
  }
  return {open:show,isOpen:()=>dialog.open};
}
