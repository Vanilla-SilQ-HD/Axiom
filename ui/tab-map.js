'use strict';

// Iterative traversal bounds the call stack even for a long chain of links.
// Missing parents (closed, moved or excluded pages) become new roots.
function tabForest(tabs,folded=new Set()) {
  const nodes=new Map(tabs.map(tab=>[tab.id,{tab,children:[],size:1}]));
  const roots=[];
  for(const item of nodes.values()){
    const parent=nodes.get(item.tab.parent);
    if(!parent||parent===item)roots.push(item);
    else parent.children.push(item);
  }
  const order=[],seen=new Set(),rows=[];
  function walk(root){
    const stack=[{item:root,level:0,parent:null,visible:true}];
    while(stack.length){
      const {item,level,parent,visible}=stack.pop();
      if(seen.has(item))continue;
      seen.add(item);
      item.parent=parent;
      item.level=level;
      item.start=order.length;
      order.push(item);
      if(visible){item.row=rows.length;rows.push(item);}
      const show=visible&&!folded.has(item.tab.id);
      for(let i=item.children.length-1;i>=0;i--)
        stack.push({item:item.children[i],level:level+1,parent:item,visible:show});
    }
  }
  for(const node of roots)walk(node);
  for(const item of nodes.values())if(!seen.has(item))walk(item);
  for(let i=order.length-1;i>=0;i--){
    const item=order[i];
    if(item.parent)item.parent.size+=item.size;
  }
  return {nodes,rows,branch:id=>{
    const item=nodes.get(id);
    return item?order.slice(item.start,item.start+item.size).map(v=>v.tab):[];
  }};
}

function createTabMap({state,hub,send,local,submit}){
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {node,button,row,heading,info,field,select,desc,body,run}=hub.context;
  const label=t('Карта вкладок','Tab map');
  let saved=null,frame=0,zoom=1,selected,signature='',update;
  const folded=new Set();
  function leave(){
    cancelAnimationFrame(frame);frame=0;
    saved=null;update=null;signature='';
  }
  function branches({rows}){
    if(!saved?.isConnected)return;
    saved.replaceChildren(node('summary','',t('Ветки в библиотеке','Branches in library')+' · '+rows.length));
    for(const s of rows){
      const choice=button(s.name+' · '+s.tabs,()=>run(()=>send({cmd:'library',action:{op:'open',id:s.id}})),'windows','hub-hit');
      choice.title=new Date(s.created*1000).toLocaleString();
      saved.append(choice);
    }
    if(!rows.length)saved.append(desc(t('Здесь появятся ветки, которые вы сохраните в библиотеке.',
      'Branches saved to the library will appear here.')));
  }
  function key(tabs){
    return state.active+':'+JSON.stringify(tabs.map(v=>[v.id,v.parent,v.title,v.url,v.group,v.sleeping,v.pinned,v.audible,v.no_sleep,v.loading]));
  }
  function refresh(){
    if(!update||!saved?.isConnected)return;
    const tabs=local();
    const next=key(tabs);
    if(signature!==next){signature=next;update(tabs);}
  }
  function view(anchor){
    leave();
    const tabs=local();
    const lookup=field(t('Найти вкладку','Find tab'),'',140);
    lookup.classList.add('map-find');
    const scale=node('output','map-scale');
    const minus=button('−',()=>magnify(-1)),plus=button('+',()=>magnify(1));
    minus.setAttribute('aria-label',t('Уменьшить','Zoom out'));
    plus.setAttribute('aria-label',t('Увеличить','Zoom in'));
    const top=row(heading(label+' · '+tabs.length),lookup,minus,scale,plus);
    const viewport=node('div','map-frame'),surface=node('div','map-surface');
    viewport.tabIndex=0;
    viewport.setAttribute('role','region');viewport.setAttribute('aria-label',label);
    viewport.append(surface);
    const details=node('div','map-detail');
    saved=node('details','hub-saved');
    body.append(top,viewport,details,saved);
    if(features.active.tabs)send({cmd:'work',action:{op:'branches'}});
    else saved.hidden=true;
    selected=anchor?.id||state.active;
    let graph,focus,chosen,lastTerm='',hits=[],hit=0;
    const canvas=node('div','map-layer');
    const rows=new Map();
    surface.append(canvas);
    let extent='';
    function center(){
      if(!focus){paint();return;}
      viewport.scrollLeft=(focus.level*232+115)*zoom-viewport.clientWidth/2;
      viewport.scrollTop=(focus.row*68+40)*zoom-viewport.clientHeight/2;
      paint();
    }
    function magnify(step){
      zoom=Math.min(1.6,Math.max(.5,Math.round((zoom+step*.1)*10)/10));
      resize();center();
    }
    function resize(){
      let depth=0;
      for(const entry of graph.rows)depth=Math.max(depth,entry.level);
      scale.textContent=Math.round(zoom*100)+'%';
      surface.style.width=(232*(depth+1)+12)*zoom+'px';
      surface.style.height=(graph.rows.length*68+14)*zoom+'px';
    }
    function paint(){
      frame=0;
      if(!surface.isConnected)return;
      const clip=viewport.scrollTop/zoom;
      const start=Math.max(0,Math.floor(clip/68)-2), end=Math.min(graph.rows.length,Math.ceil((clip+viewport.clientHeight/zoom)/68)+2);
      const key=[start,end,zoom,selected,state.active].join('/');
      if (extent===key) return;
      extent=key;
      canvas.style.transform='scale('+zoom+')';
      for (const [position,el] of rows) {
        if(position<start||position>=end){el.remove();rows.delete(position);}
      }
      let previous=null;
      for(const item of graph.rows.slice(start,end)) {
        const {tab,level,row:position,parent}=item;
        const existing=rows.get(position);
        if(existing){
          existing.querySelector('.map-label').setAttribute('aria-pressed',String(tab.id===selected));
          previous=existing;
          continue;
        }
        const el=node('div','map-node');
        const x=12+level*232,y=10+position*68;
        el.style.left=x+'px';el.style.top=y+'px';
        if(parent){
          const line=node('span','map-line');
          const h=(position-parent.row)*68;
          line.style.height=h+'px';line.style.top=27-h+'px';
          el.append(line);
        }
        const main=button('',()=>choose(item,false),null,'map-label');
        main.ondblclick=()=>activate(tab);
        main.title=(tab.title||'')+'\n'+tab.url;
        main.setAttribute('aria-pressed',String(tab.id===selected));
        main.tabIndex=-1;
        const host=new URL(tab.url).hostname;
        main.append(node('b','',tab.title||host),node('small','',(tab.id===state.active?'● ':tab.sleeping?'◌ ':'')+host));
        el.append(main);
        if(item.size>1) {
          const btn=button((folded.has(tab.id)?'+':'−')+(item.size-1),()=>toggle(item),null,'map-fold');
          btn.tabIndex=-1;
          btn.setAttribute('aria-expanded',String(!folded.has(tab.id)));
          btn.title=t('Свернуть или раскрыть ветку','Collapse or expand branch');
          el.append(btn);
        }
        rows.set(position,el);
        canvas.insertBefore(el,previous ? previous.nextSibling : canvas.firstChild);
        previous=el;
      }
      if(!graph.rows.length)canvas.append(desc(t('Откройте веб-страницу в этом пространстве.','Open a web page in this workspace.')));
    }
    function activate(tab){
      run(()=>send({cmd:'library',action:{op:'focus',id:tab.id}}));
    }
    function toggle(item){
      const id=item.tab.id;
      if(folded.has(id))folded.delete(id);else folded.add(id);
      selected=id;
      update(local(),true);
    }
    function choose(item,jump,keepName=false){
      const previous=details.querySelector('input')?.value;
      const previousProject=details.querySelector('select')?.value;
      details.replaceChildren();
      focus=item;chosen=null;
      if(!item){paint();return;}
      selected=item.tab.id;chosen=graph.branch(selected);
      const projectId=state.spaces.find(s=>s.id===state.space)?.project;
      const prefs=hub.prefs();
      const name=field(t('Название ветки','Branch name'),keepName&&previous?previous:Array.from(item.tab.title||new URL(item.tab.url).hostname).slice(0,40).join(''),60);
      const project=select(t('Сохранить в','Save to'),[...features.active.tabs?[['',t('Библиотека','Library')]]:[],...(features.active.projects&&prefs.projects||[]).map(p=>[p.id,p.name])],keepName && previousProject!=null ? previousProject : projectId||'');
      if(project.selectedIndex<0)project.selectedIndex=0;
      const size=node('b','map-count',t('Ветка','Branch')+' · '+chosen.length);
      const active=button(t('Перейти','Go to tab'),()=>activate(item.tab),'arrowR');
      const group=button(t('В группу','Group'),()=>submit('group',{name:name.value},chosen),'grp');
      const save=button(t('Сохранить','Save'),()=>store(false),'tack','hub-btn hub-primary');
      const park=button(t('Сохранить и закрыть','Save and close'),()=>store(true),'clock');
      const warn=node('div','map-warn');
      const preview=node('details','hub-saved');
      preview.append(node('summary','',item.tab.title||item.tab.url));
      preview.ontoggle=()=>{
        if(preview.open&&preview.children.length===1)
          for(const page of chosen)preview.append(desc((page.title||'')+' · '+page.url));
      };
      function store(close) {
        const title=name.value.trim();
        if(!title)return name.focus();
        const args={name:title,project:close?null:project.value||null,revision:prefs.revision||0,close,confirmed:close};
        if(!close)return submit('branch',args,chosen);
        const confirm=button(t('Подтвердить закрытие','Confirm close')+' · '+chosen.length,()=>submit('branch',args,chosen),'check');
        warn.replaceChildren(desc(t('Страницы сохранятся в библиотеке. Перед закрытием сохраните введённый на сайтах текст.',
          'Pages will be saved in the library. Save any edits on the pages before closing them.')),
          row(button(t('Отмена','Cancel'),()=>warn.replaceChildren()),confirm));
        warn.scrollIntoView({block:'nearest'});
      }
      const tooLarge=chosen.length>500;
      const clear=()=>{
        warn.replaceChildren();
        if(tooLarge)warn.append(desc(t('Выберите ветку до 500 страниц.','Select a branch of up to 500 pages.')));
      };
      project.onchange=()=>{clear();park.disabled=tooLarge||!!project.value||chosen.some(tab=>tab.pinned||tab.audible||tab.no_sleep||tab.loading);};
      name.oninput=clear;
      project.onchange();
      group.disabled=tooLarge||chosen.some(tab=>tab.pinned);
      save.disabled=tooLarge;
      const actions=row(size,active,group,name);
      if(project.options.length)actions.append(project,save);
      if(features.active.tabs)actions.append(park);
      actions.classList.add('map-actions');
      details.append(actions,warn,preview);
      if(jump)center();else paint();
    }
    update=(pages,jump=false)=>{
      rows.clear();extent='';canvas.replaceChildren();
      graph=tabForest(pages,folded);
      for(const id of folded)if(!graph.nodes.has(id))folded.delete(id);
      const target=graph.nodes.get(selected);
      if(target&&target.row===undefined){
        for(let p=target.parent;p;p=p.parent)folded.delete(p.tab.id);
        graph=tabForest(pages,folded);
      }
      top.firstChild.textContent=label+' · '+pages.length;
      resize();
      choose(graph.nodes.get(selected)||graph.rows[0],jump,!jump);
      lastTerm='';
    };
    signature=key(tabs);
    update(tabs,true);
    requestAnimationFrame(()=>{if(viewport.isConnected)center();});
    function search(step) {
      const term=lookup.value.trim().toLowerCase();
      if(!term)return;
      if(lastTerm!==term){
        hits=local().filter(tab=>(tab.title+'\n'+tab.url).toLowerCase().includes(term));
        lastTerm=term;hit=0;
      }else if(hits.length)hit=(hit+step+hits.length)%hits.length;
      if(!hits.length)return info(t('Ничего не найдено','No results'));
      selected=hits[hit].id;
      update(local(),true);lastTerm=term;
      info((hit+1)+' / '+hits.length);
    }
    lookup.oninput=()=>{if(!lookup.value.trim())info();else search(0);};
    lookup.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();search(e.shiftKey?-1:1);}};
    viewport.onscroll=()=>{if(!frame)frame=requestAnimationFrame(paint);};
    viewport.onwheel=e=>{if(e.ctrlKey||e.metaKey){e.preventDefault();e.stopPropagation();magnify(e.deltaY<0?1:-1);}};
    let drag;
    viewport.onpointerdown=e=>{
      if(e.button!==0||e.target.closest('button')||e.pointerType==='touch')return;
      viewport.setPointerCapture(e.pointerId);
      drag={x:e.clientX+viewport.scrollLeft,y:e.clientY+viewport.scrollTop};
    };
    viewport.onpointermove=e=>{if(drag&&viewport.hasPointerCapture(e.pointerId)){
      drag.nextX=drag.x-e.clientX;drag.nextY=drag.y-e.clientY;
      if(!drag.frame)drag.frame=requestAnimationFrame(move);
    }};
    function move(){
      if(!drag)return;
      drag.frame=0;
      viewport.scrollLeft=drag.nextX;viewport.scrollTop=drag.nextY;
    }
    viewport.onlostpointercapture=()=>{
      if(drag?.frame){cancelAnimationFrame(drag.frame);move();}
      drag=null;
    };
    viewport.onkeydown=e=>{
      if(!focus||e.target!==viewport)return;
      const n=focus.row,k=e.key;
      if(k==='Enter')activate(focus.tab);
      else if(k==='ArrowDown'||k==='ArrowUp')choose(graph.rows[n+(k==='ArrowDown'?1:-1)]||focus,true);
      else if(k==='ArrowLeft'){
        if(focus.size>1&&!folded.has(selected))toggle(focus);
        else if(focus.parent)choose(focus.parent,true);
      }else if(k==='ArrowRight'){
        if(folded.has(selected))toggle(focus);
        else if(focus.size>1)choose(graph.rows[n+1],true);
      }else return;
      e.preventDefault();
    };
  }
  return {label,view,refresh,leave,branches};
}
