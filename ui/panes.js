'use strict';

// Same two cuts as tabs::split::divide. The page and the separators share each edge.
function paneGeometry(ids, grid, width, height, gap = 8, minimum = true) {
  const bars = [], panes = [];
  function divide(box, axis, horizontal, fraction) {
    const key = horizontal ? 'h' : 'w', offset = horizontal ? 'y' : 'x';
    const min = minimum ? (horizontal ? 112 : 220) : 0;
    const room = Math.max(0, box[key] - gap);
    const value = Number.isFinite(fraction) ? Math.min(.9, Math.max(.1, fraction)) : .5;
    const size = room < 2 * min ? Math.round(room / 2) : Math.max(min, Math.min(room - min, Math.round(room * value)));
    bars[axis] = { ...box, [offset]:box[offset]+size, [key]:gap, horizontal, value };
    return [{ ...box, [key]:size }, { ...box, [offset]:box[offset]+size+gap, [key]:room-size }];
  }
  const stacked = !!grid.layout?.stacked;
  const [a,b] = grid.layout?.cross || [];
  const [first,second] = divide({ x:0, y:0, w:width, h:height },0,stacked,grid.ratio);
  if (ids.length === 4) [panes[0],panes[2]] = divide(first,1,!stacked,a);
  else panes[0] = first;
  if (ids.length > 2) [panes[1],panes[ids.length-1]] = divide(second,2,!stacked,b);
  else panes[1] = second;
  return { bars, cells: panes.map((p,i) => ({...p,id:ids[i]})) };
}

function paneStyle(el, box, unit='px') {
  Object.assign(el.style, { left:box.x+unit, top:box.y+unit, width:box.w+unit, height:box.h+unit });
}

function createPaneDividers({ content, state, send, redraw }) {
  const bars = [...content.querySelectorAll('.sv-bar')];
  let drag = null, frame = 0;
  function geometry(ids) {
    const box = content.getBoundingClientRect();
    const grid = state.split;
    if (!grid || grid.focus) return null;
    const {ratio, layout} = grid;
    const config = {ratio, layout:{ stacked:!!layout?.stacked, cross:[...(layout?.cross || [.5,.5])] }};
    if (drag && drag.tab === state.active) change(config,drag.axis,drag.value);
    return paneGeometry(ids,config,Math.round(box.width),Math.round(box.height));
  }
  function change(grid,axis,value) {
    if (!axis) grid.ratio = value;
    else {
      grid.layout ??= { stacked:false, cross:[.5,.5] };
      grid.layout.cross[axis-1] = value;
    }
  }
  function draw(view) {
    bars.forEach((bar,i) => {
      const b = view?.bars[i];
      bar.hidden = !b;
      if (!b) return;
      paneStyle(bar,b);
      bar.setAttribute('aria-orientation',b.horizontal?'horizontal':'vertical');
      bar.setAttribute('aria-valuenow',String(Math.round(b.value*100)));
      bar.setAttribute('aria-valuemin','10');
      bar.setAttribute('aria-valuemax','90');
      bar.tabIndex = 0;
    });
  }
  function apply(axis,value,done) {
    if (!state.split || state.split.focus) return;
    if (done) change(state.split,axis,value);
    send({cmd:'split_ratio',tab:state.active,axis,ratio:value,done});
    if (done) redraw();
  }
  bars.forEach((bar,axis) => {
    const horizontal = () => bar.getAttribute('aria-orientation') === 'horizontal';
    const limit = value => Math.min(.9,Math.max(.1,value));
    bar.addEventListener('keydown',e => {
      const keys = horizontal()?['ArrowUp','ArrowDown']:['ArrowLeft','ArrowRight'];
      if (!keys.includes(e.key) && e.key !== 'Home') return;
      e.stopPropagation();
      e.preventDefault();
      apply(axis,e.key==='Home' ? .5 : limit(Number(bar.getAttribute('aria-valuenow'))/100+(keys[0]===e.key?-.05:.05)),true);
    });
    bar.addEventListener('dblclick',()=>apply(axis,.5,true));
    bar.addEventListener('pointerdown',e => {
      if (e.button!==0 || !state.split || drag) return;
      e.preventDefault();
      bar.setPointerCapture(e.pointerId);
      bar.classList.add('drag');
      const tab=state.active, across=horizontal();
      drag={tab,axis,value:Number(bar.getAttribute('aria-valuenow'))/100};
      let changed=false;
      function move(ev) {
        if (ev.pointerId!==e.pointerId || tab!==state.active || !state.split) return;
        const c=content.getBoundingClientRect();
        const pos=across?ev.clientY-c.top:ev.clientX-c.left;
        drag.value=limit((pos-4)/Math.max(1,Math.round(across?c.height:c.width)-8));
        changed=true;
        redraw();
        if (!frame) frame=requestAnimationFrame(()=>{
          frame=0;
          if (drag && tab===state.active) apply(axis,drag.value,false);
        });
      }
      function end(ev) {
        if (ev.pointerId!==e.pointerId) return;
        bar.classList.remove('drag');
        bar.removeEventListener('pointermove',move);
        for (const name of endings) bar.removeEventListener(name,end);
        cancelAnimationFrame(frame);
        frame=0;
        const value=drag.value;
        drag=null;
        if (changed && tab===state.active) apply(axis,value,true);
        else redraw();
      }
      const endings=['pointerup','pointercancel','lostpointercapture'];
      bar.addEventListener('pointermove',move);
      for (const name of endings) bar.addEventListener(name,end);
    });
  });
  return {geometry,draw};
}

function createPaneManager({state,hub,send,regular,open}) {
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {node,button,row,heading,field,desc,render,info,body}=hub.context;
  const launch = document.getElementById('paneBtn');
  const label=t('Панели','Panes');
  let presets=[], previous='', chosen=null, pendingName='';
  const full=()=>state.split?.focus;
  const expand=()=>full()?t('Вернуть сетку','Restore grid'):t('Развернуть страницу','Expand page');
  const name=t('Имя шаблона','Layout name');
  function act(kind,data={},close=false) {
    if (!state.split) return;
    if (close) hub.close();
    send({cmd:'pane_layout',tab:state.active,action:{kind,...data}});
  }
  launch.onclick=()=>full()?act('focus'):open('panes');
  function key() { return JSON.stringify([state.active,state.split,presets]); }
  function update(values) {
    if (values) presets=values;
    launch.hidden=!state.split;
    launch.title=full()?expand():t('Панели и шаблоны','Panes and layouts');
    launch.setAttribute('aria-label',launch.title);
    launch.classList.toggle('on',!!full());
    if (hub.current()==='tabs' && body.querySelector('.pane-map') && previous!==key()) {
      chosen=null;
      render();
    }
  }
  function allowed() {
    return state.tabs.some(tab=>tab.id===state.active && !tab.ai && !tab.pinned && !tab.sleeping && profileLink(tab.url));
  }
  function next() {
    if(!allowed())return;
    hub.close();
    send({cmd:'next_pane_link',tab:state.active});
  }
  function view() {
    previous=key();
    if (allowed()) body.append(row(button(t('Следующая ссылка рядом','Next link beside this page'),next,'split'),desc(t('Или Alt + щелчок по ссылке','Or Alt-click a link'))));
    const grid=state.split;
    if (!grid) {
      body.append(heading(label),desc(t('Выделите от двух до четырёх вкладок с Ctrl и нажмите «Рядом». Для одной ссылки нажмите Alt и щёлкните по ней.',
        'Ctrl-click two to four tabs and choose Tile. To open a link beside this page, Alt-click it.')));
      return;
    }
    const ids=[grid.left,grid.right,...(grid.more || [])];
    const layout=paneGeometry(ids,grid,100,100,1,false);
    const map=node('div','pane-map');
    const activate=(first,second)=>{
      chosen=null;
      if (first!==second) act('exchange',{first,second});
    };
    const cells=[];
    let drag;
    for (const [i,cell] of layout.cells.entries()) {
      const tab=state.tabs.find(tab=>tab.id===cell.id);
      if(!tab)continue;
      const title=tab.alias || tab.title || tab.url;
      const control=button('',()=>{
        if (chosen && chosen!==cell.id) return activate(chosen,cell.id);
        chosen=chosen===cell.id?null:cell.id;
        for (const el of cells) el.setAttribute('aria-pressed',String(Number(el.dataset.pane)===chosen));
        info(chosen?t('Выберите вторую страницу','Choose the second page'):'');
      },null,'pane-cell');
      cells.push(control);
      control.dataset.pane=cell.id;
      control.classList.toggle('active',cell.id===state.active);
      control.setAttribute('aria-pressed','false');
      control.title=title;
      control.draggable=true;
      control.append(node('b','',i+1),node('span','',title));
      paneStyle(control,cell,'%');
      control.ondragstart=e=>{
        drag=cell.id;
        e.dataTransfer.effectAllowed='move';
        e.dataTransfer.setData('text/plain',String(i+1));
        control.classList.add('moving');
      };
      control.ondragover=e=>{
        if (!drag||drag===tab.id)return;
        e.preventDefault();
        control.classList.add('target');
      };
      control.ondragleave=()=>control.classList.remove('target');
      control.ondragend=()=>{
        drag=null;
        for (const el of cells) el.classList.remove('moving','target');
      };
      control.ondrop=e=>{
        e.preventDefault();
        if (drag)activate(drag,cell.id);
      };
      map.append(control);
    }
    const headingRow=row(heading(label+' · '+ids.length),
      button(expand(),()=>act('focus',{},true),'split'),
      button(t('Повернуть','Rotate'),()=>act('rotate'),'swap'));
    body.append(headingRow,map,desc(t('Перетащите страницу на соседнюю или выберите две по очереди. Потяните границы на странице, чтобы изменить размеры.',
      'Drag a page onto another or select two in turn. Drag dividers on the page to resize panes.')));
    const actions=row(button(t('Равные размеры','Equal sizes'),()=>act('reset'),'layers'),
      button(t('Разъединить','Untile'),()=>{hub.close();send({cmd:'unsplit',id:state.active});},'unsplit'));
    if (full())actions.append(button(t('Вернуться к странице','Back to page'),hub.close));
    body.append(actions);
    if (!regular())return;
    body.append(heading(t('Мои шаблоны','My layouts')),desc(t('Шаблон хранит размеры и число панелей. Адреса и заголовки остаются в текущем окне.',
      'Layouts store pane sizes and count. Page addresses and titles stay in this window.')));
    const input=field(name,pendingName,48);
    const save=()=>{
      const value=input.value.trim();
      if (!value || presets.some(p=>p.name===value) || /[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/u.test(value))
        return info(t('Укажите новое имя','Enter a new name'),true);
      pendingName='';
      act('save',{name:value});
    };
    input.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing)save();};
    input.oninput=()=>pendingName=input.value;
    if (presets.length<16) body.append(row(input,button(t('Сохранить','Save'),save,'plus')));
    else body.append(desc(t('Сохранено 16 шаблонов','16 saved layouts')));
    for (const preset of presets) {
      const use=button(preset.name+' · '+preset.count,()=>act('use',{name:preset.name},true),'split');
      use.disabled=ids.length!==preset.count;
      if(use.disabled)use.title=t('Нужно панелей','Panes needed')+' · '+preset.count;
      const forget=button(t('Убрать','Remove'),()=>{
        if(forget.dataset.confirm)return act('forget',{name:preset.name});
        forget.dataset.confirm='yes';
        forget.textContent=t('Подтвердить','Confirm');
      });
      body.append(row(use,forget));
    }
  }
  return {label,view,update,allowed,next,focus:()=>act('focus',{},true),leave(){chosen=null;pendingName='';}};
}
