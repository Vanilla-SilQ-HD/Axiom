// Called once for the top-level source. Do not send text via the URL, page
// history, form fields or a search service. Give lazy articles time to render.
((source, quote) => {
  'use strict';
  if (window !== window.top || location.href !== source) return;
  const needle=quote.trim().replace(/\s+/gu,' ');
  if (!needle) return;
  const skip='script,style,noscript,template,textarea,input,option,button,[contenteditable],[hidden],[aria-hidden="true"]';
  const user=()=>{stopped=true;};
  let stopped=false;
  const events=['pointerdown','keydown','wheel','touchstart','pagehide'];
  for(const name of events)window.addEventListener(name,user,true);
  function finish(){for(const name of events)window.removeEventListener(name,user,true);}
  function reveal(){
    if(!document.body)return false;
    const walker=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);
    let node,prev,scanned=0,length=0,space=false;
    const chunks=[],spans=[];
    while((node=walker.nextNode())&&++scanned<=30000&&length<1000000){
      const p=node.parentElement;
      if(!p||p.closest(skip))continue;
      if(!node.data.trim()){space=true;continue;}
      if(p.getClientRects().length===0)continue;
      const block=p.closest('p,li,h1,h2,h3,h4,h5,h6,div,blockquote,pre,td,section,article');
      const raw=node.data.slice(0,1000000-length);
      if(length&&(space||prev!==block||/^\s/u.test(raw))) {chunks.push(' ');length++;}
      const text=raw.trim().replace(/\s+/gu,' ');
      spans.push({node,start:length,end:length+text.length});
      chunks.push(text);length+=text.length;
      space=/\s$/u.test(raw);prev=block;
    }
    const start=chunks.join('').indexOf(needle);
    if(start===-1)return false;
    function point(pos){
      const span=spans.find(s=>s.start<=pos&&pos<s.end);
      if(!span)return;
      const raw=span.node.data;
      let i=raw.length-raw.trimStart().length,n=span.start;
      while(i<raw.length&&n<pos){
        if(/\s/u.test(raw[i++]))while(i<raw.length&&/\s/u.test(raw[i]))i++;
        n++;
      }
      return [span.node,i];
    }
    const a=point(start),b=point(start+needle.length-1);
    if(!a||!b)return false;
    const range=document.createRange(),selection=window.getSelection();
    range.setStart(...a);range.setEnd(b[0],b[1]+1);
    if(!selection||!range.getClientRects().length)return false;
    selection.removeAllRanges();selection.addRange(range);
    const rect=range.getBoundingClientRect();
    a[0].parentElement.scrollIntoView({block:'center',behavior:'instant'});
    if(rect.height<innerHeight)window.scrollBy(0,range.getBoundingClientRect().top-innerHeight/3);
    return true;
  }
  const delays=[220,540,1250,2200];
  function tryAgain(){
    try{
      if(stopped||location.href!==source||reveal()||!delays.length)return finish();
      setTimeout(tryAgain,delays.shift());
    }catch{finish();}
  }
  tryAgain();
})
