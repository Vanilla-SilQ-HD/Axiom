(() => {
  const root=document.querySelector('article')||document.querySelector('main,[role=main]')||document.body;
  if(!root)return null;
  const skip='nav,aside,script,style,button,form,input,textarea,select,iframe,canvas,svg,noscript,template,footer,[hidden],[inert],[aria-hidden=true],[contenteditable]:not([contenteditable=false]),[role=navigation],[role=textbox],[role=dialog]';
  const tags='h1,h2,h3,h4,h5,h6,blockquote,p,pre,li,figcaption,dt,dd,div,section,td';
  const blocks=[];
  let left=185000,visits=0,clipped=false;
  let parent=null,parts=[],length=0;
  function flush() {
    const tag=parent?.tagName?.toLowerCase()||'p';
    const kind=['h1','h2','h3','pre','blockquote','li'].includes(tag)?tag:'p';
    const value=parts.join('').replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/g,'').trim();
    if(value)blocks.push([kind,kind==='pre'?value:value.replace(/\s+/g,' ')]);
    parts=[];length=0;
  }
  const walk=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);
  for(let n=walk.nextNode();n;n=walk.nextNode()) {
    if(++visits>22000||blocks.length>=1398||left<=0){clipped=true;break;}
    const el=n.parentElement;
    if(!el||el.closest(skip)||!el.getClientRects().length||getComputedStyle(el).visibility!=='visible')continue;
    const next=el.closest(tags)||root;
    if(next!==parent){flush();parent=next;}
    const str=n.nodeValue||'';
    const max=Math.min(15000,left);
    let slice=str.slice(0,max);
    if(/[\ud800-\udbff]$/.test(slice))slice=slice.slice(0,-1);
    if(slice.length<str.length)clipped=true;
    if(length+slice.length>15000)flush();
    left-=slice.length;
    parts.push(slice);length+=slice.length;
  }
  flush();
  return {blocks,clipped};
})()
