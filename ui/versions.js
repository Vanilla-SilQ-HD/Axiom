'use strict';

// Longest common subsequence of paragraphs. Each edition has at most 1,400 blocks.
function compareParagraphs(before,after){
  if(before.length>1400 || after.length>1400)throw RangeError('blocks');
  const same=(i,j)=>before[i]===after[j];
  const stride=after.length+1,score=new Uint16Array((before.length+1)*stride);
  for(let i=before.length-1;i>=0;i--){
    for(let j=after.length-1;j>=0;j--){
      const k=i*stride+j;
      score[k]=same(i,j)?score[k+stride+1]+1:Math.max(score[k+stride],score[k+1]);
    }
  }
  const lines=[];
  let i=0,j=0;
  while(i<before.length || j<after.length){
    const k=i*stride+j;
    if(i<before.length && j<after.length && same(i,j)){
      lines.push(['same',before[i++]]);
      j++;
    }else if(j===after.length || (i<before.length && score[k+stride]>=score[k+1])){
      lines.push(['removed',before[i++]]);
    }else{
      lines.push(['added',after[j++]]);
    }
  }
  return lines;
}

function createVersions({ax,hub,send,view,show,tool,t}){
  const {node,button,row,heading,info,desc,select,body,webLink,run}=hub.context;
  const title=t('Версии и изменения','Versions and changes');
  const date=id=>new Date(id*1000).toLocaleString(uiLocale);
  let container,items=[],watches={sites:{},paused:false},safe=false;
  let selected='',minutes=5;
  const groups=()=> {
    const byUrl=new Map();
    for(const entry of items){
      if(!byUrl.has(entry.url))byUrl.set(entry.url,[]);
      byUrl.get(entry.url).push(entry);
    }
    return byUrl;
  };
  function edit(kind,params){
    send('edit_watch',{change:{kind,...params}});
  }
  function draw(){
    if(!container?.isConnected)return;
    const link=webLink(),tab=ax.activeTab(),available=!!link&&!tab?.ai;
    const watched=Object.entries(watches.sites);
    const list=groups();
    const choose=select(t('Адрес страницы','Page address'),[
      ['',t('Выберите страницу','Choose a page')],...[...list].map(([url,group])=>[url,(group[0].title||url)+' · '+group.length])
    ],selected);
    choose.value=list.has(selected)?selected:'';
    choose.onchange=()=>{selected=choose.value;draw();};
    const save=button(t('Сохранить версию','Save version'),()=>tool('version'),'plus');
    save.disabled=!available;
    container.replaceChildren(row(heading(title),save));
    const note=t('Сохраняется текст из режима чтения. Копии хранятся в этом профиле.','Saves reader text in this profile.');
    container.append(desc(note));
    if(list.size){
      container.append(choose);
      const group=list.get(choose.value);
      if(group){
        const url=choose.value;
        container.append(desc(url));
        if(group.length>=2){
          const options=group.map((v,i)=>[v.saved,'№'+(group.length-i)+' · '+date(v.saved)]);
          const a=select(t('Раньше','Earlier'),options,String(group[1].saved));
          const b=select(t('Позже','Later'),options,String(group[0].saved));
          const compare=button(t('Сравнить','Compare'),()=>{
            const [first,second]=[Number(a.value),Number(b.value)].sort((x,y)=>x-y);
            if(first===second)return info(t('Выберите две разные версии','Choose two different versions'),true);
            run(()=>send('compare',{url,first,second}));
          },'swap','hub-btn hub-primary');
          a.onchange=b.onchange=()=>compare.disabled=a.value===b.value;
          const line=row(a,b,compare);line.classList.add('pv-compare');container.append(line);
        }else container.append(desc(t('Сравнение появится после сохранения другого текста.','Save a different version to compare changes.')));
      }
    }
    if(safe||hub.isSafe())return;
    const all=row(heading(t('Отслеживание','Page monitoring')));
    if(watched.length) all.append(button(watches.paused?t('Возобновить всё','Resume all'):t('Приостановить всё','Pause all'),
      ()=>edit('pause_all',{paused:!watches.paused})));
    container.append(all,desc(t('Только для открытых страниц с выбранным адресом. Silqo проверяет текст без перезагрузки и сохраняет изменения. Спящие вкладки не просыпаются. Формы и поля ввода исключены.',
      'Only open pages at the selected address are checked. Silqo saves text changes without reloading pages or waking sleeping tabs. Form fields are excluded.')));
    if(available){
      const on=watches.sites[link.url];
      const pick=select(t('Интервал проверки','Check interval'),[1,5,15,60].map(n=>[n,n+t(' мин',' min')]),String(on?.minutes||minutes));
      pick.onchange=()=>minutes=Number(pick.value);
      const track=button(on?t('Применить интервал','Apply interval'):t('Отслеживать страницу','Watch this page'),
        ()=>tool('watch',{minutes:Number(pick.value)}),'clock');
      const line=row(pick,track);
      if(on)line.append(button(t('Проверить сейчас','Check now'),()=>tool('version')));
      container.append(desc(link.url),line);
    }
    for(const [url,watch] of watched){
      const entry=node('div','pv-watch');
      const group=list.get(url);
      const selectPage=button(group?.[0]?.title||url,()=>{
        selected=url;draw();container.scrollIntoView({block:'start'});
      },'file','hub-hit');
      selectPage.title=url;
      const label=watches.paused||watch.paused?t('Пауза','Paused'):watch.failed?t('Ошибка чтения','Read failed'):
        watch.unread?t('Есть изменения','Changed'):t('Проверено','Checked');
      const checked=desc(label+' · '+date(watch.checked)+' · '+watch.minutes+t(' мин',' min'));
      if(watch.unread)checked.classList.add('pv-unread');
      const settings=row(button(watch.paused?t('Продолжить','Resume'):t('Пауза','Pause'),()=>edit('pause',{url,paused:!watch.paused})),
        button(t('Остановить','Stop'),()=>edit('stop',{url})));
      if(watch.unread)settings.append(button(t('Прочитано','Mark read'),()=>edit('read',{url})));
      entry.append(selectPage,checked,settings);
      container.append(entry);
    }
  }
  function pair({before,after}){
    if(!show(t('Сравнение версий','Compare versions'),'pv-versions'))return;
    const blocks=article=>article.text.blocks.map(([,text])=>text);
    const rows=compareParagraphs(blocks(before),blocks(after));
    const total=type=>rows.filter(([kind])=>kind===type).length;
    const added=total('added'),removed=total('removed');
    const summary=node('div','pv-diff-summary');
    const counts=t('Добавлено','Added')+' '+added+' · '+t('Убрано','Removed')+' '+removed;
    summary.append(node('b','',after.caption.title||after.caption.url),desc(date(before.caption.saved)+' → '+date(after.caption.saved)),desc(counts));
    const paper=node('article','pv-diff');
    const toggle=button(t('Показать весь текст','Show all text'),()=>{
      const all=paper.classList.toggle('all');
      toggle.textContent=all?t('Только изменения','Changes only'):t('Показать весь текст','Show all text');
      paper.scrollTop=0;
    });
    toggle.hidden=added+removed===0;
    const fragment=document.createDocumentFragment();
    for(const [type,text] of rows){
      const p=node('p','diff-'+type);
      const mark=type==='removed'?'−':type==='added'?'+':' ';
      p.append(node('b','',mark),node('span','',text));
      fragment.append(p);
    }
    paper.append(fragment);
    paper.tabIndex=0;
    paper.classList.toggle('all',!added&&!removed);
    if(before.text.clipped||after.text.clipped)summary.append(desc(t('Длинный текст был сокращён при сохранении.','Long text was shortened when saved.')));
    view.append(row(summary,toggle),paper);
  }
  function setup(){
    selected=webLink()?.url||'';
    items=[];
    const details=node('details','pv-monitor');
    details.append(node('summary','',title));
    container=node('div','hub-form');
    details.append(container);
    body.append(details);
    draw();
    send('watches');
  }
  function reveal(url){
    if(!container?.isConnected)return;
    selected=url;draw();
    container.parentElement.open=true;
    container.parentElement.scrollIntoView({block:'start'});
  }
  function leave(){
    container=null;
    selected='';
    items=[];
    watches={sites:{},paused:false};
  }
  return {pair,setup,reveal,leave,items(values){if(container?.isConnected){items=values;draw();}},
    update(m){if(!container?.isConnected)return;watches=m.watches;safe=!!m.safe;draw();},
    open(){hub.context.navigate('tools');reveal(webLink()?.url||'');}
  };
}
