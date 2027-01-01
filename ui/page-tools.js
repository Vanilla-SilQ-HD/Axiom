'use strict';

function createPageTools(ax){
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const {hub,state,activeTab}=ax;
  const {node,button,row,heading,info,desc,field,glyph,body,webLink,change,run,render,navigate,linkRow}=hub.context;
  const send=(op,data={})=>ax.send({cmd:'page_tool',action:{op,...data}});
  const title=t('Инструменты','Tools'),readerTitle=t('Режим чтения','Reader mode'),qrTitle=t('QR-код страницы','Page QR code');
  const pages=t('Страницы без сети','Offline pages'),barTitle=t('Плавающая панель','Floating sidebar');
  const actions=[
    ['reader','layers','Режим чтения','Reader mode'],
    ['capture','frame','Снимок страницы','Screenshot'],
    ['full','frame','Снимок всей страницы','Full page screenshot'],
    ['edit','pen','Снимок с правками','Capture and edit'],
    ['qr','qr','QR-код страницы','Page QR code']
  ];
  let shelf, offlineItems=[], readerSize=19, theme='', savedButton, controls;
  const view=node('dialog');
  view.id='pageView';
  const dock=node('aside'),thumb=node('aside');
  dock.id='quickDock';thumb.id='tabPreview';
  dock.setAttribute('aria-label',barTitle);
  thumb.setAttribute('aria-hidden','true');
  document.body.append(view,dock,thumb);
  let searchTimer,searchRequest=0,displayMatches;
  const study=createStudy({ax,hub,send,view,tool});
  const versions=createVersions({ax,hub,send,view,show,tool,t});
  const photo=createPhoto({hub,view,show,send,t});
  function close(){
    if(!view.open)return;
    photo.clear();
    study.done();
    view.close();
    view.replaceChildren();
    savedButton=controls=null;
    ax.setOverlay('pageview',false);
    send('dismiss');
  }
  view.oncancel=e=>{e.preventDefault();close();};
  function show(label,mode){
    if(ax.private||view.open||document.querySelector('dialog[open]'))return false;
    view.className=mode;view.setAttribute('aria-label',label);
    controls=row(heading(label));
    const dismiss=button(t('Закрыть','Close'),close,'x','pv-close');
    dismiss.setAttribute('aria-label',dismiss.textContent);
    dismiss.lastChild.remove();
    view.append(row(controls,dismiss));
    ax.setOverlay('pageview',true);
    view.showModal();
    return true;
  }
  function tool(op,params={}){
    const current=activeTab(),link=webLink();
    if(ax.private||!link||current.ai) return info(t('Откройте обычную веб-страницу.','Open a regular web page.'),true);
    if(current.loading && op!=='qr')return info(t('Дождитесь загрузки страницы.','Wait for the page to load.'),true);
    const tab={id:current.id,url:link.url};
    run(()=>{
      // Страница должна вновь стать видимой после закрытия палитры.
      function request(){
        if(view.open || hub.isOpen() || activeTab()?.id!==tab.id || activeTab()?.url!==tab.url)return;
        if(op==='edit'||op==='full')send('edit_capture',{tab,full:op==='full'});
        else send(op,{tab,...params});
      }
      requestAnimationFrame(()=>requestAnimationFrame(()=>{
        // После повторного отображения GTK меняет размер webview ещё раз.
        if (ax.linux() && ['capture','edit','full'].includes(op)) setTimeout(request,120);
        else request();
      }));
    });
  }

  function qr({rows,url}){
    if(!show(qrTitle,'pv-code'))return;
    const canvas=node('canvas'),s=Math.max(3,Math.floor(640/(rows.length+8)));
    canvas.width=canvas.height=(rows.length+8)*s;
    const ctx=canvas.getContext('2d',{alpha:false});
    ctx.fillStyle='white';ctx.fillRect(0,0,canvas.width,canvas.height);
    ctx.fillStyle='black';
    rows.forEach((line,y)=>{for(let x=0;x<line.length;x++)if(line[x]==='1')ctx.fillRect((x+4)*s,(y+4)*s,s,s);});
    const area=node('div','pv-code-inner');
    const address=node('p','',url);
    area.append(canvas,address,button(t('Скопировать ссылку','Copy URL'),()=>ax.copyText(url),'copy'));
    view.append(area);
  }

  function read({article,offline,quotes,cursor}){
    const {caption,text}=article;
    if(!show(offline?pages:readerTitle,'pv-reading'))return;
    const paper=node('article'),scroll=node('div','pv-scroll'),meter=node('progress');
    meter.setAttribute('aria-label',t('Прочитано','Reading progress'));meter.max=100;
    scroll.tabIndex=0;
    const url=node('p','pv-source',caption.url);
    paper.append(url);
    if(text.clipped)paper.append(desc(t('Длинный текст показан не полностью.','This long article was shortened.')));
    if(caption.title && !text.blocks.some(([kind])=>kind==='h1'))paper.append(node('h1','',caption.title));
    for (const [kind,value] of text.blocks){
      // Принимаем только известные текстовые блоки. HTML сайта сюда не попадает.
      if(!['h1','h2','h3','p','li','pre','blockquote'].includes(kind))continue;
      if(kind==='li' && paper.lastElementChild?.localName!=='ul')paper.append(node('ul'));
      const block=node(kind,'',value);block.dataset.block='';
      (kind==='li'?paper.lastElementChild:paper).append(block);
    }
    const progress=()=>{
      const diff=scroll.scrollHeight-scroll.clientHeight;
      meter.value=diff>0?Math.round(100*scroll.scrollTop/diff):100;
    };
    function style(){
      view.dataset.paper=theme;
      paper.style.fontSize=readerSize+'px';progress();
    }
    scroll.append(paper);
    scroll.onscroll=progress;
    const smaller=button('A−',()=>resize(()=>{readerSize=Math.max(14,readerSize-2);}));
    const larger=button('A+',()=>resize(()=>{readerSize=Math.min(33,readerSize+2);}));
    smaller.title=t('Уменьшить шрифт','Decrease font size');larger.title=t('Увеличить шрифт','Increase font size');
    const paint=button(t('Фон','Paper'),()=>{theme=({'':'sand',sand:'night',night:'white',white:''})[theme];style();},'palette');
    controls.append(smaller,larger,paint);
    if(!offline){
      savedButton=button(t('Сохранить без сети','Save offline'),()=>send('save'),'download');
      controls.append(savedButton);
    }else{
      controls.append(button(t('Оригинал','Open original'),()=>{close();ax.send({cmd:'new_tab',input:caption.url});},'globe'),
        button(t('К списку','All copies'),()=>{close();hub.open('tools');},'arrowL'));
    }
    view.append(meter,scroll);
    scroll.focus();style();
    const resize=study.reader({article,quotes,cursor,scroll,controls,style});
  }
  function result({status}){
    const labels={
      version:t('Версия страницы сохранена.','Page version saved.'),
      watching:t('Отслеживание настроено.','Monitoring configured.'),
      unchanged:t('Текст не изменился.','Text unchanged.'),
      selection:t('Выделите фразу на сайте вне поля ввода.','Select text outside form fields on the page.'),
      inbox:t('Снимок в разделе «Сегодня → Входящие».','Screenshot saved to Today → Inbox.'),
      image:t('Снимок сохранён.','Screenshot saved.'),
      saved:t('Копия сохранена для чтения без сети.','Saved for offline reading.'),
      empty:t('Не удалось получить содержимое этой страницы.','Could not capture content from this page.'),
      changed:t('Страница изменилась. Повторите действие.','The page has changed. Try again.'),
      limit:t('Превышен размер данных или длина адреса.','The data or address is too long.'),
      exists:t('Укажите новое имя файла с расширением .png.','Choose a new file name ending in .png.'),
      storage:t('Не удалось прочитать или сохранить файл.','Could not read or save the file.')
    };
    const text=labels[status]||labels.storage;
    if(photo.active()){
      if(status==='limit')photo.message(t('Слишком большой снимок. Попробуйте обрезать его.','This image is too large. Try cropping it.'));
      else photo.message(status==='cancel'?'':text);
      return;
    }
    if(study.failed(text))return;
    if(view.open){
      if(savedButton && status==='saved'){
        savedButton.replaceChildren(glyph('check'),t('Сохранено','Saved'));
        savedButton.disabled=true;
      }
      let line=view.querySelector('.pv-message');
      if(!line){line=node('p','pv-message');line.setAttribute('role','status');view.append(line);}
      line.textContent=text;
    }else if(hub.isOpen())info(text,true);
    else ax.toast(text);
  }

  function list({items}){
    versions.items(items);
    if(!shelf?.isConnected)return;
    offlineItems=items;shelf.replaceChildren();
    if(!items.length){shelf.append(desc(t('Откройте статью в режиме чтения и выберите «Сохранить без сети».','Open an article in reader mode and select “Save offline”.')));return;}
    const input=field(t('Искать по тексту, названию или тегу','Search article text, title or tag'),'',120),results=node('div','hub-form');
    function fill(ids){
      results.replaceChildren();
      const query=input.value.trim().toLowerCase();
      for(const item of offlineItems.filter(i=>ids?ids.has(i.saved):(i.title+' '+i.url).toLowerCase().includes(query))){
        const open=button(item.title||item.url,()=>run(()=>send('open',{saved:item.saved})),'file','hub-hit');
        open.title=item.url;
        const remove=button(t('Убрать копию','Remove copy'),()=>{
          if(remove.dataset.again)send('forget',{saved:item.saved,url:item.url});
          else{remove.dataset.again='true';remove.textContent=t('Подтвердить удаление','Confirm removal');}
        });
        const date=new Date(item.saved*1000).toLocaleString(uiLanguage==='en'?'en-US':'ru-RU');
        const line=node('div','hub-rule');
        const meta=row(desc(date));
        if(offlineItems.some(x=>x.url===item.url&&x.saved!==item.saved))
          meta.append(button(t('Версии','Versions'),()=>versions.reveal(item.url),'clock'));
        meta.append(remove);line.append(open,meta);results.append(line);
      }
      if(!results.children.length)results.append(desc(t('Ничего не найдено','No results')));
    }
    displayMatches=ids=>{if(input.isConnected)fill(new Set(ids));};
    input.oninput=()=>{
      const query=input.value.trim(), request=++searchRequest;
      clearTimeout(searchTimer);
      if(!query){fill();return;}
      searchTimer=setTimeout(()=>{if(input.isConnected)send('search_articles',{query,request});},130);
    };
    shelf.append(input,results);fill();
  }
  function tools(){
    const tab=activeTab(),link=webLink();
    const available=!!link&&!tab.ai;
    const group=row(...actions.map(([op,ic,ru,en])=>{
      const b=button(t(ru,en),()=>tool(op),ic,'hub-btn'+(op==='reader'?' hub-primary':''));
      b.disabled=!available;b.dataset.tool=op;return b;
    }));
    group.classList.add('pv-actions');
    body.append(heading(available?link.title:title),group,desc(available?
      t('«Снимок страницы» сразу сохраняет видимую область. Снимок всей страницы откроется в редакторе. До 24 Мп и 16 384 пикселей по каждой стороне.',
        'Screenshot saves the visible area directly. Full page opens the editor. Up to 24 MP and 16,384 pixels per side.'):
      t('Для действий со страницей откройте обычный сайт.','Open a regular website to use page actions.')));
    versions.setup();
    const pins=hub.prefs().pins, pin=button(t('Закрепить сайт','Pin this site'),()=>{
      if(link)change({kind:'pin',link},()=>{folded=false;render();dockReady();});
    },'tack');
    pin.disabled=!available||pins.some(p=>link.url===p.url)||pins.length>=12;
    body.append(row(heading(barTitle),pin));
    if(pins.length){
      for(const item of pins){
        const line=row(linkRow(item),button(t('Открепить','Unpin'),()=>change({kind:'unpin',url:item.url}),'untack'));
        line.classList.add('pv-item');body.append(line);
      }
    }else body.append(desc(t('До 12 сайтов на краю окна. Перетащите панель за верхнюю кнопку.','Keep up to 12 sites at the edge of the window. Drag the top button to move the sidebar.')));
    shelf=node('div','hub-form');
    body.append(heading(pages),shelf);send('list');
    group.append(button(t('Сохранить цитату','Save quote'),()=>tool('select_quote'),'compose'));
  }
  hub.bind('tools',title,{render:tools,commands:()=>[
    ...actions.map(([op,ic,ru,en])=>[ic,ru,en,()=>tool(op)]),
    ['clock','Версии и изменения страницы','Versions and changes',versions.open],
    ['plus','Сохранить версию страницы','Save page version',()=>tool('version')],
    ['tack','Закреплённые сайты на панели','Pinned websites on sidebar',()=>navigate('tools')],
    ['file','Страницы без сети','Offline pages',()=>navigate('tools')]
  ]});

let folded=false,side='right',y=138,hover,hoverId,hoverEl;
  const cache=new Map();
  function place(){
    dock.style.left=side==='right'?Math.max(4,innerWidth-dock.offsetWidth-9)+'px':'9px';
    dock.style.top=Math.max(5,Math.min(innerHeight-dock.offsetHeight-8,y))+'px';
  }
  function dockReady(){
    dock.replaceChildren();
    const pins=hub.prefs().pins,visible=!ax.private&&pins.length>0;
    dock.classList.toggle('on',visible);
    if(!visible){ax.hole('dock',false);return;}
    const grip=button('',null,folded?'tack':'fold','pv-toggle');
    let drag,suppress=false;
    grip.title=folded?t('Развернуть панель','Expand sidebar'):t('Свернуть панель','Collapse sidebar');
    grip.setAttribute('aria-label',grip.title);
    grip.onpointerdown=e=>{
      if(e.button)return;
      suppress=false;
      drag={x:e.clientX,y:e.clientY,dy:e.clientY-dock.offsetTop};
      grip.setPointerCapture(e.pointerId);
    };
    grip.onpointermove=e=>{
      if(!drag||Math.abs(e.clientX-drag.x)+Math.abs(e.clientY-drag.y)<6)return;
      suppress=true;side=e.clientX<innerWidth/2?'left':'right';y=e.clientY-drag.dy;place();
    };
    grip.onlostpointercapture=()=>{drag=null;};
    grip.onclick=e=>{if(!suppress || !e.detail){folded=!folded;dockReady();dock.firstChild?.focus();}};
    dock.append(grip);
    if(!folded){
      for(const pin of pins){
        const host=new URL(pin.url).hostname.replace(/^www\./,'');
        const b=button(Array.from(host).slice(0,2).join('').toUpperCase(),()=>ax.send({cmd:'new_tab',input:pin.url}),null,'pv-site');
        b.title=(pin.title||host)+'\n'+pin.url;
        b.setAttribute('aria-label',pin.title||host);
        dock.append(b);
      }
      const edit=button('',()=>hub.open('tools'),'pen','pv-toggle');
      edit.title=t('Управление сайтами','Manage websites');
      edit.setAttribute('aria-label',edit.title);
      dock.append(edit);
    }
    place();ax.hole('dock',true);
  }
  function hide(){
    clearTimeout(hover);hoverId=hoverEl=null;
    if(!thumb.classList.contains('on'))return;
    thumb.classList.remove('on');thumb.replaceChildren();
    ax.hole('thumb',false);
  }
  function card(){
    const tab=state.tabs.find(x=>x.id===hoverId);
    if(!tab||!hoverEl?.isConnected||!hoverEl.matches(':hover')||ax.covered()||!hub.prefs().previews)return hide();
    thumb.replaceChildren();
    const cached=cache.get(hoverId);
    if(cached?.url===tab.url && !tab.loading){
      const img=node('img');img.alt='';img.src=cached.jpeg;thumb.append(img);
    }
    thumb.append(node('b','',ax.tabTitle(tab)));
    try{
      const url=new URL(tab.url);
      const note=tab.sleeping?t('Спит','Asleep'):tab.loading?t('Загрузка','Loading'):'';
      thumb.append(node('small','',[url.protocol==='silqo:'?'Silqo':url.hostname||url.protocol,note].filter(Boolean).join(' · ')));
    }catch{}
    thumb.classList.add('on');
    const rect=hoverEl.getBoundingClientRect();
    const left=Math.max(6,Math.min(innerWidth-thumb.offsetWidth-6,rect.left));
    const top=rect.bottom+thumb.offsetHeight+6>innerHeight?rect.top-thumb.offsetHeight-5:rect.bottom+5;
    thumb.style.left=left+'px';thumb.style.top=Math.max(4,top)+'px';
    ax.hole('thumb',true);
  }
  document.addEventListener('pointerover',e=>{
    if(ax.private||!hub.prefs().previews||e.buttons||e.pointerType==='touch')return;
    const el=e.target.closest('.tab[data-id]:not(.out)');
    if(!el||hoverEl===el)return;
    hide();hoverEl=el;hoverId=+el.dataset.id;
    el.addEventListener('pointerleave',hide,{once:true});
    hover=setTimeout(card,450);
  });
  document.addEventListener('pointerdown',hide,true);
  document.addEventListener('wheel',hide,{passive:true,capture:true});
  document.addEventListener('keydown',hide,true);
  window.addEventListener('blur',hide);
  window.addEventListener('resize',()=>{hide();if(dock.classList.contains('on'))place();});
  function valid(id,url){return !ax.private&&hub.prefs().previews&&state.tabs.some(x=>x.id===id&&!x.loading&&x.url===url);}
  function sync(){
    if(!cache.size&&!hoverEl)return;
    for(const [id,v] of cache)if(!valid(id,v.url))cache.delete(id);
    if(hoverEl && (!hoverEl.isConnected||!hub.prefs().previews||!state.tabs.some(t=>t.id===hoverId&&!t.loading)))hide();
  }
  function preview({id,url,jpeg}){
    if(!valid(id,url))return;
    const img=new Image();
    img.onload=()=>{
      if(!valid(id,url)||!img.width||!img.height)return;
      const canvas=node('canvas'),s=Math.min(1,480/Math.max(img.width,img.height));
      canvas.width=Math.max(1,Math.round(img.width*s));canvas.height=Math.max(1,Math.round(img.height*s));
      canvas.getContext('2d').drawImage(img,0,0,canvas.width,canvas.height);
      cache.delete(id);cache.set(id,{url,jpeg:canvas.toDataURL('image/jpeg',.77)});
      if(cache.size>8)cache.delete(cache.keys().next().value);
      if(hoverId===id && thumb.classList.contains('on'))card();
    };
    img.src='data:image/jpeg;base64,'+jpeg;
  }
  function ready(){
    sync();dockReady();
    for(const tab of document.querySelectorAll('.tab[data-id]')){
      if(tab.title)tab.dataset.label=tab.title;
      tab.title=hub.prefs().previews?'':tab.dataset.label||'';
    }
  }
  return {study,photo,versions,matches:({request,ids})=>{if(request===searchRequest)displayMatches?.(ids);},sync,preview,read,qr,result,list,ready,isOpen:()=>view.open,close};
}
