// Главный документ. Обработчики управляют только страницей, без IPC и доступа к данным Silqo.
(() => {
  const off='silqo:stopMouseGestures';
  window.dispatchEvent(new Event(off));
  const ctl=new AbortController(), options={capture:true,signal:ctl.signal};
  let drag, skipClick=0;
  addEventListener(off,()=>ctl.abort(),options);
  addEventListener('blur',()=>{drag=null;},options);
  addEventListener('mousedown',e=>{
    drag=null;
    if(!e.isTrusted || e.ctrlKey || e.shiftKey || e.metaKey || e.defaultPrevented) return;
    if(e.button!==1 && !(e.button===0 && e.altKey))return;
    if(e.composedPath().some(el=>el.isContentEditable||
       el.matches?.('a,button,input,textarea,select,iframe,canvas,video,audio,summary,[role=button],[role=textbox],[draggable=true]')))return;
    drag={x:e.clientX,y:e.clientY,button:e.button};
    e.preventDefault();
  },options);
  addEventListener('mouseup',e=>{
    if(!e.isTrusted||!drag)return;
    const {x,y,button}=drag;drag=null;
    if(e.button!==button)return;
    const dx=e.clientX-x,dy=e.clientY-y,ax=Math.abs(dx),ay=Math.abs(dy);
    if(Math.max(ax,ay)<65||Math.min(ax,ay)*1.6>Math.max(ax,ay))return;
    e.preventDefault();
    skipClick=performance.now()+150;
    if(ax>ay){if(dx<0)history.back();else history.forward();}
    else scrollTo({top:dy<0?0:document.scrollingElement?.scrollHeight||0,behavior:'instant'});
  },options);
  for(const name of ['click','auxclick'])addEventListener(name,e=>{
    if(e.isTrusted&&performance.now()<skipClick){skipClick=0;e.stopImmediatePropagation();e.preventDefault();}
  },options);
})();
