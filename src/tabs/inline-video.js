// На затронутой сборке WebKitGTK запрос сайта остаётся внутри вкладки.
// Развернуть само окно может только браузер (F11).
(() => {
  'use strict';
  let restore = null, current = null;
  const leave = () => { const fn = restore; restore = null; fn?.(); };
  function present(video, hint) {
    if (video && current === video && video.matches(":popover-open")) return true;
    if (!video?.isConnected || !video.videoWidth || !video.showPopover || video.hasAttribute('popover')) return false;
    leave();
    const controls = video.controls;
    const changes = {
      position:'fixed', top:'0', right:'0', bottom:'0', left:'0', width:'100vw', height:'100vh', 'max-width':'none', 'max-height':'none',
      'object-fit':'contain', 'background-color':'black', transform:'none', opacity:'1',
    };
    for (const edge of ['left','right','top','bottom']) {
      changes[`margin-${edge}`] = '0';
      changes[`padding-${edge}`] = '0';
      changes[`border-${edge}-width`] = '0';
    }
    const previous = [];
    let badge;
    current=video;
    const closed=()=>{ if (current===video && !video.matches(':popover-open')) leave(); };
    video.addEventListener('toggle', closed);
    restore = () => {
      current=null;
      video.removeEventListener('toggle',closed);
      badge?.remove();
      if (video.matches(':popover-open')) video.hidePopover();
      if (video.getAttribute('popover') === 'manual') video.removeAttribute('popover');
      if (!controls) video.controls = false;
      for (const [k,v,priority,applied] of previous) {
        if (video.style.getPropertyValue(k) === applied && video.style.getPropertyPriority(k) === 'important')
          video.style.setProperty(k,v,priority);
      }
    };
    try {
      for (const [k,value] of Object.entries(changes)) {
        const old = video.style.getPropertyValue(k), priority = video.style.getPropertyPriority(k);
        video.style.setProperty(k,value,'important');
        previous.push([k,old,priority,video.style.getPropertyValue(k)]);
      }
      video.controls = true;
      video.setAttribute('popover','manual');
      video.showPopover();
      if (hint) {
        badge = document.createElement('span');
        badge.setAttribute('popover','manual');
        badge.textContent = '⛶  F11    ·    ↩  Esc';
        badge.style.cssText = 'position:fixed;inset:20px auto auto 50%;transform:translateX(-50%);pointer-events:none;background:#19191ee8;color:white;border:0;border-radius:10px;padding:10px 18px;font:16px sans-serif;white-space:pre';
        document.documentElement.append(badge);
        badge.showPopover();
        setTimeout(() => badge.remove(), 3000);
      }
      return true;
    } catch { leave(); return false; }
  }
  function playing() {
    return [...document.querySelectorAll('video')].filter(v => {
      const r = v.getBoundingClientRect();
      return !v.paused && !v.ended && r.width >= Math.min(320, innerWidth/2) && r.height >= 120 &&
        r.right>0 && r.bottom>0 && r.left<innerWidth && r.top<innerHeight;
    }).sort((a,b)=>b.clientWidth*b.clientHeight-a.clientWidth*a.clientHeight)[0];
  }
  // Никакого канала к нативным командам. Вложенные фреймы не получают права
  // менять состояние окна, а системный Fullscreen API остаётся недоступным.
  Object.defineProperty(window, '__silqoInlineVideo', {value:on=>{
    if (!on) leave();
    else if (!restore) present(playing(),false);
  }});
  addEventListener('keydown', e=>{ if (e.key==='Escape') leave(); }, true);
  addEventListener('pagehide',leave);
  document.addEventListener('visibilitychange',()=>{ if (document.hidden) leave(); });
  // При отключённом API WebKitGTK убирает методы из прототипов. Возвращаем
  // только показ видео в области вкладки, без имитации системного режима.
  let interaction = -1;
  for (const event of ['pointerup','click','keydown']) addEventListener(event,e=>{
    if (e.isTrusted) interaction=performance.now();
  },true);
  function requestFullscreen() {
    const active = navigator.userActivation?.isActive ?? (interaction>=0 && performance.now()-interaction<800);
    if (active && this instanceof Element) {
      const video = this instanceof HTMLVideoElement ? this : this.querySelector('video');
      if (video && present(video,true)) return Promise.resolve();
    }
    return Promise.reject(new TypeError('Fullscreen unavailable'));
  }
  for (const name of ['requestFullscreen','webkitRequestFullscreen','webkitRequestFullScreen']) {
    const own=Object.getOwnPropertyDescriptor(Element.prototype,name);
    if (!own || own.configurable) Object.defineProperty(Element.prototype,name,{configurable:true,writable:true,value:requestFullscreen});
  }
  for (const name of ['exitFullscreen','webkitExitFullscreen','webkitCancelFullScreen']) {
    const own=Object.getOwnPropertyDescriptor(Document.prototype,name);
    if (!own || own.configurable) Object.defineProperty(Document.prototype,name,{configurable:true,writable:true,value:()=>{
      leave();
      return Promise.resolve();
    }});
  }
})();
