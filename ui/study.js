'use strict';

function createStudy({ax,hub,send,view,tool}) {
  const {node,button,row,heading,info,desc,field,body,run,render,navigate,dirty} = hub.context;
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const titles={
    quote:t('Цитаты','Quotes'),article:t('Статьи','Articles'),
    note:t('Заметки','Notes'),bookmark:t('Закладки','Bookmarks'),
  };
  const names=t(['Золотой','Зелёный','Синий','Розовый','Сиреневый'],['Gold','Green','Blue','Pink','Lilac']);
  const colors=['gold','jade','sky','rose','lilac'];
  const title=t('Материалы','Materials');
  const label=t('Цитаты и теги','Quotes and tags');
  const clipText=t('Сохранить цитату','Save quote');
  const saveText=t('Сохранить','Save');
  let library, items=[], targeted, kind='quote', search='', sheet, pending, lastDraft;
  const identity = item => ['article','bookmark'].includes(item.kind)?item.url:item.id;
  const labelKey=(kind,key)=>kind+' '+key;
  const tags = new Map();
  function tagsFor(item) {
    return tags.get(labelKey(item.kind,identity(item)))||[];
  }
  function parseTags(source){
    const unique = new Map();
    for (const raw of source.split(/[,;]/)) {
      const tag=raw.trim().replace(/^#+/,'').trim();
      if(tag && !unique.has(tag.toLowerCase()))unique.set(tag.toLowerCase(),tag);
    }
    return [...unique.values()];
  }
  function editor(item,reader=false){
    const quote=item.kind==='quote';
    let color=item.color||'gold';
    const form=node('form','study-form');
    const cancel=button(t('Отмена','Cancel'),()=>{
      if(reader){form.remove(); sheet=null;}
      else {dirty(false); targeted=null;render();}
    });
    const details=node('div','study-source',item.url || item.hint);
    const save=button(saveText,null,'check','hub-btn hub-primary');
    const memo=field(t('Комментарий','Comment'),item.comment||'',8192,'textarea');
    const tag=field(t('Теги через запятую','Comma-separated tags'),tagsFor(item).join(', '),700);
    save.type='submit';
    form.append(row(heading(quote ? clipText : titles[item.kind]),cancel),node('strong','',item.title),details);
    if(quote){
      const text=node('blockquote','study-quote',item.text);
      const palette=node('div','study-colors');
      function paint(){
        text.dataset.tint=color;
        [...palette.children].forEach((el,i)=>el.setAttribute('aria-pressed',String(colors[i]===color)));
      }
      for(const [i,tint] of colors.entries()){
        const circle=button('',()=>{color=tint;paint();if(!reader)dirty(true);});
        circle.title=names[i];
        circle.dataset.tint=tint;
        circle.setAttribute('aria-label',names[i]);
        palette.append(circle);
      }
      paint();
      form.append(text,palette,memo);
    }
    const error=node('div','study-error');
    error.setAttribute('role','status');
    form.append(tag,desc(t('До 16 тегов, каждый до 40 символов.','Up to 16 tags, 40 characters each.')),error,save);
    form.onsubmit=e=>{
      e.preventDefault();
      const tokens=parseTags(tag.value);
      if(tokens.length>16||tokens.some(k=>Array.from(k).length>40)){
        error.textContent=t('Проверьте количество и длину тегов.','Check tag length and count.');
        return;
      }
      const attrs={color,comment:memo.value,tags:tokens};
      const revision=library?.revision;
      pending=form;
      save.disabled=true;
      if(quote && !item.id)send('quote',{url:item.url,text:item.text,...attrs});
      else if(quote)send('comment',{id:item.id,...attrs,revision});
      else send('tag',{item:{kind:item.kind,key:identity(item),tags:tokens},revision});
    };
    if(reader){
      sheet?.remove();sheet=form;
      view.append(form);
      form.addEventListener('keydown',e=>{if(e.key==='Escape'){e.preventDefault();e.stopPropagation();cancel.click();}});
    }else{
      body.replaceChildren(form);
      form.addEventListener('input',()=>dirty(true));
    }
    (quote?memo:tag).focus({preventScroll:true});
  }
  function panel(context){
    if (context?.draft && context!==lastDraft){
      lastDraft=context;
      editor({...context.draft,kind:'quote'});
      return;
    }
    if(!library){
      body.append(desc(t('Загрузка…','Loading…')));
      send('study');
      return;
    }
    const filters=node('div','hub-filters');
    const list=node('div','study-list');
    const input=field(t('Заголовок, цитата, тег или адрес','Title, quote, tag or URL'),search,180);
    const repaint=()=>{
      search=input.value;
      const words=search.toLowerCase().split(/\s+/).filter(Boolean);
      list.replaceChildren();
      const results=items.filter(i=>i.kind===kind && words.every(k=>i.haystack.includes(k)));
      let next=0;
      function more(){
        list.querySelector('.study-more')?.remove();
        const page=results.slice(next,next+32);
        for (const item of page) {
          const card=node('div','study-entry');
          const q=item.kind==='quote';
          const edit=button(q?t('Изменить','Edit'):t('Теги','Tags'),()=>editor(item),'compose');
          const name=item.title||item.hint||item.url;
          const source=node('b','study-title',name);
          source.title=item.url||name;
          card.append(row(source,edit));
          if(q){
            const text=node('blockquote','study-quote',item.text);
            text.dataset.tint=item.color;
            card.append(text);
            if(item.comment)card.append(node('p','study-comment',item.comment));
          }
          if (item.url)card.append(node('small','study-source',item.url));
          const chips=row();
          for(const tag of tagsFor(item)){
            chips.append(button('#'+tag,()=>{input.value='#'+tag;repaint();},null,'study-chip'));
          }
          const go=button(t('Открыть','Open'),()=>run(()=>{
            if(q) send('locate',{quote:item.id});
            else if(item.kind==='note')ax.openNote(item.id);
            else if(item.kind==='article')send('open',{saved:Number(item.id)});
            else ax.send({cmd:'new_tab',input:item.url});
          }),'arrowR');
          if(q)go.lastChild.textContent=t('К фрагменту','Show passage');
          const controls=row(go);
          if(item.url&&!hub.isSafe())controls.prepend(button(t('Сохранить в проект','Save to project'),()=>hub.keep(item,q?item.text:''),'work'));
          if(q)controls.prepend(button(t('Копировать','Copy'),()=>ax.copyText(item.text),'copy'));
          card.append(row(chips,controls));
          list.append(card);
        }
        next+=page.length;
        if(next<results.length)list.append(button(t('Ещё','More'),more,null,'hub-btn study-more'));
      }
      more();
      if(!results.length)list.append(desc(t('Нет подходящих материалов.','No matching items.')));
    };
    input.oninput=repaint;
    for (const [k,v] of Object.entries(titles)){
      const opt=button(v,()=>{kind=k;render();},null,'hub-filter');
      opt.setAttribute('aria-pressed',String(kind===k));
      filters.append(opt);
    }
    const exportNotes=button(t('Экспорт в Markdown','Export Markdown'),()=>ax.send({cmd:'work',
      action:{op:'markdown',project:null,revision:library.revision}}),'download');
    exportNotes.title=t('Все неархивные заметки и список чтения, все цитаты, комментарии и источники',
      'All unarchived notes and reading list entries, all quotes, comments and sources');
    const head=row(heading(label),exportNotes);
    if(hub.context.webLink())head.append(button(t('Из выделения','From selection'),()=>tool('select_quote'),'compose','hub-btn hub-primary'));
    body.append(head,desc(t('Выделите фразу на сайте или в режиме чтения. Сохраните её с цветом и комментарием.',
      'Select text on a website or in reader mode, then choose a colour and add a comment.')),filters,input,list);
    repaint();
    if(targeted){
      const entry=items.find(i=>i.kind==='quote' && i.id===targeted);
      targeted=null;
      if(entry)editor(entry);
    }
  }

  function update(m){
    if(hub.current()!=='study')return;
    library=m.study;
    tags.clear();
    for(const entry of library.tags)tags.set(labelKey(entry.kind,entry.key),entry.tags);
    items=[...library.quotes.map(q=>({...q,kind:'quote'})),...m.items];
    for(const item of items){
      item.haystack=[item.title,item.url,item.comment,item.text,item.hint,...tagsFor(item).map(tag=>'#'+tag)].join('\n').toLowerCase();
    }
    render();
  }

  let redraw,finish;
  function changed({status,quote}){
    if(!pending)return;
    pending=null;
    if(sheet && view.open){
      sheet.remove();sheet=null;
      if(quote)redraw?.(quote);
      return;
    }
    if(hub.current()!=='study')return;
    dirty(false);
    library=null;
    search='';
    if(quote)kind='quote';
    info(status==='tags'?t('Теги сохранены','Tags saved'):t('Сохранено','Saved'));
    render();
  }
  function failed(text){
    if(!pending?.isConnected)return false;
    pending.querySelector('.study-error').textContent=text;
    pending.querySelector('button[type=submit]').disabled=false;
    pending=null;
    return true;
  }
  function openQuote(id) {kind='quote';search='';targeted=id;navigate('study');}
  function leave(){
    library=targeted=pending=lastDraft=null;
    items=[];tags.clear();search='';kind='quote';
  }
  hub.bind('study',title,{render:panel,leave,commands:()=>[
    ['compose','Цитаты, теги и комментарии','Quotes, tags and comments',()=>navigate('study')],
    ['compose','Сохранить цитату из выделения','Save quote from selection',()=>tool('select_quote')]
  ]});

  // Сопоставление только в текстовой копии. Навигация сайта не раскрывает
  // странице, какие отрывки пользователь сохранил.
  function paint(blocks,quotes) {
    const index=[];
    let text='';
    for(const el of blocks){
      const value=el.textContent;
      if(text)text+='\n';
      index.push({el,value,first:text.length,ranges:[]});
      text+=value;
    }
    // Выделение на сайте и копия для чтения могут отличаться пробелами и
    // переносами абзацев. Сохраняем исходные границы для точного выделения.
    let compact, positions;
    for (const q of quotes.slice(0,200)){
      let start=text.indexOf(q.text), end=start+q.text.length;
      if(start<0){
        if(!positions){
          compact=text.replace(/\s+/g,' ');
          positions=new Uint32Array(compact.length+1);
          let out=0,space=false;
          const blank=/\s/;
          for(let i=0;i<text.length;i++){
            const next=blank.test(text[i]);
            if(!next || !space)positions[out++]=i;
            space=next;
          }
          positions[out]=text.length;
        }
        const needle=q.text.trim().replace(/\s+/g,' ');
        const found=compact.indexOf(needle);
        if(found<0 || !needle)continue;
        start=positions[found];
        end=positions[found+needle.length];
      }
      for(const entry of index){
        const a=Math.max(0,start-entry.first),b=Math.min(entry.value.length,end-entry.first);
        if(b>a && !entry.ranges.some(r=>a<r.b && b>r.a))entry.ranges.push({a,b,q});
      }
    }
    for(const {el,value,ranges} of index){
      if(!ranges.length)continue;
      let pos=0;
      el.replaceChildren();
      for(const {a,b,q} of ranges.sort((x,y)=>x.a-y.a)){
        const mark=node('mark','',value.slice(a,b));
        mark.dataset.tint=q.color;
        if(q.comment)mark.title=q.comment;
        el.append(value.slice(pos,a),mark);
        pos=b;
      }
      el.append(value.slice(pos));
    }
  }

  function reader({article,quotes=[],cursor,scroll,controls,style}){
    const blocks=[...scroll.querySelectorAll('[data-block]')];
    const {url,title}=article.caption;
    let timer, modified=false, anchor=cursor, target=-1, layout;
    const size=()=>[scroll.clientWidth,scroll.clientHeight,scroll.scrollHeight].join('/');
    const clamp=n=>Math.min(10000,Math.max(0,Math.round(n*10000)));
    const spot=()=>{
      const y=scroll.getBoundingClientRect().top;
      let i=0, end=blocks.length-1;
      while(i<end){
        const mid=Math.floor((i+end)/2);
        if(blocks[mid].getBoundingClientRect().bottom<=y)i=mid+1;else end=mid;
      }
      const b=blocks[i]?.getBoundingClientRect();
      return {block:i,offset:b?clamp((y-b.top)/Math.max(1,b.height)):0,
        progress:clamp(scroll.scrollTop/Math.max(1,scroll.scrollHeight-scroll.clientHeight))};
    };
    const restore=where=>{
      if(!where)return;
      const b=blocks[where.block]?.getBoundingClientRect();
      const room=Math.max(0,scroll.scrollHeight-scroll.clientHeight);
      if(!b || where.progress===0 || where.progress===10000)scroll.scrollTop=room*where.progress/10000;
      else scroll.scrollTop+=b.top-scroll.getBoundingClientRect().top+b.height*where.offset/10000;
      target=scroll.scrollTop;
    };
    const record=()=>{
      clearTimeout(timer);
      if(modified && scroll.isConnected && scroll.scrollHeight>scroll.clientHeight)send('remember',{url,cursor:spot()});
      modified=false;
    };
    const clip=button(t('Цитата','Quote'),()=>{
      if(sheet?.isConnected){sheet.querySelector('textarea').focus();return;}
      const s=window.getSelection();
      if(!s?.rangeCount || !scroll.contains(s.anchorNode) || !scroll.contains(s.focusNode)||!s.toString().trim()){
        let help=view.querySelector('.pv-message');
        if(!help){help=node('p','pv-message');help.setAttribute('role','status');view.append(help);}
        help.textContent=t('Сначала выделите текст статьи.','Select some article text first.');
        return;
      }
      view.querySelector('.pv-message')?.remove();
      editor({kind:'quote',url,title,text:s.toString().trim()},true);
    },'compose');
    clip.onmousedown=e=>e.preventDefault();
    controls.append(clip);
    redraw=q=>{quotes.unshift(q);paint(blocks,quotes);};
    if(quotes.length)paint(blocks,quotes);
    // В новом окне движок может сообщить первый размер до показа окна.
    // Держим тот же абзац после переноса строк и не записываем программную прокрутку.
    function align(){
      if(!scroll.isConnected||!scroll.clientWidth||!scroll.clientHeight)return;
      layout=size();
      restore(anchor);
      style();
    }
    const observer=new ResizeObserver(align);
    observer.observe(scroll);
    observer.observe(scroll.querySelector('article'));
    align();
    requestAnimationFrame(align);
    scroll.addEventListener('scroll',()=>{
      if(!scroll.isConnected || !layout)return;
      // WebKitGTK сначала сжимает scrollTop и присылает scroll, а уже
      // затем вызывает ResizeObserver. Новый размер ещё не читал пользователь.
      if(layout!==size()){align();return;}
      if(Math.abs(scroll.scrollTop-target)<0.5)return;
      target=-1;
      anchor=spot();
      modified=true;clearTimeout(timer);timer=setTimeout(record,650);
    });
    finish=()=>{observer.disconnect();record();};
    return mutate=>{anchor=spot();mutate();style();align();};
  }
  function done(){
    finish?.();finish=redraw=pending=sheet=null;
  }
  return {reader,done,changed,failed,update,openQuote,
    draft:m=>hub.open('study',{draft:m})};
}
