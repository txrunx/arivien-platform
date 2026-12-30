'use strict';
// The screen for everybody: overview, live pictures, alerts, reports, questions.
// setup.js adds the pages for administrators.
const $=id=>document.getElementById(id);
/** h('p',{class:'x',onclick:f},'text',node): text is always text, never HTML */
function h(tag,props,...kids){
  const e=tag==='svg'||h.svg?document.createElementNS('http://www.w3.org/2000/svg',tag):document.createElement(tag);
  for(const [k,v] of Object.entries(props||{})){
    if(v==null||v===false)continue;
    if(k.startsWith('on'))e[k]=v;else if(k==='value'||k==='checked'||k==='disabled'||k==='srcObject')e[k]=v;else e.setAttribute(k,v===true?'':v);
  }
  e.append(...kids.flat(9).filter(x=>x!=null&&x!==false&&x!==''));return e;
}
const svg=(tag,props,...kids)=>{h.svg=true;try{return h(tag,props,...kids)}finally{h.svg=false}};
const shapes={eye:'M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12zM12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z',home:'M3 11 12 4l9 7M5 10v10h14V10M10 20v-6h4v6',live:'M3 7h11a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H3zM16 11l5-3v8l-5-3',bell:'M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 21h4',chart:'M4 20V4M4 20h16M8 16v-5M12 16V7M16 16v-3',ask:'M4 5h16v11H9l-5 4zM9 10h6',place:'M4 21V8l8-5 8 5v13zM9 21v-6h6v6',area:'M4 6 14 4l6 7-3 9-11-2zM4 6l2 12',phone:'M8 3h8a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM11 18h2',house:'M3 11 12 4l9 7M6 9v11h12V9M9 14a3 3 0 0 1 6 0M12 14v3',users:'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 6M18 14a6.5 6.5 0 0 1 3.5 6',gear:'M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4',out:'M10 4H5v16h5M14 8l4 4-4 4M18 12H9',video:'M4 5h16v14H4zM10 9l5 3-5 3z',menu:'M4 7h16M4 12h16M4 17h16',check:'M5 12l5 5 9-10',plus:'M12 5v14M5 12h14',x:'M6 6l12 12M18 6 6 18',moon:'M20 14A8 8 0 1 1 10 4a6.5 6.5 0 0 0 10 10z',back:'M15 5l-7 7 7 7',next:'M9 5l7 7-7 7',undo:'M9 7 4 12l5 5M4 12h10a5 5 0 0 1 0 10h-3',save:'M12 4v11M7 11l5 5 5-5M5 20h14',key:'M14 10a4 4 0 1 0-3.5 4L13 14h2v-2h2v-2h3V7h-3z'};
const icon=n=>svg('svg',{class:'i',viewBox:'0 0 24 24','aria-hidden':'true'},svg('path',{d:shapes[n]}));

async function api(path,body,method){
  let r;
  try{r=await fetch(path,body===undefined&&!method?{}:{method:'POST',headers:{'Content-Type':'application/json','X-Arivien-Action':'1'},body:JSON.stringify(body||{})})}
  catch{throw Object.assign(Error('No connection to Arivien.'),{net:true})}
  if(r.status===401){location.href='/login?to=/'+encodeURIComponent(location.hash);throw Error('Sign in first.')}
  let v;try{v=await r.json()}catch{throw Object.assign(Error(r.status>=500?'Arivien is starting again. Please wait a moment.':'Arivien gave no answer.'),{net:true})}
  if(!r.ok)throw Object.assign(Error(v.error||'It did not work.'),{status:r.status,problems:v.problems||[]});
  return v;
}
function toast(text){$('toast').textContent=text;clearTimeout(toast.t);toast.t=setTimeout(()=>$('toast').textContent='',6000)}
const plain=s=>s?String(s).replaceAll('_',' '):'';
const upper=s=>s?s.charAt(0).toUpperCase()+s.slice(1):'';
const clock=t=>new Date(t*1000).toLocaleString([],{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
const many=(n,one,more)=>n+' '+(n===1?one:more||one+'s');
function ago(t){const m=Math.round((Date.now()/1000-t)/60);return m<1?'just now':m<60?m+' min ago':m<1440?Math.round(m/60)+' h ago':many(Math.round(m/1440),'day')+' ago'}
const stay=s=>s<90?many(Math.round(s),'second'):many(Math.round(s/60),'minute');
const pill=(text,kind)=>h('span',{class:'pill '+(kind||'')},text);
const btn=(text,onclick,cls,ic)=>h('button',{type:'button',class:'btn '+(cls||''),onclick},ic&&icon(ic),text);
const link=(text,href,cls,ic)=>h('a',{class:'btn '+(cls||''),href},ic&&icon(ic),text);
const head=(title,sub,...right)=>h('div',{class:'head'},h('div',{},h('h1',{},title),sub&&h('p',{},sub)),...right);
/** Runs something slow behind a button and shows its error in the toast */
async function busy(b,text,f){const was=[...b.childNodes];b.disabled=true;b.textContent=text;try{return await f()}catch(e){toast(e.message)}finally{b.disabled=false;b.replaceChildren(...was)}}
function dialog(content,wide){const d=$('dialog');d.className=wide?'wide':'';d.replaceChildren(...[content].flat());d.onclick=e=>{if(e.target===d)d.close()};d.showModal();return d}
function confirmBox(title,text,go,f){dialog([h('h2',{},title),h('p',{},text),h('div',{class:'end'},btn('Cancel',()=>$('dialog').close()),btn(go,()=>{$('dialog').close();f()},'bad'))])}

// What everybody may know: names of cameras and areas, and how things are.
let site={cameras:[]},status={},alerts={waiting:0};
const isAdmin=()=>site.role==='admin';
const areaName=id=>{for(const c of site.cameras)for(const a of c.areas)if(a.id===id)return a.name;return upper(plain(id))};
const cameraOf=id=>site.cameras.find(c=>c.id===id);
const cameraName=id=>cameraOf(id)?.name||upper(plain(id));

const pages={};let leave=null,current='';
function route(){
  const [name='',...rest]=location.hash.replace(/^#\/?/,'').split('/').map(decodeURIComponent);
  if(leave){leave();leave=null}
  $('side').classList.remove('open');$('menu').setAttribute('aria-expanded',false);
  const key=name==='setup'?'setup/'+(rest.shift()||'place'):name;current=key;
  const page=pages[key]||pages[''];
  if(key.startsWith('setup')&&!isAdmin()){$('main').replaceChildren(head('Settings'),h('div',{class:'panel empty'},h('b',{},'Only an administrator can change settings'),'Ask the person who set up Arivien.'));return menu()}
  const box=h('div');$('main').replaceChildren(box);window.scrollTo(0,0);
  Promise.resolve(page(box,...rest)).catch(e=>box.replaceChildren(h('div',{class:'panel empty'},h('b',{},'This page did not load'),e.message,h('br'),btn('Try again',route))));
  menu();
}
function menu(){
  const a=(href,ic,text,n)=>{const on=current===href||(href==='setup/cameras'&&current==='setup/camera');return h('a',{href:'#/'+href,'aria-current':on&&'page'},icon(ic),text,n?h('span',{class:'n'},n):null)};
  $('nav').replaceChildren(a('','home','Overview'),a('live','live','Live'),a('alerts','bell','Alerts',alerts.waiting),a('reports','chart','Reports'),a('ask','ask','Ask'),
    a('video','video','Recordings'),a('app','phone','App'),
    ...isAdmin()?[h('h2',{},'Settings'),a('setup/place','place','This place'),a('setup/cameras','live','Cameras'),a('setup/areas','area','Areas'),a('setup/phone','phone','Phone alerts'),a('setup/home','house','Home Assistant'),a('setup/users','users','Users'),a('setup/views','eye','Who looked'),a('setup/system','gear','System')]:[]);
  $('site').textContent=site.site||'';$('topname').textContent=site.site||'Arivien';
  $('me').replaceChildren(h('a',{href:'#/account'},icon('key'),h('span',{},site.person,h('small',{},({admin:'administrator',guard:'answers alerts',viewer:'looks only'}[site.role]||'')))),
    btnPlain('moon','Light or dark',()=>{const dark=matchMedia('(prefers-color-scheme:dark)').matches,now=localStorage.look||(dark?'dark':'light');look(now==='dark'?'light':'dark')}),
    btnPlain('out','Sign out',async()=>{try{await messagesOff()}catch(e){if(e.net)return toast(e.message)}await api('/login/out',{});location.href='/login'}));
  document.title=(alerts.waiting?'('+alerts.waiting+') ':'')+(site.site?site.site+' - ':'')+'Arivien';
}
const btnPlain=(ic,text,onclick)=>h('button',{type:'button',onclick},icon(ic),text);
function look(v){localStorage.look=v;document.documentElement.style.colorScheme=v}
if(localStorage.look)look(localStorage.look);

// ---- live pictures ----
const words={live:'Live',starting:'Starting',failing:'No picture',off:'Switched off'};
const statePill=s=>pill(words[s]||'Starting',{live:'ok',failing:'bad',starting:'warn'}[s]);
/** Areas drawn over a picture of w x h that keeps its shape inside its box */
function overlay(areas){
  const o=svg('svg',{class:'over',preserveAspectRatio:'none'});let shape=null;
  const place=()=>{
    const W=o.parentNode?.clientWidth,H=o.parentNode?.clientHeight;if(!shape||!W)return;
    const k=Math.min(W/shape[0],H/shape[1]),x=shape[0]*k,y=shape[1]*k;o.setAttribute('viewBox',`0 0 ${x} ${y}`);
    Object.assign(o.style,{width:x+'px',height:y+'px',left:(W-x)/2+'px',top:(H-y)/2+'px'});
    o.replaceChildren(...areas.map(a=>svg('polygon',{class:a.kind+(resting(a.id)?' rests':''),points:a.points.map(p=>p[0]*x+','+p[1]*y).join(' ')})),...labels(areas,x,y,38));
  };
  const watch=new ResizeObserver(place);requestAnimationFrame(()=>o.parentNode&&watch.observe(o.parentNode));
  o.shape=(w,h)=>{shape=[w,h];place()};return o;
}
const resting=id=>(status.paused||[]).includes(id);
/** Names of areas, each at the top of its area and never two on one place */
function labels(areas,W,H,top=8){
  const used=[];
  return areas.filter(a=>a.points.length).sort((a,b)=>Math.min(...a.points.map(p=>p[1]))-Math.min(...b.points.map(p=>p[1]))).map(a=>{
    const name=a.name+(resting(a.id)?' (open now)':''),w=name.length*8+16;
    const x=Math.max(8,Math.min(Math.min(...a.points.map(p=>p[0]))*W+8,W-w));let y=Math.max(top+16,Math.min(...a.points.map(p=>p[1]))*H+22);
    while(used.some(u=>Math.abs(u.y-y)<20&&x<u.x+u.w&&u.x<x+w))y+=21;
    used.push({x,y,w});return svg('text',{x,y:Math.min(y,H-8)},name);
  });
}

// Live video comes over one open connection from the recorder (go2rtc in Frigate). Where the
// browser or the camera cannot do that, single pictures follow each other instead.
const formats=['avc1.640029','avc1.64002A','avc1.640033','avc1.4D4029','avc1.42E01E','hvc1.1.6.L153.B0'];
function film(name,on){
  const Source=window.ManagedMediaSource||window.MediaSource;if(!Source)return null;
  const v=h('video',{muted:true,autoplay:true,playsinline:true,disableremoteplayback:true}),source=new Source(),line=[];v.muted=true;
  let socket,buffer,over=false,shown=false;
  const end=why=>{if(over)return;over=true;clearTimeout(late);clearInterval(near);if(socket)socket.onclose=null;socket?.close();URL.revokeObjectURL(v.src);v.removeAttribute('src');v.load();if(why)on.end(shown)};
  const late=setTimeout(()=>shown||end(true),9000);
  const feed=()=>{if(!buffer||buffer.updating||over)return;try{
    const b=buffer.buffered,to=b.length?b.end(b.length-1):0;
    if(b.length&&to-b.start(0)>40)return buffer.remove(0,to-15);
    if(line.length)buffer.appendBuffer(line.shift());
  }catch{end(true)}};
  // What is shown must be now: after a pause the player jumps to the newest picture.
  const near=setInterval(()=>{const b=v.buffered;if(!b.length)return;const behind=b.end(b.length-1)-v.currentTime;if(behind>3)v.currentTime=b.end(b.length-1)-.3;else v.playbackRate=behind>1?1.1:1;if(v.paused)v.play().catch(()=>{})},1000);
  source.addEventListener('sourceopen',()=>{
    if(over)return;
    socket=new WebSocket((location.protocol==='http:'?'ws://':'wss://')+location.host+'/camera/stream/'+encodeURIComponent(name));socket.binaryType='arraybuffer';
    socket.onopen=()=>socket.send(JSON.stringify({type:'mse',value:formats.filter(f=>Source.isTypeSupported('video/mp4; codecs="'+f+'"')).join()}));
    socket.onclose=()=>end(true);
    socket.onmessage=e=>{
      if(typeof e.data!=='string'){line.push(e.data);if(line.length>200)return end(true);return feed()}
      const m=JSON.parse(e.data);if(m.type==='error')return end(true);
      if(m.type==='mse'&&!buffer)try{buffer=source.addSourceBuffer(m.value);buffer.mode='segments';buffer.addEventListener('updateend',feed);feed()}catch{end(true)}
    };
  },{once:true});
  v.onloadeddata=()=>{shown=true;on.shape(v.videoWidth,v.videoHeight);on.good()};v.ontimeupdate=()=>on.good();v.onerror=()=>end(true);
  if(window.ManagedMediaSource)v.disableRemotePlayback=true;
  v.src=URL.createObjectURL(source);v.play().catch(()=>{});
  return {el:v,stop:()=>end(false)};
}
/** The live picture of camera c. on.shape(w,h), on.good() for each new picture, on.bad() */
function view(c,{boxes=false,large=false,on}){
  const el=h('div',{class:'media'});let now=null,gone=false,seen=false,ways=[],tries=0,visible=true,timer=0;
  const begin=()=>{ways=boxes||tries>2?[]:[...large&&c.large?[c.id+'--large']:[],c.id];go()};
  const stop=()=>{clearTimeout(timer);now?.stop();now=null};
  function go(){
    stop();if(gone||!visible||document.hidden)return;
    const way=ways.shift();
    if(way){const f=film(way,{...on,good:()=>{if(f.el.className){f.el.className='';el.replaceChildren(f.el)}on.good()},end:played=>{now=null;if(!played)f.el.remove();if(played){tries=0;timer=setTimeout(begin,1000)}else{if(!ways.length)tries++;go()}}});if(f){now=f;f.el.className='soon';el.append(f.el);return}return go()}
    // Pictures for now. Perhaps the camera was only starting, so video is tried again later.
    let on_=true;const again=boxes?0:setTimeout(()=>{tries=0;begin()},90000);now={stop:()=>{on_=false;clearTimeout(again)}};
    const next=async()=>{
      if(!on_)return;
      const img=h('img',{alt:'Live picture of '+c.name,src:'/camera/live/'+encodeURIComponent(c.id)+'?t='+Date.now()});
      try{await img.decode();if(!on_)return;el.replaceChildren(img);on.shape(img.naturalWidth,img.naturalHeight);on.good();timer=setTimeout(next,150)}
      catch{if(!on_)return;on.bad?.();timer=setTimeout(next,2500)}
    };
    next();
  }
  const eye=new IntersectionObserver(e=>{const is=e.at(-1).isIntersecting;if(is===visible&&now)return;visible=is;is?begin():stop()});
  const hide=()=>document.hidden?stop():begin();document.addEventListener('visibilitychange',hide);
  const finish=()=>{gone=true;stop();eye.disconnect();document.removeEventListener('visibilitychange',hide);clearInterval(alive)};
  const alive=setInterval(()=>{if(el.isConnected)seen=true;else if(seen)finish()},1000);
  eye.observe(el);begin();return {el,stop:finish};
}
function camera(c,{areas=false,boxes=false,open=true}={}){
  const why=h('div',{class:'why',hidden:true}),pic=h('div',{class:'pic'}),drawn=areas&&overlay(c.areas);
  const f=h(open?'button':'div',{class:'cam',type:open&&'button','aria-label':open&&'Show '+c.name+' large',onclick:open&&(()=>dialog([camera(c,{areas:true,boxes,open:false}),h('div',{class:'end'},btn('Close',()=>$('dialog').close()))],true))},pic,h('span',{class:'name'},c.name),why);
  let good=0,since=Date.now(),seen=false;
  const state=()=>{const s=status.cameras?.[c.id],off=!c.enabled||Date.now()-Math.max(good,since)>8000;f.classList.toggle('off',off||!good);why.hidden=!off&&!(s==='starting'&&!good);why.textContent=!c.enabled?'Switched off':s==='starting'||s===undefined?'The camera is starting':'No picture. Is the camera on and connected?'};
  if(c.enabled)pic.append(view(c,{boxes,large:!open,on:{shape:(w,x)=>drawn&&drawn.shape(w,x),good:()=>{const first=!good;good=Date.now();if(first)state()},bad:()=>{since=0;state()}}}).el);
  if(drawn)pic.append(drawn);
  state();const t=setInterval(()=>{if(f.isConnected)seen=true;else if(seen)return clearInterval(t);if(!document.hidden)state()},2000);
  return f;
}
const noCameras=()=>h('div',{class:'panel empty'},h('b',{},'No camera yet'),isAdmin()?'Add your first camera. It takes about two minutes.':'An administrator can add cameras.',isAdmin()&&h('div',{},link('Add a camera','#/setup/camera/new','go','plus')));
pages.live=box=>{
  let areas=localStorage.areas!=='0',boxes=false,size=localStorage.size||'420';
  const grid=h('div',{class:'cams'}),draw=()=>{grid.style.setProperty('--w',size+'px');grid.replaceChildren(...site.cameras.map(c=>camera(c,{areas,boxes})))};
  const sizes=h('div',{class:'seg',role:'group','aria-label':'Size'},[['320','Small'],['420','Medium'],['760','Large']].map(([v,t])=>h('button',{type:'button','aria-pressed':String(v===size),onclick:e=>{size=localStorage.size=v;sizes.querySelectorAll('button').forEach(b=>b.setAttribute('aria-pressed',b===e.target));draw()}},t)));
  box.append(head('Live',many(site.cameras.length,'camera'),h('label',{class:'check'},h('input',{type:'checkbox',checked:areas,onchange:e=>{areas=e.target.checked;localStorage.areas=areas?'1':'0';draw()}}),'Areas'),h('label',{class:'check',title:'Shows frames around people and things. The picture then moves a little less smoothly.'},h('input',{type:'checkbox',onchange:e=>{boxes=e.target.checked;draw()}}),'What the cameras recognise'),sizes),site.cameras.length?grid:noCameras());
  if(site.cameras.length)draw();
};

// ---- alerts ----
const reasons={high_risk_event:'This kind of event always needs a person.',policy_unavailable:'The rules for tools could not be read.',summary_without_source:'The assistant did not name its source.',budget_exhausted:'The assistant reached its limit and stopped.',agent_failed:'The assistant did not work.',rejected_too_often:'The assistant did not find an allowed way.',validator_unavailable:'The rule check did not answer.',agent_asks_a_person:'The assistant asks you to look.',policy_asks_a_person:'The rules ask for a person.',shapes:'The alert broke a rule.',denied_tool:'The assistant asked for a forbidden tool.',policy_for_other_semantics:'The settings changed, and the rules were not checked for them yet.',picture_shows:'A word in the picture text needs a look.'};
const heldWhy={semantic_shapes:'the rule check refused it or did not answer',known_zone:'its area is not in the settings',min_score:'the camera gave no score',rules_available:'the settings could not be read',decision_stored:'the decision could not be saved'};
const outcome={ran:'done',rejected:'rejected',failed:'failed',denied:'forbidden',waits_for_approval:'waits for you'};
const unknown={zone_history:'earlier events here',related_events:'other cameras',redacted_snapshot:'the picture',search_events:'similar events',search_history_summary:'the last days',ask_site_docs:'the site rules'};
const tools={zone_history:'Looked up earlier events here',related_events:'Looked at other cameras',redacted_snapshot:'Looked at the blurred picture',search_history_summary:'Read the summary of the last days',ask_site_docs:'Read the site rules',annotate_event:'Wrote a note',create_ticket:'Ticket',search_events:'Searched for similar events',send_notification:'Wanted to send a plain message',request_human_review:'Asked for a person'};
const nothing={waiting:['Nothing needs you','New alerts appear here by themselves.'],decided:['No answers yet','Alerts that you answer are kept here.'],information:['Nothing to report','Events that need no answer appear here.']};
const where=a=>[areaName(a.zone),cameraName(a.camera)].filter(Boolean).join(', ');
const eventId=a=>a.alert_id.split(':')[0];
const thumb=a=>{const t=h('div',{class:'thumb'});if(a.picture)t.append(h('img',{loading:'lazy',alt:'',src:'/camera/blurred/'+encodeURIComponent(eventId(a)),onerror:e=>e.target.replaceWith(icon('live'))}));else t.append(icon('live'));return t};
const item=(x,href,on)=>h('a',{class:'item',href,'aria-current':on&&'true'},thumb(x.alert),h('div',{},h('b',{},x.title),h('small',{},where(x.alert)),h('small',{},clock(x.alert.started_at||x.alert.created_at)+', '+ago(x.alert.created_at),x.answer?', '+(x.answer.verdict==='approved'?'real':'false alarm'):'',x.ticket?', ticket '+x.ticket.id+(x.ticket.open?' open':' closed'):'')));
function facts(rows){return h('dl',{class:'facts'},rows.filter(r=>r[1]).flatMap(([k,v])=>[h('dt',{},k),h('dd',{},v)]))}
const last=s=>s?plain(String(s).split(/[#/]/).pop()):'';
function shot(a){
  const id=encodeURIComponent(eventId(a)),box=h('div',{class:'shot'}),row=h('div',{class:'row'});
  let halt=null;
  const show=clear=>{
    halt?.();halt=null;
    const img=h('img',{alt:(clear?'Clear':'Blurred')+' picture of what the camera saw',src:'/camera/'+(clear?'photo/':'blurred/')+id});
    img.onerror=()=>{if(clear){show(false);toast('There is no clear picture any more.')}else box.remove()};
    row.replaceChildren(h('button',{type:'button',class:'btn',onclick:()=>show(!clear)},clear?'Blur again':'Show clear picture'),cameraOf(a.camera)?.record?h('button',{type:'button',class:'btn',onclick:film},'Play video'):'');
    box.replaceChildren(img,row);
  };
  const film=()=>{
    const v=h('video',{controls:true,playsinline:true}),begun=a.started_at||a.created_at,[from,to]=around(begun,begun+(a.duration_s||0)+5,Date.now()/1000);
    halt=play(v,a.camera,from,to,{bad:()=>{show(false);toast('There is no video of this moment.')}});
    row.replaceChildren(h('button',{type:'button',class:'btn',onclick:()=>show(false)},'Back to the picture'));box.replaceChildren(v,row);
    // Another alert was opened: nothing goes on loading behind it.
    const gone=setInterval(()=>{if(!v.isConnected){clearInterval(gone);halt?.()}},1000);
  };
  if(!a.picture)return '';show(false);return box;
}
// What the assistant wrote. The names of the settings page instead of ids, and no event number.
function summaryOf(a){
  let t=String(a.summary||'').replace(/\s*\[(event|clip|doc|summary)\b[^\]]*\]/g,'').trim();
  if(a.camera)t=t.replace('camera '+a.camera,'camera '+cameraName(a.camera));
  if(a.zone)t=t.replace('in '+plain(a.zone)+' on','in '+areaName(a.zone)+' on');
  return upper(t);
}
function detail(x,done){
  const a=x.alert,box=h('div',{class:'panel detail'});
  const before=(a.observations||[]).find(o=>o.tool==='zone_history')?.result?.Ok;
  const near=((a.observations||[]).find(o=>o.tool==='related_events')?.result?.Ok?.citations||[]).map(s=>s.snippet);
  const missing=(a.failures||[]).some(f=>f.layer==='policy')?'Nothing could be looked up: earlier events, other cameras, the picture':a.degraded_context?[...new Set((a.failures||[]).filter(f=>f.layer==='tool').map(f=>unknown[f.what.split(':')[0]]||plain(f.what.split(':')[0])))].join(', '):'';
  box.append(h('a',{class:'btn plain back',href:'#/alerts/'+(x.list||'waiting')},'Back to the list'),h('h2',{},x.title),h('p',{class:'soft'},clock(a.started_at||a.created_at)+', '+ago(a.created_at)),shot(a),facts([
    ['Summary',summaryOf(a)],['Area',areaName(a.zone)],['Camera',cameraName(a.camera)],['Seen',upper(plain(a.label)||'object')+(a.duration_s!=null?' for '+stay(a.duration_s)+' when the alert was sent':'')],
    ['Before',before&&(before.count?(before.count===1?'Once':before.count+' times')+' here in the 24 hours before':'Not in the 24 hours before')],
    ['Other cameras',near.slice(0,3).join('. ')+(near.length>3?'. And '+(near.length-3)+' more':'')],['Picture (AI, may be wrong)',a.caption],
    ['Why you',(a.escalation_reasons||[]).map(r=>reasons[r.split(':')[0]]||r).join(' ')],['Not known',missing],['To approve',(a.actions_awaiting_approval||[]).map(plain).join(', ')]]),how(a));
  if(a.requires_human_approval&&!x.answer)box.append(site.role==='viewer'?h('p',{class:'answer soft'},'You can look at alerts. Somebody else must answer them.'):answerForm(a,x.title,done));
  if(x.answer){
    const d=h('div',{class:'answer'},h('b',{},x.answer.verdict==='approved'?'Real':'False alarm'),' '+x.answer.person+', '+clock(x.answer.decided_at),x.answer.note&&h('p',{},x.answer.note));
    if(x.ticket||x.answer.verdict==='approved'&&(x.answer.actions||[]).includes('create_ticket'))d.append(ticket(a,x.ticket,done));
    box.append(d);
  }
  return box;
}
function ticket(a,t,done){
  const row=h('div',{class:'row ticket'},h('div',{},h('b',{},t?'Ticket '+t.id+(t.open?' is open':' was closed by '+t.closed_by):'The ticket is not open yet.'),t&&h('p',{class:'soft small'},t.title+'. Opened by '+t.opened_by+'.')));
  if((!t||t.open)&&site.role!=='viewer'){const b=btn(t?'Close ticket':'Open ticket',()=>busy(b,'Saving',async()=>{await api('/api/ticket',{alert_id:a.alert_id,do:t?'close':'open'});done()}));row.append(b)}
  return row;
}
// How it was decided: opened on request, from the stored trace.
function how(a){
  const box=h('div'),d=h('details',{class:'more'},h('summary',{},'How this was decided'),box);
  d.ontoggle=async()=>{
    if(!d.open||box.firstChild)return;box.append('Loading');
    try{
      const t=(await api('/api/trace',{event:a.alert_id})).trace[0],bad=t.shacl.filter(s=>!s.conforms).length;
      box.replaceChildren(facts([['Seen as',last(t.glossary.concept)||t.glossary.word],['Meaning',last(t.ontology_class).replace(/([a-z])([A-Z])/g,'$1 $2')],['Fixed rules',t.decision.result+(t.decision.reason?': '+plain(t.decision.reason):'')],
        ...t.agent.map((c,i)=>{const why=c.detail?.result?.Err;return [i?' ':'Assistant',(tools[c.tool]||plain(c.tool))+': '+(outcome[c.outcome]||c.outcome)+(why?', '+why.replace(/^rejected: /,''):'')]}),
        ['Rule checks',t.shacl.length+' done, '+(bad?bad+' refused something':'all fine')],['Settings',t.decision.semantics_version],['Not working',(t.audit?.failures||[]).map(f=>plain(f.what)).join(', ')],['Trace',t.trace_id]]));
    }catch{box.replaceChildren('Not available.')}
  };
  return d;
}
function answerForm(a,title,done){
  const note=h('input',{maxlength:500,id:'note'}),row=h('div',{class:'row'}),since=Date.now();
  const give=(text,verdict,cls)=>h('button',{type:'button',class:'btn '+cls,'aria-label':text+': '+title,onclick:async()=>{
    if(Date.now()-since<500)return;   // a click that was meant for the alert before
    row.querySelectorAll('button').forEach(b=>b.disabled=true);
    try{const said=await api('/api/decide',{alert_id:a.alert_id,verdict,note:note.value});done({alert:a,title,...said})}
    catch(e){toast('Your answer was not saved. '+e.message);if([404,409].includes(e.status))done({});else row.querySelectorAll('button').forEach(b=>b.disabled=false)}
  }},text);
  row.append(give((a.actions_awaiting_approval||[]).includes('create_ticket')?'It is real, open ticket':'It is real','approved','go'),give('False alarm','rejected',''));
  return h('div',{class:'answer'},h('div',{class:'f'},h('label',{for:'note'},'Note, if you like'),note),row);
}
/** What became of an answer, in words: [title, text, is it good] */
function answered(s){
  const what=s.verdict==='approved'?'real':'a false alarm',moved='The alert is now under Answered.';
  return s.ticket_error?['Saved as '+what+', without a ticket','The ticket is not open yet: '+s.ticket_error+'. '+moved+' You can open the ticket there.',false]
    :[s.ticket?'Saved as '+what+'. Ticket '+s.ticket+' is open':'Saved as '+what,moved,true];
}
/** Stays until the person goes on: the next alert often looks just like the one before. */
function answeredPanel(s,next,left){
  const [title,text]=answered(s),go=next?link('Next alert','#/alerts/waiting/'+encodeURIComponent(next),'go','next'):null;
  const box=h('div',{class:'panel detail said',role:'status',tabindex:-1},h('a',{class:'btn plain back',href:'#/alerts'},'Back to the list'),h('h2',{},title),h('p',{},s.title+', '+where(s.alert)+', '+clock(s.alert.started_at||s.alert.created_at)+'.'),h('p',{},text),
    h('p',{class:'soft'},left?many(left,'more alert needs','more alerts need')+' an answer.':'Nothing else needs you.'),h('div',{class:'row'},go,link('Show it under Answered','#/alerts/decided/'+encodeURIComponent(s.alert.alert_id))));
  return box;
}
const heldNote=d=>d.held?h('p',{class:'note bad'},many(d.held,'event')+' in the last 24 hours could not be judged and led to no alert: '+(heldWhy[d.held_reason]||plain(d.held_reason))+'.'):'';
pages.alerts=(box,list='waiting',id)=>{
  if(!nothing[list])list='waiting';
  const left=h('div',{class:'left'}),right=h('div',{class:'right'}),split=h('div',{class:'split'},left,right),items=h('div',{class:'list'}),held=h('div');
  const tabs=h('div',{class:'tabs',role:'tablist'},[['waiting','Needs you'],['decided','Answered'],['information','Information']].map(([k,t])=>h('button',{type:'button',role:'tab','aria-selected':String(k===list),onclick:()=>location.hash='#/alerts/'+k},t)));
  left.append(tabs,items);box.append(head('Alerts'),held,split);
  let shown='',open='',stop=false,said=null;
  const load=async()=>{
    let d;try{d=await api('/api/'+list)}catch(e){if(!shown)items.replaceChildren(h('div',{class:'empty'},h('b',{},'No connection'),e.message));return}
    if(stop)return;alerts=d;menu();held.replaceChildren(heldNote(d));
    const wide=matchMedia('(min-width:1181px)').matches,x=said?null:d.alerts.find(x=>x.alert.alert_id===id)||(!id&&wide?d.alerts[0]:null);
    split.classList.toggle('open',!!said||!!id&&!!x);
    const now=JSON.stringify(d.alerts.map(x=>[x.alert.alert_id,x.answer,x.ticket]))+Math.floor(Date.now()/60000);
    if(now!==shown){shown=now;items.replaceChildren(...d.alerts.map(y=>item(y,'#/alerts/'+list+'/'+encodeURIComponent(y.alert.alert_id),y===x)));if(!d.alerts.length)items.append(h('div',{class:'panel empty'},h('b',{},nothing[list][0]),nothing[list][1]))}
    if(said){
      const key='said '+d.waiting;
      if(key!==open){open=key;const p=answeredPanel(said,d.alerts.find(y=>y.alert.alert_id!==said.alert.alert_id)?.alert.alert_id,d.waiting);right.replaceChildren(p);right.hidden=false;p.focus({preventScroll:true})}
      return;
    }
    // The open alert is drawn again only when it changed: somebody may be typing a note.
    const key=x?JSON.stringify([x.alert.alert_id,x.answer,x.ticket]):'';
    if(key!==open||!right.firstChild){open=key;right.replaceChildren(x?detail({...x,list},gone=>{said=gone?.alert?gone:null;id=gone?undefined:id;shown=open='';if(gone)history.replaceState(null,'','#/alerts/'+list);load()}):h('div',{class:'panel empty'},d.alerts.length?'Choose an alert.':'')) ;right.hidden=!x&&!d.alerts.length}
  };
  const timer=setInterval(load,5000);leave=()=>{stop=true;clearInterval(timer)};return load();
};

// ---- overview ----
pages['']=async box=>{
  const top=h('div'),now=h('div',{class:'panel'}),grid=h('div',{class:'cams'},site.cameras.slice(0,6).map(c=>camera(c,{areas:localStorage.areas!=='0'})));let first=true;
  leave=fresh(async()=>{
    const start=new Date();start.setHours(0,0,0,0);
    const [w,i,day]=await Promise.all([api('/api/waiting'),api('/api/information'),api(`/api/report?from=${start/1000}&to=${start/1000+86400}&step=86400`).catch(()=>null)]);alerts=w;
    return {w,i,day,cameras:status.cameras,phone:status.phone,minute:Math.floor(Date.now()/60000)};
  },({w,i,day})=>{
    menu();
    const live=site.cameras.filter(c=>status.cameras?.[c.id]==='live').length,all=site.cameras.filter(c=>c.enabled).length;
    const tile=(n,text,href,cls)=>h('a',{class:'tile '+(cls||''),href},h('b',{class:'num'},n),h('span',{},text));
    const phone={ok:'On',off:'Off',failing:'Fails',unfinished:'Not finished'}[status.phone?.state]||'Off';
    const latest=[...w.alerts,...i.alerts].sort((a,b)=>b.alert.created_at-a.alert.created_at).slice(0,6);
    top.replaceChildren(...[head('Overview',(site.site?site.site+'. ':'')+(w.waiting?many(w.waiting,'alert needs','alerts need')+' an answer.':'Everything is quiet.')),checklist(),heldNote(w)||'',
      status.phone?.state==='failing'?h('p',{class:'note bad'},'Phone messages do not arrive. '+status.phone.error):'',
      h('div',{class:'tiles'},tile(w.waiting,'Need your answer','#/alerts',w.waiting&&'hot'),tile(live+' of '+all,'Cameras live','#/live',live<all&&'bad'),tile(day?.came_in?.people??0,'People came in today','#/reports'),tile(day?.alerts?.all??0,'Alerts today','#/reports'),tile(phone,'Phone alerts',isAdmin()?'#/setup/phone':'#/'))]);
    now.replaceChildren(h('h2',{},'Latest alerts'),h('div',{class:'list'},latest.map(x=>item(x,'#/alerts/'+(x.alert.requires_human_approval?'waiting':'information')+'/'+encodeURIComponent(x.alert.alert_id)))),latest.length?'':h('p',{class:'soft'},'No alert yet. When a camera sees something in an area, it appears here.'));
    if(first){first=false;box.append(top,h('div',{class:'cols'},h('div',{},site.cameras.length?grid:noCameras()),now))}
  });
  return leave.ready;
};
/** Loads again and again, and draws only when something changed. Returns how to stop it; `ready` is the first time. */
function fresh(load,draw,every=5000){
  let shown='',stop=false,busy=false;
  const once=async first=>{
    if(busy||!first&&(document.hidden||$('dialog')?.open))return;busy=true;
    try{const d=await load(),now=JSON.stringify(d);if(!stop&&now!==shown){draw(d);shown=now}}
    catch(e){if(first)throw e}   // later the page keeps what it shows, and pulse() says why
    finally{busy=false}
  };
  const timer=setInterval(once,every),end=()=>{stop=true;clearInterval(timer)};
  end.ready=once(true).catch(e=>{end();throw e});return end;
}
function checklist(){
  if(!isAdmin())return '';
  const areas=site.cameras.some(c=>c.areas.length),steps=[
    [site.managed&&!!site.industry,'Say what kind of place this is','Name, opening hours and the ready setup for your industry','#/setup/place'],
    [site.cameras.length>0,'Add a camera','Test it and see its picture before you save','#/setup/camera/new'],
    [areas,'Draw the areas','Where nobody may be, and where you want to know who comes in',site.cameras[0]?'#/setup/areas/'+site.cameras[0].id:'#/setup/areas'],
    [site.phone!=='off'&&status.phone?.state!=='unfinished','Connect a phone','Alerts reach you when nobody looks at this screen','#/setup/phone'],
    [!site.first_password,'Choose your own password','You still use the one from the installation','#/account']];
  const open=steps.filter(s=>!s[0]).length;if(!open)return '';
  const next=steps.findIndex(s=>!s[0]);
  return h('section',{class:'panel'},h('h2',{},'Set up Arivien'),h('p',{},(steps.length-open)+' of '+steps.length+' steps are done.'),h('ul',{class:'todo'},steps.map(([ok,t,s,href],i)=>h('li',{class:ok&&'done'},h('span',{class:'mark'},ok&&icon('check')),h('div',{},h('b',{},t),!ok&&h('small',{class:'soft'},h('br'),s)),!ok&&link(i===next?'Start':'Open',href,i===next?'go':'')))));
}

// ---- reports ----
const kinds={unauthorized_presence:'Person in a closed area',potential_concealment:'Long stay at valuable goods',loitering:'Person stays for a long time',vehicle_dwell:'Vehicle waits',person_entered:'Person came in',vehicle_entered:'Vehicle came in',object_entered:'Animal or object seen',person_presence:'Person seen'};
function bars(values,label,unit,W){
  const H=210,left=34,foot=22,top=10,max=Math.max(...values),nice=[1,2,4,5,10,20,40,50,100,200,400,500,1000,2000,5000,10000,20000,50000,100000].find(n=>n>=max)||max,w=(W-left)/values.length,y=v=>top+(H-foot-top)*(1-v/nice);
  const tip=h('div',{class:'tipbox',hidden:true}),box=h('div',{class:'chart'});
  const every=Math.ceil(values.length/(W/62)),s=svg('svg',{viewBox:`0 0 ${W} ${H}`,role:'img','aria-label':unit+', highest '+max});
  for(const v of nice>1?[0,nice/2,nice]:[0,nice])s.append(svg('line',{x1:left,x2:W,y1:y(v),y2:y(v)}),svg('text',{x:left-8,y:y(v)+4,'text-anchor':'end'},v%1?'':v));
  values.forEach((v,i)=>{
    const x=left+i*w,bw=Math.min(w-2,36),bx=x+(w-bw)/2,r=Math.min(4,bw/2),t=y(v),b=y(0);
    const bar=svg('path',{class:'bar',d:v?`M${bx} ${b}V${t+Math.min(r,b-t)}q0-${r} ${r}-${r}h${bw-2*r}q${r} 0 ${r} ${r}V${b}z`:''});
    const hit=svg('rect',{class:'hit',x,y:top,width:w,height:H-foot-top});
    hit.onmouseenter=()=>{bar.classList.add('on');tip.hidden=false;tip.textContent=label(i)+': '+v;tip.style.left=(x+w/2)/W*100+'%';tip.style.top=(v?t-6:b-10)/H*100+'%'};
    hit.onmouseleave=()=>{bar.classList.remove('on');tip.hidden=true};
    s.append(bar,hit);if(i%every===0)s.append(svg('text',{x:x+w/2,y:H-4,'text-anchor':'middle'},label(i,true)));
  });
  box.append(s,tip);return box;
}
/** One line of the list: [what, where] */
function seen(x){
  const person=x.label==='person',short=!x.counted;
  const what=x.event_type==='person_presence'?'Person seen':short&&person?'Person came in':short&&/^vehicle/.test(x.event_type)?'Vehicle came in':kinds[x.event_type]||upper(plain(x.label))+' seen';
  return [what,(x.area?areaName(x.area):'Outside your areas')+', '+cameraName(x.camera)];
}
const spanDays={today:[0,1],yesterday:[-1,0],week:[-6,1],month:[-29,1]};
pages.reports=async(box,span='today')=>{
  const spans={today:'Today',yesterday:'Yesterday',week:'7 days',month:'30 days'};if(!spans[span])span='today';
  const at=n=>{const d=new Date();d.setHours(0,0,0,0);d.setDate(d.getDate()+n);return d/1000};
  const [a,b]=spanDays[span],hourly=b-a===1,step=hourly?3600:86400;
  const save=h('a',{class:'btn',download:`arivien-${span}.csv`},'Download for Excel'),body=h('div');let area='',redraw=()=>{},width=0,first=true;
  const chart=h('div');
  const show=d=>{
    const n=Math.round((d.to-d.from)/step),steps=f=>{const v=Array(n).fill(0);d.rows.filter(f).forEach(r=>{if(r.step<n)v[r.step]+=r.count});return v};
    save.href=`/api/report.csv?from=${d.from}&to=${d.to}`;
    const label=(i,short)=>{const t=new Date((d.from+i*step)*1000);return hourly?(short?String(t.getHours()).padStart(2,'0'):t.getHours()+':00 to '+(t.getHours()+1)+':00'):t.toLocaleDateString([],{day:'numeric',month:short?'numeric':'short'})};
    const real=d.answers.find(x=>x.verdict==='approved')?.count||0,wrong=d.answers.find(x=>x.verdict==='rejected')?.count||0,secs=d.answers.reduce((x,r)=>x+r.count*r.seconds,0)/(real+wrong);
    const tile=(v,t)=>h('div',{class:'tile'},h('b',{class:'num'},v),h('span',{},t));
    // null: seen, but outside every area. It has its own line and is not in the numbers of the areas.
    const areas=[...new Set(d.rows.map(r=>r.area))].sort((x,y)=>(x===null)-(y===null)),name=x=>x===null?'Outside your areas':areaName(x);
    const key=x=>x===null?'-':x,pick=h('select',{'aria-label':'Area',onchange:()=>{area=pick.value;redraw()}},h('option',{value:''},'All areas'),areas.map(x=>h('option',{value:key(x)},name(x))));
    pick.style.width='auto';if(!areas.some(x=>key(x)===area))area='';pick.value=area;
    redraw=()=>{const v=steps(r=>area?key(r.area)===area:r.area!==null);chart.replaceChildren(Math.max(...v)?bars(v,label,'Events',Math.max(280,chart.clientWidth||900)):h('div',{class:'empty'},h('b',{},'Nothing in this time'),'When cameras see something in an area, the numbers appear here.'))};
    const drawn=site.cameras.some(c=>c.areas.length);
    body.replaceChildren(...[
      !drawn&&h('p',{class:'note'},'No area is drawn yet, so nobody can come in. ',isAdmin()?h('a',{href:'#/setup/areas'},'Draw the first area'):'An administrator can draw one.'),
      h('div',{class:'tiles'},tile(d.came_in.people,'People came in'),tile(d.came_in.vehicles,'Vehicles came in'),tile(d.alerts.all,'Alerts'),tile(real+wrong?Math.round(100*wrong/(real+wrong))+'%':'-','False alarms'),tile(real+wrong?stay(secs):'-','Time to an answer')),
      h('section',{class:'panel'},h('div',{class:'head'},h('div',{},h('h2',{},hourly?'Events in each hour':'Events on each day')),pick),chart),
      h('section',{class:'panel'},h('h2',{},'Last seen'),d.latest.length?h('div',{class:'scroll'},h('table',{},h('thead',{},h('tr',{},h('th',{},'When'),h('th',{},'What'),h('th',{},'Where'),h('th',{},''))),h('tbody',{},d.latest.map(x=>{const [what,place]=seen(x);return h('tr',{},h('td',{},new Date(x.started_at*1000).toLocaleString([],{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit',second:'2-digit'})),h('td',{},what),h('td',{},place),h('td',{},x.topic?pill('Alert','warn'):x.counted?'':pill('Too short to count')))})))):h('p',{class:'soft'},'Nothing yet. A person appears here a few seconds after coming in.')),
      h('section',{class:'panel'},h('h2',{},'Areas'),d.rows.length?h('div',{class:'scroll'},h('table',{},h('thead',{},h('tr',{},h('th',{},'Area'),h('th',{},'What'),h('th',{class:'num'},'Seen'),h('th',{class:'num'},'Alerts'))),h('tbody',{},areas.flatMap(x=>Object.keys(kinds).map(k=>[x,k,d.rows.filter(r=>r.area===x&&r.event_type===k)])).filter(r=>r[2].length).map(([x,k,r])=>h('tr',{},h('td',{},name(x)),h('td',{},kinds[k]),h('td',{class:'num'},r.reduce((s,y)=>s+y.count,0)),h('td',{class:'num'},r.reduce((s,y)=>s+y.alerts,0))))))):h('p',{class:'soft'},'Nothing yet.'),
        h('p',{class:'hint'},'One person or vehicle counts once for each visit that the camera can follow. Somebody who leaves the picture and comes back counts again. "People came in" counts everybody who was in one of your areas.'))].filter(Boolean));
    if(first){first=false;box.append(head('Reports','What the cameras saw in your areas',h('div',{class:'seg',role:'group','aria-label':'Time'},Object.entries(spans).map(([k,v])=>h('button',{type:'button','aria-pressed':String(k===span),onclick:()=>location.hash='#/reports/'+k},v))),save),body)}
    redraw();
  };
  const fit=new ResizeObserver(()=>{if(chart.clientWidth!==width){width=chart.clientWidth;redraw()}});fit.observe(chart);
  const stop=fresh(()=>api(`/api/report?from=${at(a)}&to=${at(b)}&step=${step}`),show,span==='today'?5000:30000);
  leave=()=>{stop();fit.disconnect()};return stop.ready;
};

// ---- questions ----
const sourceKinds={event:'Event',document:'Site document',summary:'Summary',clip:'Picture text'};
pages.ask=box=>{
  const q=h('input',{id:'q',maxlength:300,autocomplete:'off',placeholder:'What happened last night?'}),go=h('button',{class:'btn go'},'Ask'),out=h('div',{'aria-live':'polite'});
  const ask=async text=>{
    text=text.trim();if(!text)return;const c=h('div',{class:'panel'},h('h2',{},text),h('p',{class:'soft'},'Searching'));out.prepend(c);go.disabled=true;
    try{
      const d=await api('/api/ask',{question:text});c.lastChild.remove();
      const m=d.by_model;
      if(m?.understood_as)c.append(h('p',{class:'soft small'},'Understood as: '+m.understood_as));
      if(m?.text)c.append(h('p',{class:'written'},m.text),h('p',{class:'soft small'},'Written by the language model of this site ('+m.model+') from the sources below. It can be wrong, the sources count.'));
      if(d.abstained)c.append(h('p',{},d.answer));else{const lines=d.answer.split('\n'),first=lines.find(l=>/^\d+ .*:$/.test(l)),note=lines.filter(l=>l!==first&&!l.startsWith('- ')&&!/\]$/.test(l)).join(' ');c.append(first?h('p',{},first.slice(0,-1)):'',h(m?.text?'ol':'ul',{class:'sources'},d.citations.map(s=>h('li',{},s.snippet,h('small',{class:'soft small'},h('br'),sourceKinds[s.kind]+': '+s.ref_id)))),note?h('p',{class:'hint'},note):'')}
      q.value='';
    }catch(e){c.lastChild.textContent=e.message}
    go.disabled=false;
  };
  box.append(head('Ask','Questions about events, your cameras and areas, and the rules of this place. Every answer names its source.'),h('form',{class:'ask',onsubmit:e=>{e.preventDefault();ask(q.value)}},q,go),h('div',{class:'chips'},['What happened last night?','How many alerts today?','How many people came in today?','How many vehicles waited today?','Which alerts were a false alarm?','Any intruder this week?','What was ignored today?','Which cameras are there?',site.cameras[0]&&'What does camera '+site.cameras[0].name+' look for?','Which areas are there?','What should I do when an alert comes?'].filter(Boolean).map(t=>h('button',{type:'button',onclick:()=>ask(t)},t))),h('br'),out);
};

pages.account=box=>{
  const f=(id,t,auto)=>h('div',{class:'f'},h('label',{for:id},t),h('input',{id,type:'password',autocomplete:auto,required:true}));
  const say=h('p',{class:'err'}),go=h('button',{class:'btn go'},'Change password');
  box.append(head('Your account',site.person),site.first_password?h('p',{class:'note'},'You still use the password from the installation. Please choose your own.'):'',h('form',{class:'panel',onsubmit:async e=>{
    e.preventDefault();say.textContent='';if($('new').value!==$('again').value)return say.textContent='The two new passwords are not the same.';
    const phoneWasOn=!!localStorage.device;go.disabled=true;try{await api('/settings/api/password',{old:$('old').value,new:$('new').value});delete localStorage.device;if(phoneWasOn)try{await messagesOn((await api('/settings/api/app')).key)}catch(x){toast(x.message)}await refresh();toast('Your password is changed. Other devices must sign in again, and switch the messages of the app on again.');location.hash='#/'}catch(x){say.textContent=x.message}go.disabled=false;
  }},f('old','Password now','current-password'),f('new','New password, at least 10 letters','new-password'),f('again','New password again','new-password'),h('div',{class:'f'},say),go));
  box.lastChild.style.maxWidth='460px';box.append(h('br'),factorPanel());
};
// Codes from an app on the phone, asked for at every sign-in.
function factorPanel(){
  const box=h('section',{class:'panel'});box.style.maxWidth='460px';
  const line=(id,label,props)=>h('div',{class:'f'},h('label',{for:id},label),h('input',{id,required:true,...props}));
  const digits={autocomplete:'one-time-code',inputmode:'numeric',maxlength:20};
  /** A form with one field. `f` gets what was typed. */
  const form=(field,go,f)=>{const err=h('p',{class:'err'}),b=h('button',{class:'btn go'},go);
    return h('form',{onsubmit:async e=>{e.preventDefault();err.textContent='';b.disabled=true;try{await f(e.target.querySelector('input').value)}catch(x){err.textContent=x.message}b.disabled=false}},field,h('div',{class:'f'},err),b)};
  const ask=b=>api('/settings/api/factor',b),title=h('h2',{},'A second step at the sign-in');
  const draw=()=>{
    if(site.spare_codes!=null)return box.replaceChildren(title,h('p',{},pill('On','ok'),' Your password alone opens nothing.'),
      h('p',{class:site.spare_codes<3?'note':'hint'},many(site.spare_codes,'spare code')+' left. For new ones switch it off and on again.'),h('br'),
      form(line('factoroff','Code from the app, or a spare code',digits),'Switch it off',async code=>{await ask({do:'off',code});await refresh();toast('Now the password alone is enough again.');draw()}));
    box.replaceChildren(title,h('p',{},'Besides the password, Arivien then asks for a code from an app on your phone, such as Google Authenticator, Microsoft Authenticator or Aegis. It works without the internet.'),
      isAdmin()?h('p',{class:'hint'},'Best for every administrator: they can change everything.'):'',h('br'),
      form(line('factorpw','Your password',{type:'password',autocomplete:'current-password'}),'Begin',async password=>{const r=await ask({do:'new',password});scan(r)}));
  };
  const scan=r=>{
    const qr=h('div',{class:'qr'});
    if(r.qr){const doc=new DOMParser().parseFromString(r.qr,'image/svg+xml').documentElement;doc.setAttribute('role','img');doc.setAttribute('aria-label','Code for the app');qr.append(doc)}
    box.replaceChildren(title,h('p',{},'1. Scan this with the app on your phone.'),qr,h('p',{class:'hint'},'Or type this key into the app: ',h('code',{},r.secret.match(/.{1,4}/g).join(' '))),h('br'),
      form(line('factoron','2. The code that the app shows now',digits),'Switch it on',async code=>{const {spare}=await ask({do:'on',code});await refresh();done(spare)}));
  };
  const done=spare=>box.replaceChildren(title,h('p',{class:'note'},'Write these spare codes down and keep them away from the phone. Each one opens the door once when the phone is gone. They are not shown again.'),
    h('div',{class:'code'},spare.join('\n')),h('br'),btn('I have them',draw,'go'));
  draw();return box;
}

async function refresh(){site=await api('/settings/api/public');menu()}
async function pulse(){
  try{
    [status,alerts]=await Promise.all([api('/settings/api/status'),api('/api/waiting')]);
    if(!site.role)await refresh();menu();if($('main').dataset.net){delete $('main').dataset.net;route()}
  }catch(e){if(e.net)toast(e.message)}
}
async function start(){
  $('menu').append(icon('menu'));
  $('menu').onclick=()=>$('menu').setAttribute('aria-expanded',$('side').classList.toggle('open'));
  $('main').onclick=()=>$('side').classList.remove('open');
  window.onhashchange=route;
  try{await refresh();await pulse();route();messagesAgain().catch(()=>{})}
  catch(e){$('main').dataset.net=1;$('main').replaceChildren(h('div',{class:'panel empty'},h('b',{},'No connection to Arivien'),e.message))}
  setInterval(pulse,5000);
}
