'use strict';

function createDownloadFilters({page,bar,send,refresh,projects}) {
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const labels={
    documents:t('Документы','Documents'),images:t('Изображения','Images'),media:t('Видео и аудио','Video and audio'),
    archives:t('Архивы','Archives'),apps:t('Программы','Applications'),code:t('Код и данные','Code and data'),other:t('Другое','Other')
  };
  const phases={
    active:t('Скачиваются','Downloading'),queued:t('В очереди','Queued'),duplicate:t('Возможные повторы','Possible duplicates'),
    done:t('Готово','Completed'),failed:t('Ошибки','Failed'),cancelled:t('Отменённые','Cancelled')
  };
  const modes={site:t('Сайт','Site'),project:t('Проект','Project'),type:t('Категория','Category')};
  function el(tag,cls,text){
    const e=document.createElement(tag);
    if(cls)e.className=cls;
    if(text!=null)e.textContent=text;
    return e;
  }
  function btn(label,action){
    const b=el('button','btn',label);b.type='button';b.onclick=action;return b;
  }
  function fill(e,entries){
    const old=e.value;
    e.replaceChildren(...entries.map(([key,label])=>new Option(label,key)));
    if(entries.some(([key])=>key===old))e.value=old;
  }
  function select(label,entries){
    const e=el('select','df-input');e.setAttribute('aria-label',label);
    fill(e,entries);return e;
  }
  const categories=Object.entries(labels);
  const items=()=>projects().map(p=>[p.id,p.name]);
  const all=t('Все категории','All categories'),any=t('Все проекты','All projects'),step=t('Все состояния','All statuses');
  const list=el('section','df'),head=el('div','df-row'),tagBox=el('div','df-card');
  tagBox.hidden=true;
  const type=select(all,[['',all],...categories]),fileProject=select(any,[['',any]]),phase=select(step,[['',step],...Object.entries(phases)]);
  const clear=btn(t('Сбросить','Reset'),()=>{type.value=fileProject.value=phase.value='';refresh();});
  const summary=el('span','df-summary');
  summary.setAttribute('role','status');
  head.append(type,fileProject,phase,clear);
  const adjust=el('details','df-config');
  adjust.append(el('summary',null,t('Очередь и папки','Queue and folders')));
  list.append(head,tagBox,adjust,summary);
  bar.before(list);
  let prefs,queue=false,previous='',configured='',requested='';
  const open=()=>projects().length&&!!prefs;
  function edit(data){if(prefs)send({cmd:'download_edit',revision:prefs.revision,edit:data});}
  const defaultLabel=t('Без проекта','No project');
  function options(){
    const arr=items(),key=JSON.stringify(arr);
    if(key!==previous){
      previous=key;
      fill(fileProject,[['',any],['-',defaultLabel],...arr]);
    }
    if(requested&&arr.some(([id])=>id===requested)){
      fileProject.value=requested;requested='';
    }
    adjust.hidden=!prefs||!queue;
    if(adjust.hidden)return;
    const token=key+':'+prefs.revision;
    if(configured===token)return;
    configured=token;
    const wrapper=el('div','df-card');
    const line=el('div','df-row');
    const count=t('Одновременно','Concurrent downloads');
    const limit=select(count,Array.from({length:8},(_,i)=>[String(i+1),count+' · '+(i+1)]));
    limit.value=String(prefs.limit);
    const warn=el('label','df-check'),ck=el('input');ck.type='checkbox';ck.checked=prefs.warn;
    warn.append(ck,t('Предупреждать о повторах','Warn about duplicate downloads'));
    line.append(limit,warn,btn(t('Применить','Apply'),()=>edit({op:'options',limit:Number(limit.value),warn:ck.checked})));
    const by=select(t('Условие','Match'),Object.entries(modes));
    const host=el('input','df-input');
    host.type='text';host.maxLength=255;host.autocomplete='off';host.spellcheck=false;host.placeholder='example.org';
    host.setAttribute('aria-label',t('Точный домен загрузки','Exact download domain'));
    const cat=select(modes.type,categories),prj=select(modes.project,arr);
    const match=el('div','df-row');
    const pick=btn(t('Выбрать папку…','Choose folder…'),()=>{
      const kind=by.value;
      const value=kind==='type'?cat.value:kind==='project'?prj.value:host.value.trim();
      if(!value)return;
      edit({op:'pick',when:{kind,value}});
    });
    function update(){
      for(const [k,e] of [['site',host],['type',cat],['project',prj]])e.hidden=by.value!==k;
      pick.disabled=(by.value==='site'&&!host.value.trim())||(by.value==='project'&&!prj.value);
    }
    by.onchange=host.oninput=update;update();
    match.append(by,host,cat,prj,pick);
    wrapper.append(line,el('small','',t('Загрузки на паузе занимают место в очереди. Повтор по адресу или имени файла ждёт решения отдельно.',
      'Paused downloads keep their slot. A matching URL or filename waits separately for confirmation.')),
      el('strong','',t('Папки по правилам','Folder rules')),
      el('small','',t('Срабатывает первое включённое правило. Для сайта укажите домен самого файла. Повторный выбор обновляет папку.',
        'The first enabled rule wins. Use the domain serving the file. Choose again to update its folder.')),match);
    for(const [position,r] of prefs.rules.entries()){
      const line=el('div','df-row df-rule');
      const check=el('input');check.type='checkbox';check.checked=r.enabled;
      const {kind,value}=r.when;
      const label=kind==='site'?value:kind==='type'?labels[value]:arr.find(([id])=>id===value)?.[1]||t('Неактивный проект','Inactive project');
      const left=el('label','df-check');left.append(check,modes[kind]+' · '+label);
      check.onchange=()=>{check.checked=r.enabled;edit({op:'enable',position,enabled:!r.enabled});};
      const folder=el('small','',r.folder);folder.title=r.folder;
      line.append(left,folder);
      if(position)line.append(btn(t('Наверх','Move to top'),()=>edit({op:'first',position})));
      wrapper.append(line);
    }
    adjust.querySelector('.df-card')?.remove();adjust.append(wrapper);
  }
  function match(d){
    const now=d.duplicate?'duplicate':d.queued?'queued':d.status;
    return (!type.value||type.value===d.category)&&(!phase.value||phase.value===now)
      &&(!fileProject.value||fileProject.value===(d.project||'-'));
  }
  function tag(d){
    if(!open())return;
    const choose=select(modes.project,[['',defaultLabel],...items()]);
    choose.value=d.project||'';
    const tools=el('div','df-row');
    const close=()=>{tagBox.hidden=true;};
    tools.append(choose,btn(t('Сохранить','Save'),()=>{close();edit({op:'tag',id:d.id,project:choose.value||null});}),
      btn(t('Отмена','Cancel'),close));
    tagBox.replaceChildren(el('strong','',d.name),el('small','',t('Файл останется на месте. Связь с проектом видна только на этом устройстве.',
      'The file stays where it is. This project link is local to this device.')),tools);
    tagBox.hidden=false;
    tagBox.scrollIntoView({block:'nearest'});choose.focus({preventScroll:true});
  }
  function update(m,items){
    prefs=m.prefs;queue=!!m.queue;
    options();
    const counts=items.reduce((r,d)=>{if(d.status==='active')r[d.duplicate?2:d.queued?1:0]++;return r;},[0,0,0]);
    summary.textContent=prefs&&!queue?t('Для очереди и правил нужен WebKitGTK 2.40 или новее.','Queue and rules require WebKitGTK 2.40 or newer.'):
       counts.some(Boolean)?[phases.active+' · '+counts[0],phases.queued+' · '+counts[1],phases.duplicate+' · '+counts[2]].join('   /   '):'';
    summary.hidden=!summary.textContent;
  }
  function project(id){
    requested=id;phase.value=type.value='';tagBox.hidden=true;options();refresh();
  }
  function change(){tagBox.hidden=true;refresh();}
  for(const e of [type,phase,fileProject])e.onchange=change;
  list.addEventListener('keydown',e=>{if(e.key==='Escape'){tagBox.hidden=true;adjust.open=false;}e.stopPropagation();});
  return {options,match,tag,update,project,open,
    hint:d=>[labels[d.category],projects().find(p=>p.id===d.project)?.name].filter(Boolean).join(' · ')};
}
