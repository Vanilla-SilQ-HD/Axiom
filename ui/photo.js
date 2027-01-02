'use strict';

// Одна исходная картинка и список правок. При отмене не храним копию каждого кадра.
function createPhoto({hub,view,show,send,t}) {
  const {node,button,row}=hub.context;
  let current;
  function clear(){
    current?.observer?.disconnect();
    if(current) {
      view.onkeydown=null;
      current.canvas.width=0;
      current.canvas.height=0;
      current.image.removeAttribute('src');
    }
    current=null;
  }
  function message(text){
    if (!current) return;
    current.file=null;
    current.status.textContent=text;
    current.inbox.disabled=current.save.disabled=!current.ready;
    current.toolbar.inert=false;
  }
  function chunk({token,offset=0}){
    const c=current;
    if (!c?.file || c.token!==token || offset>=c.file.size) return;
    const end=Math.min(offset+96*1024,c.file.size);
    const file=c.file;
    const reader=new FileReader();
    reader.onload=()=>{
      if (current!==c || file!==c.file) return;
      send('image_chunk',{token,offset,data:reader.result.split(',')[1],done:end===file.size,...(c.toInbox?{inbox:true}:{})});
    };
    reader.onerror=()=>{ if (current===c) message(t('Не удалось прочитать снимок.','Could not read the image.')); };
    reader.readAsDataURL(file.slice(offset,end,'image/png'));
  }
  function start({token,png,full}){
    if (!show(full?t('Снимок всей страницы','Full page screenshot'):t('Редактор снимка','Screenshot editor'),'pv-photo'))return;
    const area=node('div','photo-area');
    const page=node('div','photo-paper');
    const canvas=node('canvas');
    const marker=node('div','photo-outline');
    marker.hidden=true;
    const image=new Image();
    const status=node('span','photo-status',t('Готовим снимок…','Opening image…'));
    status.setAttribute('role','status');
    const save=button(t('Сохранить PNG','Save PNG'),exportImage,'download','photo-save');
    const inbox=button(t('Во входящие','Save to inbox'),()=>exportImage(true),'layers','photo-save');
    inbox.disabled=save.disabled=true;
    inbox.hidden=hub.isSafe()||!features.active.projects;
    const toolbar=row();
    toolbar.classList.add('photo-tools');
    const c={token,status,save,inbox,toolbar,image,canvas,ready:false};
    current=c;
    const actions=[],future=[];
    let drag,mode='arrow',color='#f64d64',scale=1,zoom='width',crop;
    const modes=[
      ['arrow',t('Стрелка','Arrow')],
      ['blur',t('Размыть','Blur')],
      ['cover',t('Скрыть','Cover')],
      ['crop',t('Обрезать','Crop')]
    ];
    function choose(op){
      mode=op;
      for (const b of toolbar.querySelectorAll('[data-draw]')) b.setAttribute('aria-pressed',String(op===b.dataset.draw));
      marker.className='photo-outline '+op;
      status.textContent=op==='blur'?t('Для секретных данных используйте «Скрыть».','Use Cover for sensitive content.'):t('Потяните по снимку.','Drag on the image.');
    }
    for (const [op,title] of modes){
      const b=button(title,()=>choose(op));
      b.dataset.draw=op;
      toolbar.append(b);
    }
    const colors=row();
    colors.classList.add('photo-colors');
    for (const [value,name] of [['#f64d64',t('Красный','Red')],['#6757fd',t('Фиолетовый','Violet')],['#0b9175',t('Зелёный','Green')],['#191e2d',t('Чёрный','Black')]]){
      const b=button('',()=>{
        color=value;
        for(const v of colors.children)v.setAttribute('aria-pressed',String(v===b));
        choose('arrow');
      });
      b.title=name;b.setAttribute('aria-label',name);
      b.style.setProperty('--swatch',value);
      b.setAttribute('aria-pressed',String(value===color));
      colors.append(b);
    }
    const undo=button(t('Отменить','Undo'),()=>step(actions,future),'undo');
    const redo=button(t('Повторить','Redo'),()=>step(future,actions));
    const zoomBox=node('select','photo-zoom');
    zoomBox.setAttribute('aria-label',t('Масштаб','Zoom'));
    for (const [key,label] of [['width',t('По ширине','Fit width')],['fit',t('Целиком','Fit image')],['1','100%'],['1.5','150%'],['2','200%']])
      zoomBox.add(new Option(label,key));
    zoomBox.onchange=()=>{zoom=zoomBox.value;layout();};
    const size=node('b','photo-size');
    toolbar.append(colors,undo,redo,zoomBox);
    page.append(canvas,marker);
    area.append(page);
    const foot=row(size,status,inbox,save);
    foot.classList.add('photo-foot');
    view.append(toolbar,area,foot);
    view.onkeydown=e=>{
      if(!e.ctrlKey&&!e.metaKey)return;
      if(e.code!=='KeyZ'&&e.code!=='KeyY')return;
      e.preventDefault();e.stopPropagation();
      if(c.ready&&!c.file)(e.shiftKey||e.code==='KeyY'?redo:undo).click();
    };
    function step(from,to){
      if(!from.length||c.file)return;
      to.push(from.pop());
      paint();
    }
    function layout(){
      if(!c.ready||current!==c)return;
      const available=Math.max(1,area.clientWidth-32);
      scale=zoom==='width'?Math.min(1,available/crop.w):zoom==='fit'?
        Math.min(1,available/crop.w,Math.max(1,area.clientHeight-32)/crop.h):Number(zoom);
      page.style.width=crop.w*scale+'px';page.style.height=crop.h*scale+'px';
      canvas.style.width=canvas.width*scale+'px';canvas.style.height=canvas.height*scale+'px';
      canvas.style.left=-crop.x*scale+'px';canvas.style.top=-crop.y*scale+'px';
      size.textContent=crop.w+' × '+crop.h;
    }
    function rectangle({a,b}){
      const x=Math.floor(Math.min(a.x,b.x)),y=Math.floor(Math.min(a.y,b.y));
      return {x,y,w:Math.ceil(Math.max(a.x,b.x))-x,h:Math.ceil(Math.max(a.y,b.y))-y};
    }
    function draw(op){
      if(op.mode==='crop'){crop=rectangle(op);return;}
      const ctx=canvas.getContext('2d');
      ctx.save();
      const {x,y,w,h}=rectangle(op);
      if(op.mode==='cover'){
        ctx.fillStyle='#191e2d';
        ctx.fillRect(x,y,w,h);
      }else if(op.mode==='blur'){
        // Два прохода ресэмплинга работают и в WebKit без CanvasFilter.
        const patch=node('canvas');
        patch.width=Math.max(1,Math.floor(w/14));patch.height=Math.max(1,Math.floor(h/14));
        const blur=patch.getContext('2d');
        blur.imageSmoothingEnabled=true;
        blur.imageSmoothingQuality='high';
        blur.drawImage(canvas,x,y,w,h,0,0,patch.width,patch.height);
        ctx.imageSmoothingEnabled=true;
        ctx.drawImage(patch,x,y,w,h);
        patch.width=patch.height=0;
      }else{
        const {a,b}=op;
        const l=Math.hypot(b.x-a.x,b.y-a.y);
        ctx.translate(a.x,a.y);
        ctx.rotate(Math.atan2(b.y-a.y,b.x-a.x));
        const line=Math.min(l/6,op.line);
        ctx.fillStyle=op.color;ctx.strokeStyle=op.color;ctx.lineWidth=line;ctx.lineCap='round';
        ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(l-line*2,0);ctx.stroke();
        ctx.beginPath();ctx.moveTo(l,0);ctx.lineTo(l-line*4,line*2);ctx.lineTo(l-line*4,-line*2);
        ctx.closePath();ctx.fill();
      }
      ctx.restore();
    }
    function sync(){
      layout();
      undo.disabled=!actions.length;
      redo.disabled=!future.length;
    }
    function paint(){
      const ctx=canvas.getContext('2d');
      ctx.clearRect(0,0,canvas.width,canvas.height);ctx.drawImage(image,0,0);
      crop={x:0,y:0,w:canvas.width,h:canvas.height};
      for (const op of actions) draw(op);
      sync();
    }
    function point(e){
      const bounds=page.getBoundingClientRect();
      return {x:crop.x+Math.min(crop.w,Math.max(0,(e.clientX-bounds.left)/scale)),
        y:crop.y+Math.min(crop.h,Math.max(0,(e.clientY-bounds.top)/scale))};
    }
    page.onpointerdown=e=>{
      if(!c.ready||drag||c.file||save.disabled||e.button!==0)return;
      e.preventDefault();
      const a=point(e);
      drag={a,b:a,mode,color,line:Math.max(3,4/scale),id:e.pointerId};
      page.setPointerCapture(e.pointerId);
    };
    page.onpointermove=e=>{
      if(!drag||drag.id!==e.pointerId)return;
      const a=drag.a,b=point(e);
      drag.b=b;
      const r=rectangle(drag);
      const arrow=mode==='arrow';
      const left=((arrow?a.x:r.x)-crop.x)*scale,top=((arrow?a.y:r.y)-crop.y)*scale;
      Object.assign(marker.style,{left:left+'px',top:top+'px',backgroundColor:arrow?color:'',
        width:(arrow?Math.hypot(b.x-a.x,b.y-a.y):r.w)*scale+'px',height:arrow?'4px':r.h*scale+'px',
        transform:arrow?'rotate('+Math.atan2(b.y-a.y,b.x-a.x)+'rad)':''});
      marker.hidden=false;
    };
    const stop=()=>{drag=null;marker.hidden=true;};
    page.onlostpointercapture=page.onpointercancel=stop;
    page.onpointerup=e=>{
      if(!drag||drag.id!==e.pointerId)return;
      const op=drag;op.b=point(e);stop();
      const r=rectangle(op);
      if (op.mode==='arrow'?Math.hypot(r.w,r.h)<6:Math.min(r.w,r.h)<3)return;
      if (actions.length>=64) return message(t('До 64 правок. Сохраните снимок.','Up to 64 edits. Save your image.'));
      actions.push(op);future.length=0;
      draw(op);sync();
    };
    function exportImage(destination){
      if(!c.ready||current!==c||c.file||save.disabled)return;
      stop();
      c.toInbox=destination===true;
      inbox.disabled=save.disabled=true;
      toolbar.inert=true;
      status.textContent=t('Подготовка PNG…','Preparing PNG…');
      const output=node('canvas');
      const {x,y,w,h}=crop;
      output.width=w;output.height=h;
      const fail=()=>message(t('Не удалось создать PNG до 24 МБ. Уменьшите область.','Could not create a PNG up to 24 MB. Crop the image.'));
      try {
        output.getContext('2d').drawImage(canvas,x,y,w,h,0,0,w,h);
        output.toBlob(blob=>{
          output.width=output.height=0;
          if(current!==c)return;
          if(!blob?.size || blob.size>24*1024*1024)return fail();
          c.file=blob;
          chunk({token});
        },'image/png');
      }catch{fail();}
    }
    toolbar.inert=true;
    image.onerror=()=>{if(current===c)message(t('Не удалось показать снимок.','Could not display the screenshot.'));};
    image.onload=()=>{
      if(current!==c)return;
      canvas.width=image.naturalWidth;
      canvas.height=image.naturalHeight;
      if(!canvas.getContext('2d'))return image.onerror();
      c.ready=true;
      toolbar.inert=false;
      inbox.disabled=save.disabled=false;
      paint();choose('arrow');
      c.observer=new ResizeObserver(layout);
      c.observer.observe(area);
    };
    image.src='data:image/png;base64,'+png;
  }
  function preview({png}){
    const label=t('Снимок из материалов','Saved screenshot');
    if(!show(label,'pv-photo pv-preview'))return;
    const image=node('img','work-preview');
    image.alt=label;
    image.src='data:image/png;base64,'+png;
    view.append(image);
  }
  return {start,preview,clear,chunk,message,active:()=>!!current};
}
