'use strict';
// Plays a recording between two moments. Frigate can send that part as one file, but then nobody
// knows how long it is until all of it has arrived. So this asks for the list of its pieces: the
// length is known at once, only the pieces near the shown moment are loaded, and a new choice
// stops everything that the one before still loads.

/** The first list: where the second one is, and what the video is made of */
function readMaster(text){
  const lines=text.split(/\r?\n/).map(l=>l.trim()),i=lines.findIndex(l=>l.startsWith('#EXT-X-STREAM-INF'));
  const list=i<0?'':lines.slice(i+1).find(l=>l&&!l.startsWith('#'))||'',codecs=i<0?'':(/CODECS="([^"]+)"/.exec(lines[i])||[])[1]||'';
  return list&&codecs?{list,codecs}:null;
}
/** The second list: the beginning that every piece needs, and the pieces with their times */
function readPieces(text){
  const pieces=[];let begin='',long=0,at=0;
  for(const line of text.split(/\r?\n/).map(l=>l.trim())){
    if(line.startsWith('#EXT-X-MAP'))begin=(/URI="([^"]+)"/.exec(line)||[])[1]||'';
    else if(line.startsWith('#EXTINF:'))long=parseFloat(line.slice(8))||0;
    else if(line&&!line.startsWith('#')&&long){pieces.push({name:line,from:at,to:at+long});at+=long;long=0}
  }
  return {begin,pieces,length:at};
}
const AHEAD=25,BEHIND=30;   // seconds of video that are kept around the shown moment
/** The piece to load next, or -1. `there` are the parts that are loaded: [[from,to]]. Pieces in
    `short` were loaded and are shorter than the list says. */
function nextPiece(pieces,there,at,short=new Set()){
  const has=t=>there.some(([a,b])=>a<=t+.3&&b>t+.3);
  return pieces.findIndex((p,i)=>p.to-.4>at&&p.from<at+AHEAD&&!short.has(i)&&!has(Math.max(p.from,at)));
}
/** From a little before a sighting to a little after it, and never more than `most` seconds */
function around(from,to,now,most=600){
  const a=Math.floor(from)-5,b=Math.ceil(Math.min((to||now)+5,now));
  return [a,Math.max(a+6,Math.min(b,a+most))];
}

/** play(video,camera,from,to,{bad}) starts, and gives back the function that ends it */
function play(v,camera,from,to,{bad=()=>{}}={}){
  const base=`/camera/hls/${encodeURIComponent(camera)}/${from}/${to}/`,file=`/camera/film/${encodeURIComponent(camera)}/${from}/${to}`;
  const stopper=new AbortController(),Source=window.ManagedMediaSource||window.MediaSource;let over=false,url='',timer=0;
  const end=()=>{if(over)return;over=true;stopper.abort();v.pause();v.onerror=v.onseeking=null;clearInterval(timer);v.removeAttribute('src');v.load();if(url)URL.revokeObjectURL(url)};
  const fail=()=>{if(over)return;end();bad()};
  const go=src=>{v.onerror=fail;v.src=src;v.play().catch(()=>{})};
  const get=async(name,kind)=>{const r=await fetch(base+name,{signal:stopper.signal});if(!r.ok)throw Error(r.status);return r[kind]()};
  (async()=>{
    // Safari reads such lists by itself.
    if(!Source&&v.canPlayType('application/vnd.apple.mpegurl'))return go(base+'master.m3u8');
    const master=readMaster(await get('master.m3u8','text')),type=master&&`video/mp4; codecs="${master.codecs}"`;
    if(!master||!Source?.isTypeSupported(type))return over||go(file);   // the browser may know more than it says
    const {begin,pieces,length}=readPieces(await get(master.list,'text'));if(over)return;
    if(!pieces.length)throw Error('empty');
    const source=new Source();if(window.ManagedMediaSource)v.disableRemotePlayback=true;
    v.onerror=fail;url=v.src=URL.createObjectURL(source);v.play().catch(()=>{});
    await new Promise(r=>source.addEventListener('sourceopen',r,{once:true}));if(over)return;
    source.duration=length;
    const buffer=source.addSourceBuffer(type),there=()=>{const b=buffer.buffered;return Array.from({length:b.length},(_,i)=>[b.start(i),b.end(i)])};
    const turn=f=>new Promise((r,no)=>{buffer.onupdateend=r;buffer.onerror=no;f()});
    if(begin){const b=await get(begin,'arrayBuffer');if(over)return;await turn(()=>buffer.appendBuffer(b))}
    let loading=false;const short=new Set();
    const more=async()=>{
      if(loading||over)return;loading=true;
      try{
        for(let i;!over&&(i=nextPiece(pieces,there(),v.currentTime,short))>=0;){
          const b=await get(pieces[i].name,'arrayBuffer');if(over)return;
          if(v.currentTime>BEHIND&&there().some(([a])=>a<v.currentTime-BEHIND)){await turn(()=>buffer.remove(0,v.currentTime-BEHIND));const t=there();for(const k of short)if(!t.some(([a,z])=>a<pieces[k].to&&z>pieces[k].from))short.delete(k)}
          await turn(()=>buffer.appendBuffer(b));
          short.add(i);
        }
        if(over)return;
        // Between two pieces a moment can be missing: go on behind it.
        const at=v.currentTime,parts=there(),next=parts.find(([a])=>a>at&&a<at+3);
        if(next&&!parts.some(([a,b])=>a<=at&&b>at+.1))v.currentTime=next[0]+.01;
        if(short.has(pieces.length-1)&&parts.at(-1)?.[1]>pieces.at(-1).from&&source.readyState==='open')source.endOfStream();
      }catch(e){if(e.name!=='AbortError')fail()}finally{loading=false}
    };
    v.onseeking=()=>{const t=there();for(const i of short)if(!t.some(([a,b])=>a<pieces[i].to&&b>pieces[i].from))short.delete(i);more()};
    timer=setInterval(more,500);await more();
  })().catch(e=>{if(e.name!=='AbortError')fail()});
  return end;
}
