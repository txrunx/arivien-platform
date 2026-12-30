'use strict';
// The pages for administrators. Every change is checked by the server before it counts.
let S=null;   // {settings, revision, industries, users, history, ...}
const copy=v=>JSON.parse(JSON.stringify(v));
async function state(){S=await api('/settings/api/state');return S}
/** Saves a changed copy of the settings. Returns true, or marks the fields that are wrong. */
async function save(settings,what,box){
  box?.querySelectorAll('.wrong').forEach(f=>{f.classList.remove('wrong');f.querySelector('.err')?.remove()});
  settings.site.name=settings.site.name||'My site';
  try{
    const r=await api('/settings/api/save',{revision:S.revision,settings,what});
    await Promise.all([state(),refresh()]);
    toast(r.restarting?'Saved. The cameras start again and are back in about half a minute.':'Saved.');return true;
  }catch(e){
    if(e.status===409){await state();toast(e.message);route();return false}
    let marked=0;
    for(const p of e.problems||[]){
      const f=box?.querySelector(`[data-field="${CSS.escape(p.field)}"]`)||box?.querySelector(`[data-field="${CSS.escape(p.field.replace(/\.\d+$/,''))}"]`);
      if(f&&!f.classList.contains('wrong')){f.classList.add('wrong');f.append(h('p',{class:'err'},p.text));if(!marked++)f.scrollIntoView({block:'center'})}
    }
    if(!marked)toast(e.message);return false;
  }
}
const field=(label,input,hint,name)=>{const id=input.id||(input.id='f'+(field.n=(field.n||0)+1));return h('div',{class:'f','data-field':name},h('label',{for:id},label),input,hint&&h('small',{},hint))};
const text=(value,on,props)=>h('input',{value:value??'',oninput:e=>on(e.target.value),...props});
const number=(value,on,props)=>h('input',{type:'number',value,oninput:e=>on(e.target.value===''?NaN:Number(e.target.value)),...props});
const choose=(value,options,on,props)=>h('select',{onchange:e=>on(e.target.value),...props},options.map(([v,t])=>{const o=h('option',{value:v},t);o.selected=v===value;return o}));
const tick=(value,label,hint,on)=>h('label',{class:'check'},h('input',{type:'checkbox',checked:value,onchange:e=>on(e.target.checked)}),h('span',{},label,hint&&h('small',{},hint)));
let radios=0;
const cards=(value,options,on)=>{const name='r'+ ++radios;return h('div',{class:'choices',role:'radiogroup'},options.map(([v,t,s])=>h('label',{class:'choice'},h('input',{type:'radio',name,checked:v===value,onchange:()=>on(v)}),h('b',{},t),s&&h('span',{},s))))};
const saveRow=(label,f,...more)=>{const b=btn(label,()=>busy(b,'Checking and saving',f),'go');return h('div',{class:'row'},b,...more)};

// ---- hours: "mon-sat 09:00-21:00" ----
const days=[['mon','Monday'],['tue','Tuesday'],['wed','Wednesday'],['thu','Thursday'],['fri','Friday'],['sat','Saturday'],['sun','Sunday']];
function hoursEditor(list,name){
  const box=h('div',{class:'hours','data-field':name});
  const draw=()=>{
    box.replaceChildren(...list.map((line,i)=>{
      const [d,t]=line.split(' '),[a,b=a]=d.split('-'),[from,to]=t.split('-');const v={a,b,from,to};
      const put=(k,x)=>{v[k]=x;list[i]=(v.a===v.b?v.a:v.a+'-'+v.b)+' '+v.from+'-'+v.to};
      return h('div',{},choose(v.a,days,x=>put('a',x),{'aria-label':'First day'}),'to',choose(v.b,days,x=>put('b',x),{'aria-label':'Last day'}),
        h('input',{type:'time',class:'t1',value:from,'aria-label':'From',oninput:e=>put('from',e.target.value)}),'to',h('input',{type:'time',value:to,'aria-label':'Until',oninput:e=>put('to',e.target.value)}),
        h('button',{type:'button',class:'btn plain rm','aria-label':'Remove these hours',onclick:()=>{list.splice(i,1);draw()}},icon('x')));
    }),h('div',{},btn('Add hours',()=>{list.push('mon-fri 09:00-18:00');draw()},'plain','plus')));
    box.lastChild.style.display='block';
  };
  draw();return box;
}

// ---- this place ----
pages['setup/place']=async box=>{
  const s=copy((await state()).settings);
  if(!S.managed&&!s.site.industry)s.site.hours=[];
  const zones=[...new Set([s.site.timezone,Intl.DateTimeFormat().resolvedOptions().timeZone,...(Intl.supportedValuesOf?.('timeZone')||[])])];
  const hours=h('div'),drawHours=()=>hours.replaceChildren(hoursEditor(s.site.hours,'site.hours'));drawHours();
  const offered=h('div'),offer=()=>{const i=S.industries.find(i=>i.id===s.site.industry);offered.replaceChildren(i?.areas.length?h('p',{class:'hint'},'Ready areas: '+i.areas.map(a=>a.name).join(', ')+'. You draw them on the picture of a camera under Areas.'):'')};offer();
  const closed=h('div',{class:'chips','data-field':'site.closed_on'}),drawClosed=()=>closed.replaceChildren(...s.site.closed_on.map((d,i)=>h('button',{type:'button','aria-label':'Remove '+d,onclick:()=>{s.site.closed_on.splice(i,1);drawClosed()}},new Date(d+'T12:00').toLocaleDateString([],{day:'numeric',month:'long',year:'numeric'})+'  ×')));drawClosed();
  const day=h('input',{type:'date','aria-label':'Closed day'});day.style.width='180px';
  box.append(head('This place','The kind of place decides which areas Arivien offers you.'),
    h('p',{class:'note info'},h('span',{},'The name here is only a name. Arivien reports what happens in areas: draw them on the picture of a camera under ',s.cameras.length?h('a',{href:'#/setup/areas/'+s.cameras[0].id},'Areas'):h('b',{},'Areas'),s.cameras.length?', give each one a name, and save.':' as soon as there is a camera.')),
    h('section',{class:'panel'},h('h2',{},'What kind of place is it?'),h('p',{},'You can change everything later.'),cards(s.site.industry,S.industries.map(i=>[i.id,i.name,i.hint]),v=>{
      const old=S.industries.find(i=>i.id===s.site.industry),now=S.industries.find(i=>i.id===v);
      if(!s.site.hours.length||JSON.stringify(old?.hours)===JSON.stringify(s.site.hours)){s.site.hours=[...now.hours];drawHours()}
      s.site.industry=v;offer()}),offered),
    h('section',{class:'panel'},h('div',{class:'two'},field('Name of this place',text(s.site.name,v=>s.site.name=v,{maxlength:60,placeholder:'Plant 1, Hyderabad'}),null,'site.name'),field('Time zone',choose(s.site.timezone,zones.map(z=>[z,z.replaceAll('_',' ')]),v=>s.site.timezone=v),null,'site.timezone'))),
    h('section',{class:'panel'},h('h2',{},'Opening hours'),h('p',{},'Areas that are closed "outside the opening hours" use these. Night shifts such as 22:00 to 06:00 work too.'),hours,
      h('h3',{},'Closed days'),h('p',{class:'soft small'},'Holidays: the whole day counts as closed.'),closed,h('div',{class:'row'},day,btn('Add day',()=>{if(day.value&&!s.site.closed_on.includes(day.value)){s.site.closed_on.push(day.value);s.site.closed_on.sort();drawClosed()}}))),
    h('br'),saveRow('Save',async()=>{if(!s.site.industry)return toast('Choose what kind of place it is.');if(await save(s,'Place and opening hours',box))location.hash=s.cameras.length?'#/setup/areas/'+s.cameras[0].id:'#/setup/camera/new'}));
};

// ---- cameras ----
pages['setup/cameras']=async box=>{
  await state();const list=S.settings.cameras;
  box.append(head('Cameras',many(list.length,'camera'),list.length?link('Add a camera','#/setup/camera/new','go','plus'):''));
  if(!list.length)return box.append(noCameras());
  box.append(h('div',{class:'cams'},list.map(c=>h('div',{class:'panel'},camera(site.cameras.find(x=>x.id===c.id)||{...c,areas:[]},{areas:true}),h('div',{class:'head'},h('div',{},h('h2',{},c.name),h('p',{class:'small'},many(c.areas.length,'area')+', '+(c.record?'records video':'no video'))),statePill(c.enabled?status.cameras?.[c.id]:'off')),
    h('div',{class:'row'},link('Areas','#/setup/areas/'+c.id,c.areas.length?'':'go','area'),link('Settings','#/setup/camera/'+c.id,'','gear'))))));
};

// Where each maker keeps its streams. {n} is the channel: 1 for a camera, more for a recorder.
const makers={
  hikvision:['Hikvision','Also HiLook and many recorders',n=>[`/Streaming/Channels/${n}01`,`/Streaming/Channels/${n}02`]],
  dahua:['Dahua or CP Plus','Also Imou and many recorders',n=>[`/cam/realmonitor?channel=${n}&subtype=0`,`/cam/realmonitor?channel=${n}&subtype=1`]],
  tplink:['TP-Link Tapo or VIGI','Needs the camera account from the app',()=>['/stream1','/stream2']],
  reolink:['Reolink','RTSP must be on in the camera',n=>[`/h264Preview_${String(n).padStart(2,'0')}_main`,`/h264Preview_${String(n).padStart(2,'0')}_sub`]],
  uniview:['Uniview','',n=>[`/unicast/c${n}/s0/live`,`/unicast/c${n}/s1/live`]],
  hanwha:['Hanwha (Samsung)','',()=>['/profile2/media.smp','/profile3/media.smp']],
  axis:['Axis','',()=>['/axis-media/media.amp?videocodec=h264','/axis-media/media.amp?videocodec=h264&resolution=640x360']],
  onvif:['Another brand','Arivien asks the camera itself (ONVIF)',null],
  address:['I know the address','rtsp:// or http://',null],
  webcam:['The webcam of this computer','For a test',null]};
const things=['bicycle','backpack','handbag','suitcase','umbrella','bottle','cup','knife','scissors','laptop','cell phone','book','boat'];
pages['setup/camera']=async(box,id='new')=>{
  await state();const s=copy(S.settings),fresh=id==='new',old=s.cameras.find(c=>c.id===id);
  if(!fresh&&!old)return box.append(head('Camera'),h('div',{class:'panel empty'},h('b',{},'This camera is gone'),link('All cameras','#/setup/cameras')));
  const c=old||{id:'',name:'',address:'',small:'',user:'',password:null,enabled:true,record:true,watch:['person','vehicle'],things:[],size:null,areas:[]};
  if(fresh)s.cameras.push(c);
  const at='cameras.'+s.cameras.indexOf(c)+'.';
  let maker=fresh?'':'address',ip='',port=554,channel=1,okay=false;
  const how=h('div'),result=h('div',{'aria-live':'polite'}),rest=h('div'),finish=h('div');
  const changed=()=>{okay=false;result.replaceChildren()};
  const login=()=>h('div',{class:'two'},field('User name of the camera',text(c.user,v=>{c.user=v;changed()},{autocomplete:'off',autocapitalize:'none',spellcheck:'false'}),null,at+'user'),
    field('Password of the camera',h('input',{type:'password',autocomplete:'new-password',placeholder:c.has_password?'Stored. Type to change it':'',oninput:e=>{c.password=e.target.value===''&&c.has_password?null:e.target.value;changed()}}),null,at+'password'));
  const ipField=()=>{
    const input=text(ip,v=>{ip=v.trim();changed()},{inputmode:'decimal',placeholder:'192.168.1.20'}),found=h('div',{class:'chips'});
    const own=/^(10|172|192)\.\d+\.\d+\.\d+$/.test(location.hostname)?location.hostname.split('.').slice(0,3).join('.'):'192.168.1';
    const net=text(own,()=>{},{'aria-label':'Start of the network'});net.style.width='140px';
    const go=btn('Find cameras',()=>busy(go,'Looking, about 5 seconds',async()=>{
      const r=await api('/settings/api/find',{network:net.value});const used=S.settings.cameras.map(x=>x.address);
      found.replaceChildren(...r.found.map(f=>h('button',{type:'button',onclick:()=>{input.value=ip=f.ip;port=f.port;changed()}},f.ip+(used.some(a=>a.includes('://'+f.ip+':')||a.includes('://'+f.ip+'/'))?' (added already)':''))));
      if(!r.found.length)found.replaceChildren(h('span',{class:'soft'},'No camera answers in this network. Is it the right network?'))}));
    return h('div',{},field('Number of the camera in the network (IP address)',input,null,at+'address'),h('div',{class:'row'},h('span',{class:'soft'},'Not known? Look in'),net,go),found,h('br'));
  };
  const drawHow=()=>{
    how.replaceChildren();changed();
    if(!maker)return;
    if(maker==='webcam'){c.address='http://webcam:8090/webcam';c.small='';c.user='';c.record=false;if(!c.name)c.name=name.value='Webcam';how.append(h('p',{class:'soft'},'The helper "python scripts/webcam.py" must run on this computer.'))}
    else if(maker==='address')how.append(field('Address of the stream',text(c.address,v=>{c.address=v;changed()},{placeholder:'rtsp://192.168.1.20:554/stream1',spellcheck:'false'}),'With a login inside is fine, it is taken out and kept secret.',at+'address'),
      field('Address of the small stream, if there is one',text(c.small,v=>{c.small=v;changed()},{spellcheck:'false'}),'Arivien watches the small one and records the big one. That saves a lot of computing.',at+'small'),login());
    else{
      how.append(ipField(),login());
      if(maker==='onvif')how.append(h('div',{class:'f'},h('small',{},'ONVIF must be switched on in the camera. Some makers want an own ONVIF user.')));
      else if(makers[maker][2].length)how.append(h('div',{class:'two'},field('Channel',number(channel,v=>{channel=v||1;changed()},{min:1,max:64}),'1 for a camera. On a recorder, the number of the camera.'),field('Port',number(port,v=>{port=v||554;changed()},{min:1,max:65535}),'554 in most cases')));
    }
  };
  const test=async()=>{
    result.replaceChildren(h('div',{class:'wait'},icon('live'),h('b',{},'Asking the camera for a picture'),'This takes up to 20 seconds.'));
    try{
      if(!['webcam','address'].includes(maker)){
        if(!ip)throw Error('Write the number of the camera first, for example 192.168.1.20.');
        if(maker==='onvif'){
          const r=await api('/settings/api/onvif',{host:ip,user:c.user,password:c.password||''});if(!r.ok)throw Error(r.message);
          [c.address,c.small='']=r.streams;
        }else{const [a,b]=makers[maker][2](channel);c.address=`rtsp://${ip}:${port}${a}`;c.small=`rtsp://${ip}:${port}${b}`}
      }
      const ask=()=>api('/settings/api/test-camera',{camera:c});
      let r=await ask();
      if(!r.ok&&c.small&&/small one does not/.test(r.message)){c.small='';r=await ask()}
      if(!r.ok)throw Error(r.message);
      const w=r.streams.at(-1),big=r.streams[0];c.size=[w.width,w.height];okay=true;
      result.replaceChildren(h('div',{class:'preview'},h('img',{src:r.picture,alt:'Picture of the camera'})),h('p',{class:'row'},pill('The camera works','ok'),h('span',{class:'soft num'},`${big.width} × ${big.height}`+(r.streams.length>1?`, watched in ${w.width} × ${w.height}`:''))));
    }catch(e){result.replaceChildren(h('div',{class:'note bad'},e.message))}
  };
  const name=text(c.name,v=>c.name=v,{maxlength:60,placeholder:'Main gate'});
  const watch=(k,t)=>tick(c.watch.includes(k),t,null,on=>{c.watch=on?[...c.watch,k]:c.watch.filter(x=>x!==k)});
  const go=btn('Test and show picture',()=>busy(go,'Testing',test),fresh?'go':'');
  rest.append(...[field('Name',name,null,at+'name'),h('div',{class:'f','data-field':at+'watch'},h('span',{class:'l'},'Look for'),h('div',{class:'row'},watch('person','People'),watch('vehicle','Vehicles'),watch('animal','Animals'))),
    h('details',{class:'more f','data-field':at+'things',open:!!c.things?.length},h('summary',{},'More to look for'),h('div',{class:'things'},things.map(t=>tick((c.things||[]).includes(t),upper(t),null,on=>c.things=on?[...c.things||[],t]:c.things.filter(x=>x!==t)))),h('small',{},'The camera program finds these when they are large and clear in the picture. Small or half hidden things are often missed, and trucks are reported as "car". Then tick "Things" at an area.')),
    tick(c.record,'Record video','Only while something moves. How long it is kept: System.',v=>c.record=v),!fresh&&tick(c.enabled,'Camera is on',null,v=>c.enabled=v)].filter(Boolean));
  const put=async()=>{
    if(!okay&&fresh){await test();if(!okay)return toast('The camera gives no picture yet.')}
    if(await save(s,fresh?'Camera '+c.name+' added':'Camera '+c.name+' changed',box)){const n=S.settings.cameras.find(x=>x.name===c.name.trim());location.hash=fresh&&n?'#/setup/areas/'+n.id:'#/setup/cameras'}
  };
  finish.append(saveRow(fresh?'Save camera':'Save',put,link('Cancel','#/setup/cameras','plain'),!fresh&&btn('Remove camera',()=>confirmBox('Remove '+c.name+'?','Its areas are removed too. Alerts and reports from before stay.','Remove',async()=>{s.cameras=s.cameras.filter(x=>x!==c);if(await save(s,'Camera '+c.name+' removed'))location.hash='#/setup/cameras'}),'bad')));
  const options=Object.entries(makers).filter(([k])=>k!=='webcam'||S.webcam).map(([k,v])=>[k,v[0],v[1]]);
  box.append(head(fresh?'Add a camera':c.name,fresh&&'Arivien shows you its picture before anything is saved.'),h('div',{class:'cols'},
    h('div',{class:'panel'},h('ol',{class:'steps'},h('li',{},h('h2',{},fresh?'Which camera is it?':'Connection'),fresh&&cards(maker,options,v=>{maker=v;drawHow()}),how),h('li',{},h('h2',{},'Name and what to look for'),rest)),finish),
    h('div',{class:'panel'},h('div',{class:'head'},h('div',{},h('h2',{},'Picture')),go),result)));
  if(!fresh)drawHow();
  if(!result.firstChild)result.append(h('div',{class:'wait'},icon('live'),fresh?'Choose the camera, then press "Test and show picture".':'Press "Test and show picture" to check the connection.'));
};

// ---- areas ----
const areaKinds=[['closed','Nobody may be here','Every person is an alert that needs an answer'],['watched','Tell me who comes in','A message for each person or vehicle'],['counted','Only count','No alert, only numbers in the reports'],['waiting','Nobody should stay long','For doors, corridors and queues'],['valuable','Watch valuable goods','A long stay needs an answer'],['loading','Vehicles that wait','For docks, gates and bays']];
const kindName=k=>areaKinds.find(x=>x[0]===k)?.[1]||k;
pages['setup/areas']=async(box,id)=>{
  await state();const s=copy(S.settings);
  if(!s.cameras.length)return box.append(head('Areas'),noCameras());
  const c=s.cameras.find(c=>c.id===id)||s.cameras[0],at='cameras.'+s.cameras.indexOf(c)+'.areas.',industry=S.industries.find(i=>i.id===s.site.industry);
  let now=null,drawing=false,dirty=false,shape=c.size||[16,9],cursor=null,waiting=0,here=[];
  const MOST=30,pic=svg('svg',{preserveAspectRatio:'none'}),tip=h('p',{class:'tip note info',hidden:true}),none=h('div',{class:'none'},icon('live'),'Waiting for the camera'),draw=h('div',{class:'draw'}),side=h('div',{class:'panel'});
  // The picture moves behind the drawing and never touches it, so drawing stays smooth.
  const live=c.enabled?view(c,{on:{shape:(w,x)=>{none.hidden=true;shape=[w,x];draw.style.aspectRatio=w+'/'+x;paint()},good(){}}}):null;
  if(!live)none.replaceChildren(icon('live'),'This camera is switched off');
  draw.style.aspectRatio=shape.join('/');draw.append(...[live?.el,none,pic].filter(Boolean));
  const size=new ResizeObserver(()=>paint());size.observe(draw);
  const guard=e=>{if(dirty)e.preventDefault()};addEventListener('beforeunload',guard);
  const keys=e=>{if(!drawing||/INPUT|SELECT|TEXTAREA/.test(e.target.tagName))return;if(e.key==='Backspace'){e.preventDefault();undo()}else if(e.key==='Enter'&&now.points.length>2){e.preventDefault();done()}else if(e.key==='Escape'){now.points=[];form();paint()}};addEventListener('keydown',keys);
  const look=async()=>{try{const d=await api('/settings/api/now/'+encodeURIComponent(c.id));here=d.seen.map(x=>({...x,for:d.at-x.from}));if(!now)seenList()}catch{}},looking=setInterval(()=>document.hidden||look(),2000);look();
  leave=()=>{live?.stop();size.disconnect();clearInterval(looking);removeEventListener('beforeunload',guard);removeEventListener('keydown',keys)};
  // Feet at the lower edge of the picture belong to the area, so a corner near that edge jumps to it. render.rs does the same.
  const place=e=>{const r=pic.getBoundingClientRect(),f=v=>Math.min(1,Math.max(0,v)),y=f((e.clientY-r.top)/r.height);return [f((e.clientX-r.left)/r.width),y>=.97?1:y]};
  const near=(q,e,far=14)=>{const r=pic.getBoundingClientRect();return Math.hypot(q[0]*r.width-(e.clientX-r.left),q[1]*r.height-(e.clientY-r.top))<far};
  const say=t=>{tip.textContent=t;tip.hidden=!t};
  const paint=()=>{if(!waiting)waiting=requestAnimationFrame(()=>{waiting=0;repaint()})};
  function repaint(){
    const W=draw.clientWidth,H=draw.clientHeight;if(!W||!H)return;pic.setAttribute('viewBox',`0 0 ${W} ${H}`);
    const line=q=>q.map(q=>q[0]*W+','+q[1]*H).join(' '),focus=pic.contains(document.activeElement)?+document.activeElement.dataset.i:-1;
    const others=c.areas.filter(a=>a!==now&&a.points.length),all=now?.points.length?[...others,now]:others;
    const shapes=all.map(a=>{const on=a===now,open=on&&drawing,p=svg(open?'polyline':'polygon',{class:a.kind+(on?' now':now?' dim':''),points:line(open&&cursor&&a.points.length<MOST?[...a.points,cursor]:a.points)});
      p.onclick=e=>{if(!drawing){e.stopPropagation();pick(a)}};return p});
    const dots=[];
    if(now?.points.length){
      now.points.forEach((q,i)=>{const d=svg('circle',{cx:q[0]*W,cy:q[1]*H,r:drawing&&i===0&&now.points.length>2?12:9,tabindex:drawing?null:0,role:'button','aria-label':'Corner '+(i+1),'data-i':i});dots.push(d);
        if(drawing)d.style.pointerEvents='none';
        else{d.onpointerdown=e=>{e.preventDefault();pull(e,i,[e.clientX,e.clientY])};d.ondblclick=()=>drop(i);
          d.onkeydown=e=>{if(e.key==='Delete')return drop(i);const m={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key];if(!m)return;e.preventDefault();now.points[i]=[0,1].map(k=>Math.min(1,Math.max(0,now.points[i][k]+m[k]*.01)));dirty=true;paint()}}});
      // A handle in the middle of each side makes a new corner when it is pulled.
      if(!drawing&&now.points.length<MOST)now.points.forEach((q,i)=>{const n=now.points[(i+1)%now.points.length];if(Math.hypot((q[0]-n[0])*W,(q[1]-n[1])*H)<44)return;const d=svg('circle',{class:'half',cx:(q[0]+n[0])/2*W,cy:(q[1]+n[1])/2*H,r:6,role:'button','aria-label':'Add a corner here'});d.onpointerdown=e=>{e.preventDefault();now.points.splice(i+1,0,place(e));dirty=true;pull(e,i+1);form()};dots.unshift(d)});
    }
    // The name of the open area is in its middle, away from the corners.
    const mean=k=>now.points.reduce((s,q)=>s+q[k],0)/now.points.length;
    const own=now?.points.length&&!drawing?[svg('text',{x:mean(0)*W,y:mean(1)*H,'text-anchor':'middle'},now.name)]:[];
    pic.replaceChildren(...shapes,...labels(others,W,H),...own,...dots);
    if(focus>=0)pic.querySelector(`circle[data-i="${focus}"]`)?.focus();
  }
  // The drawing is made again while a corner moves, so the whole picture follows the pointer.
  // Until it really moves it stays with the corner: a double click must reach the corner to remove it.
  const pull=(e,i,at)=>{
    const id=e.pointerId,hold=()=>{pic.setPointerCapture(id);at=null};if(!at)hold();
    const move=m=>{if(m.pointerId!==id)return;if(at){if(Math.hypot(m.clientX-at[0],m.clientY-at[1])<4)return;hold()}now.points[i]=place(m);dirty=true;paint()},end=m=>{if(m.pointerId!==id)return;pic.removeEventListener('pointermove',move);pic.removeEventListener('pointerup',end);pic.removeEventListener('pointercancel',end)};
    pic.addEventListener('pointermove',move);pic.addEventListener('pointerup',end);pic.addEventListener('pointercancel',end);
  };
  const drop=i=>{if(now.points.length<4)return toast('An area needs at least three corners.');now.points.splice(i,1);dirty=true;paint();form()};
  const hint=()=>{const n=now.points.length;say(!n?'Click the first corner of the area on the picture.':n<3?'Corner '+n+'. Click the next corner.':n+' corners. Go on clicking for more. To finish, click the first corner or press "Done".')};
  pic.onpointermove=e=>{if(drawing&&now.points.length&&e.pointerType!=='touch'){cursor=place(e);paint()}};
  pic.onpointerleave=()=>{if(cursor){cursor=null;paint()}};
  pic.onpointerdown=e=>{
    if(!drawing||!now||e.button)return;e.preventDefault();
    const q=now.points;
    if(q.length>2&&near(q[0],e))return done();
    if(q.length&&near(q.at(-1),e,5))return;   // the second half of a double click
    q.push(place(e));dirty=true;
    if(q.length>=MOST){toast(MOST+' corners are the most.');return done()}
    hint();paint();form();
  };
  const begin=()=>{now.points=[];drawing=true;cursor=null;draw.classList.add('on');hint();paint();form()};
  const stop=()=>{drawing=false;cursor=null;draw.classList.remove('on');say('')};
  const done=()=>{stop();paint();form()};
  const undo=()=>{now.points.pop();hint();paint();form()};
  const pick=a=>{now=a;stop();paint();a?form():list()};
  const add=t=>{
    let name=t?.name||'New area',n=2;const taken=new Set(s.cameras.flatMap(x=>x.areas).map(a=>a.name.toLowerCase()));while(taken.has(name.toLowerCase()))name=(t?.name||'New area')+' '+n++;
    const {why,...ready}=t||{};now={id:'',kind:'closed',hours:'always',open:[],seconds:5,also:[],...copy(ready),name,points:[]};c.areas.push(now);dirty=true;begin();
  };
  const full=()=>{now.points=[[0,0],[1,0],[1,1],[0,1]];dirty=true;done()};
  const store=async what=>{if(c.areas.some(a=>a.points.length<3))return toast('Draw the area on the picture first, with at least three corners.');dirty=false;if(await save(s,what,side)){route()}else dirty=true};
  // Is it the area or the rule? This shows what the camera follows right now, and where.
  const seenBox=h('div'),seenList=()=>{const inside=a=>here.filter(x=>(x.areas||[]).includes(a.id));seenBox.replaceChildren(h('div',{class:'list'},c.areas.map(a=>{const x=inside(a);return h('button',{type:'button',class:'item',onclick:()=>pick(a)},h('div',{},h('b',{},a.name),h('small',{},kindName(a.kind)+', after '+stay(a.seconds)),x.length?h('div',{class:'row small'},'Came in: ',x.map(y=>pill(upper(plain(y.label))+' for '+stay(y.for),'warn'))):'',resting(a.id)&&h('small',{},pill('Open now: this rule has a pause'))))})),here.length?h('p',{class:'hint'},'The camera follows now: '+here.map(x=>plain(x.label)).join(', ')+'.'):h('p',{class:'hint'},'The camera follows nothing at this moment.'))};
  function list(){
    const free=(industry?.areas||[]).filter(t=>!s.cameras.some(x=>x.areas.some(a=>a.name===t.name)));
    side.replaceChildren(h('h2',{},'Areas of '+c.name),h('p',{},c.areas.length?'Click an area to change it. A person is in an area when the feet are.':'An area is a part of the picture with its own rule.'),
      seenBox,h('br'),
      free.length?h('div',{},h('h3',{},'Ready areas for '+industry.name.toLowerCase()),h('p',{class:'soft small'},'Choose one, then draw it.'),h('div',{class:'choices'},free.map(t=>h('button',{type:'button',class:'choice',onclick:()=>add(t)},h('b',{},t.name),h('span',{},t.why)))),h('br')):!industry?h('p',{class:'note info'},'Say what kind of place this is, and Arivien offers ready areas.',h('a',{href:'#/setup/place'},'Choose now')):'',
      btn('Draw an own area',()=>add(),c.areas.length||free.length?'':'go','plus'));seenList();
  }
  const alsoHint=a=>{const need=[];if(a.also?.includes('vehicle')&&!c.watch.includes('vehicle'))need.push('vehicles');if(a.also?.includes('animal')&&!c.watch.includes('animal'))need.push('animals');if(a.also?.includes('thing')&&!c.things?.length)need.push('things');
    return need.length?h('small',{},'This camera does not look for '+need.join(' and ')+' yet. ',h('a',{href:'#/setup/camera/'+c.id},'Choose it at the camera')):h('small',{},'They give an information, not an alert that needs an answer. People always count.')};
  function form(){
    const a=now,p=at+c.areas.indexOf(a)+'.',open=h('div'),drawOpen=()=>open.replaceChildren(a.hours==='own'?hoursEditor(a.open,p+'open'):a.hours==='site'?h('p',{class:'hint'},s.site.hours.length?'Opening hours: '+s.site.hours.join(', '):'No opening hours are set yet, so the rule always applies. ',!s.site.hours.length&&h('a',{href:'#/setup/place'},'Set them')):'');
    const time=a.kind==='closed'||a.kind==='watched'||a.kind==='counted'?'After how many seconds':'How long is too long (seconds)';
    drawOpen();
    side.replaceChildren(h('h2',{},a.id?a.name:'New area'),
      h('div',{class:'f','data-field':p+'points'},h('div',{class:'row'},drawing?[btn('Done',()=>a.points.length>2?done():toast('Click at least three corners.'),'go','check'),btn('Undo last corner',undo,'','undo')]:btn(a.points.length?'Draw again':'Draw on the picture',begin,a.points.length?'':'go','area'),btn('Whole picture',full)),h('small',{},drawing?'As many corners as you need, up to '+MOST+'. Draw around the floor: a person counts where the feet are.':'Drag a white corner to move it. Drag a small green point to add a corner. Double-click a corner to remove it.')),
      field('Name',text(a.name,v=>{a.name=v;dirty=true;paint()},{maxlength:60}),null,p+'name'),
      h('div',{class:'f'},h('span',{class:'l'},'What is the rule?'),cards(a.kind,areaKinds,v=>{const long=k=>['waiting','valuable','loading'].includes(k);if(long(v)!==long(a.kind))a.seconds=long(v)?(v==='loading'?600:60):5;a.kind=v;dirty=true;paint();form()}),a.kind==='counted'&&h('small',{},'There is no alert from this area. You find the numbers under Reports.')),
      h('div',{class:'f'},h('span',{class:'l'},'What else counts here?'),h('div',{class:'row'},[!['watched','counted'].includes(a.kind)&&['vehicle','Vehicles'],['animal','Animals'],['thing','Things']].filter(Boolean).map(([k,t])=>tick((a.also||[]).includes(k),t,null,on=>{a.also=on?[...a.also||[],k]:a.also.filter(x=>x!==k);dirty=true;form()}))),alsoHint(a)),
      field('When does it apply?',choose(a.hours,[['always','Always'],['site','Outside the opening hours'],['own','Outside its own hours']],v=>{a.hours=v;if(v==='own'&&!a.open.length)a.open=['mon-fri 09:00-18:00'];dirty=true;drawOpen()}),null,p+'hours'),open,
      field(time,number(a.seconds,v=>{a.seconds=v;dirty=true},{min:5,max:3600}),'At least 5. More seconds give fewer false alarms.',p+'seconds'),
      saveRow('Save area',()=>store('Area '+a.name+(a.id?' changed':' added')),btn('Cancel',()=>{dirty=false;route()},'plain'),btn('Remove',()=>{const gone=()=>{c.areas=c.areas.filter(x=>x!==a);now=null;if(!a.id){dirty=false;paint();return list()}store('Area '+a.name+' removed')};a.id?confirmBox('Remove '+a.name+'?','Arivien stops watching this area. Old alerts stay.','Remove',gone):gone()},'bad')));
  }
  const tabs=h('div',{class:'tabs'},s.cameras.map(x=>h('button',{type:'button',role:'tab','aria-selected':String(x===c),onclick:()=>{if(!dirty||confirm('Leave without saving?')){dirty=false;location.hash='#/setup/areas/'+x.id}}},x.name)));
  box.append(head('Areas','Draw on the picture where a rule applies.'),s.cameras.length>1?tabs:'',h('div',{class:'cols'},h('div',{},tip,draw),side));list();
};

// ---- phone ----
const reported=(what,since,done)=>{let n=0;const t=setInterval(()=>{const s=status[what];if(s?.tested_at>since){clearInterval(t);done(s.state==='ok'?'':s.error||'It did not work.')}else if(++n>25){clearInterval(t);done('No answer within 25 seconds.')}else pulse()},1000)};
const trial={};   // what to try after the next save
const tester=(what,good)=>{const out=h('span'),b=btn('Send a test',()=>busy(b,'Sending',async()=>{const since=Date.now()/1000-1;out.replaceChildren();await api('/settings/api/test',{what});await new Promise(ok=>reported(what,since,e=>{out.replaceChildren(e?pill(e,'bad'):pill(good,'ok'));ok()}))}));if(trial[what]){trial[what]=false;setTimeout(()=>b.click(),1200)}return h('div',{class:'row'},b,out)};
pages['setup/phone']=async box=>{
  await state();const s=copy(S.settings),p=s.phone,body=h('div'),was=p.way;
  const share=()=>[h('section',{class:'panel'},h('h2',{},'What the message says'),tick(p.details,'Area, camera and time','Off: only "Person in a closed area". The message goes through a service outside this building.',v=>p.details=v),tick(p.everything,'Also alerts that need no answer','For example "Person came in".',v=>p.everything=v),tick(p.pictures,'The blurred picture','People are blurred. The picture still leaves this building through '+(p.way==='telegram'?'Telegram':p.server==='https://ntfy.sh'||!p.server?'ntfy.sh':'your ntfy server')+'. Video never does.',v=>p.pictures=v),
    field('Address that opens when you tap the message',text(s.link,v=>s.link=v,{placeholder:location.origin}),'It works while the phone is in the same network as Arivien. From outside use a VPN; never open these ports to the internet.','link'),!s.link&&!['localhost','127.0.0.1'].includes(location.hostname)&&btn('Use '+location.origin,e=>{s.link=location.origin;draw()},'plain'))];
  const draw=()=>{
    body.replaceChildren();
    if(p.way==='off')body.append(h('p',{class:'note info'},'The Arivien app does not need any of this. Everybody switches it on for their own phone: ',h('a',{href:'#/app'},'open "App"'),'.'),...share());
    if(p.way==='ntfy')body.append(h('section',{class:'panel'},was==='ntfy'?h('ol',{class:'steps'},
      h('li',{},h('h2',{},'Install the app "ntfy" on the phone'),h('p',{class:'soft'},'It is free, in Google Play and in the App Store.')),
      h('li',{},h('h2',{},'Connect the phone'),h('div',{class:'cols'},h('div',{},h('p',{},h('b',{},'Android: '),'scan this code with the camera of the phone.'),h('p',{},h('b',{},'iPhone: '),'in the app press + and type this channel:'),h('p',{class:'code'},p.topic),p.server!=='https://ntfy.sh'&&h('p',{},'Server: ',h('code',{},p.server))),qr())),
      h('li',{},h('h2',{},'Try it'),tester('phone','Sent. Look at your phone.')))
      :h('p',{class:'note info'},'Press Save. Arivien then makes a secret channel and shows the code for your phone.'),
      h('details',{class:'more'},h('summary',{},'Own ntfy server'),field('Server',text(p.server,v=>p.server=v,{placeholder:'https://ntfy.sh'}),null,'phone.server'),field('Access token',h('input',{type:'password',autocomplete:'new-password',placeholder:p.has_token?'Stored':'',oninput:e=>p.token=e.target.value||null}),null,'phone.token')),
      h('p',{class:'hint'},'Everybody who knows the channel can read the messages. Share it only with people who should get alerts.')),...share());
    if(p.way==='telegram'){
      const known=was==='telegram'&&p.has_token,found=h('div');
      const store=async()=>{trial.phone=!!p.chat;if(await save(s,'Telegram connected',box))route()};
      const look=btn('Find my number',()=>busy(look,'Looking',async()=>{
        const since=Date.now()/1000-1;found.replaceChildren();await api('/settings/api/test',{what:'chats'});
        const c=await new Promise(ok=>{let n=0;const t=setInterval(async()=>{await pulse();const c=status.phone?.chats;if(c?.at>since||++n>20){clearInterval(t);ok(c?.at>since?c:{error:'No answer within 20 seconds.'})}},1000)});
        found.replaceChildren(c.error?h('p',{class:'note bad'},c.error):h('div',{class:'list'},c.list.map(x=>h('button',{type:'button',class:'item',onclick:()=>{p.chat=x.id;store()}},h('div',{},h('b',{},x.name||'Chat '+x.id),h('small',{class:'num'},(x.id.startsWith('-')?'Group ':'Person ')+x.id)),pill('Send alerts here','ok')))));
      }),'go');
      body.append(h('section',{class:'panel'},h('ol',{class:'steps'},
        h('li',{},h('h2',{},'Make a bot'),h('p',{class:'soft'},'In Telegram open the chat @BotFather and write /newbot. Choose two names. It answers with a token such as 123456789:AAE...'),field('Token of the bot',h('input',{type:'password',autocomplete:'new-password',placeholder:known?'Stored. Paste to change it':'',oninput:e=>p.token=e.target.value.trim()||null}),null,'phone.token'),!known&&btn('Save the token',()=>{p.chat='';store()},'go')),
        known&&h('li',{},h('h2',{},'Say who gets the messages'),h('p',{class:'soft'},'Open your new bot in Telegram, press Start and write "hello". For a group: add the bot to the group and write /hello there.'),look,found,h('br'),
          h('details',{class:'more',open:!!p.chat},h('summary',{},p.chat?'Number of the chat':'I know the number'),field('Number of the chat',text(p.chat,v=>p.chat=v.trim(),{inputmode:'numeric'}),'Groups start with a minus','phone.chat'))),
        known&&p.chat&&h('li',{},h('h2',{},'Try it'),tester('phone','Sent. Look at your phone.')))),...known?share():[]);
      if(!known)return;
    }
    body.append(h('br'),saveRow('Save',async()=>{const o=S.settings.phone;trial.phone=p.way!=='off'&&(p.way!=='telegram'||p.chat)&&(was!==p.way||!!p.token||o.server!==p.server||o.chat!==p.chat);if(await save(s,p.way==='off'?'Phone alerts switched off':'Phone alerts changed',box))route()}));
  };
  const qr=()=>{const d=h('div',{class:'qr'});if(S.phone_qr){const doc=new DOMParser().parseFromString(S.phone_qr,'image/svg+xml').documentElement;doc.setAttribute('role','img');doc.setAttribute('aria-label','Code for the phone');d.append(doc)}return d};
  const badge=h('span'),bad=h('div');
  const show=()=>{const t=status.phone||{},last=Math.max(t.tested_at||0,t.sent_at||0);
    badge.replaceChildren(t.state==='ok'?pill(last?'Works, last message '+clock(last):'On, not tried yet',last?'ok':''):t.state==='failing'?pill('Does not work','bad'):t.state==='unfinished'?pill('Not finished','warn'):pill('Off'));
    bad.replaceChildren(t.state==='failing'?h('p',{class:'note bad'},t.error):'')};
  show();const timer=setInterval(show,1000);leave=()=>clearInterval(timer);
  box.append(head('Phone alerts','Alerts reach you when nobody looks at this screen.',badge),bad,
    h('section',{class:'panel'},cards(p.way,[['off','Only the Arivien app','Everybody switches it on under "App"'],['ntfy','App "ntfy"','Easiest: scan a code, done'],['telegram','Telegram','For groups, needs a bot']],v=>{p.way=v;draw()})),h('br'),body);draw();
};

// ---- Home Assistant ----
pages['setup/home']=async box=>{
  await state();const s=copy(S.settings),x=s.home,body=h('div'),areaOf=S.settings.cameras.flatMap(c=>c.areas).find(a=>a.kind==='closed'),node='arivien_'+(x.id||'site');
  const draw=()=>{body.replaceChildren(!x.on?'':h('div',{},h('section',{class:'panel'},h('ol',{class:'steps'},
      h('li',{},h('h2',{},'Prepare Home Assistant'),h('p',{class:'soft'},'You need a running Home Assistant with an MQTT broker. In Home Assistant: Settings, Apps (older versions: Add-ons): install "Mosquitto broker" and start it. Then Settings, Devices & services: add "MQTT". Make a user for Arivien under Settings, People, Users.')),
      h('li',{},h('h2',{},'Say where it is'),h('div',{class:'two'},field('Address of Home Assistant',text(x.host,v=>x.host=v.trim(),{placeholder:'192.168.1.10'}),'The number of the computer that runs Home Assistant','home.host'),field('Port',number(x.port,v=>x.port=v||1883,{min:1,max:65535}),'1883 in most cases','home.port')),
        h('div',{class:'two'},field('User',text(x.user,v=>x.user=v,{autocomplete:'off',autocapitalize:'none'}),null,'home.user'),field('Password',h('input',{type:'password',autocomplete:'new-password',placeholder:x.has_password?'Stored. Type to change it':'',oninput:e=>x.password=e.target.value||null}),null,'home.password'))),
      h('li',{},h('h2',{},'Look in Home Assistant'),h('p',{class:'soft'},'After Save, a device "Arivien '+(s.site.name||'')+'" appears under Devices by itself.'),S.settings.home.on&&tester('home','Home Assistant has it: see "Last alert".')))),
      h('section',{class:'panel'},tick(x.pictures,'Also send the blurred picture of an alert',null,v=>x.pictures=v),h('p',{class:'hint'},'The way to Home Assistant is not encrypted. Keep both in the same trusted network.')),
      h('section',{class:'panel'},h('h2',{},'What you can do with it'),h('p',{},'Each area is a sensor that is on for one minute after an alert. "Needs an answer" stays on until somebody answers in Arivien. For example, light and siren at night:'),
        h('div',{class:'code'},`alias: Arivien siren\ntriggers:\n  - trigger: state\n    entity_id: binary_sensor.${node}_area_${areaOf?.id||'store_room'}\n    to: "on"\nactions:\n  - action: light.turn_on\n    target: { entity_id: light.yard }\n  - action: siren.turn_on\n    target: { entity_id: siren.gate }`))),
    h('br'),saveRow('Save',async()=>{trial.home=false;if(await save(s,x.on?'Home Assistant connected':'Home Assistant switched off',box))route()}))};
  const badge=h('span'),bad=h('div'),show=()=>{const st=status.home?.state;badge.replaceChildren(pill({ok:'Connected',failing:'Not connected'}[st]||'Off',{ok:'ok',failing:'bad'}[st]));bad.replaceChildren(st==='failing'?h('p',{class:'note bad'},status.home.error):'')};
  show();const timer=setInterval(show,1000);leave=()=>clearInterval(timer);
  box.append(head('Home Assistant','An extra: lamps, sirens and speakers can react to alerts. Arivien works without it.',badge),bad,h('section',{class:'panel'},tick(x.on,'Connect Arivien to Home Assistant','Answers to alerts stay in Arivien. Home Assistant only gets to know about them.',v=>{x.on=v;draw()})),h('br'),body);draw();
};

// ---- users ----
const roles=[['guard','Answers alerts','Sees everything and answers alerts'],['viewer','Looks only','Sees pictures, alerts and reports'],['admin','Administrator','Also changes settings and users']];
pages['setup/users']=async box=>{
  await state();const list=h('div');
  const change=async(b,done)=>{const r=await api('/settings/api/users',b);S.users=r.users;await refresh();draw();toast(done)};
  const fresh=()=>{const a=crypto.getRandomValues(new Uint8Array(12)),l='abcdefghjkmnpqrstuvwxyz23456789';return [...a].map(x=>l[x%l.length]).join('')};
  const edit=u=>{
    let role=u?.role||'guard';const n=text(u?.name||'',()=>{},{autocomplete:'off',autocapitalize:'none',maxlength:40,disabled:!!u}),pw=text(u?'':fresh(),()=>{},{autocomplete:'off',spellcheck:'false',placeholder:'Empty: the password stays'}),err=h('p',{class:'err'});
    const go=btn(u?'Save':'Add',async()=>{err.textContent='';try{await change({name:n.value.trim(),role,...pw.value&&{password:pw.value}},u?'Saved.':n.value+' can sign in now.');$('dialog').close()}catch(e){err.textContent=e.message}},'go');
    dialog([h('h2',{},u?u.name:'Add a user'),field('Name to sign in',n,'Small letters and numbers'),field('Password',pw,u?'A new password signs this person out everywhere.':'Give it to the person now. It is not shown again.'),h('div',{class:'f'},h('span',{class:'l'},'May do'),cards(role,roles,v=>role=v)),h('div',{class:'f'},err),h('div',{class:'end'},btn('Cancel',()=>$('dialog').close()),go)]);
  };
  const draw=()=>list.replaceChildren(h('div',{class:'panel scroll'},h('table',{},h('thead',{},h('tr',{},h('th',{},'Name'),h('th',{},'May do'),h('th'))),h('tbody',{},S.users.map(u=>h('tr',{},h('td',{},h('b',{},u.name),u.name===site.person?' (you)':'',u.first_password&&h('div',{},pill('Still uses the first password','warn')),u.factor?h('div',{},pill('Password and code','ok')):u.role==='admin'&&h('div',{},pill('Password only','warn'))),h('td',{},roles.find(r=>r[0]===u.role)[1]),
    h('td',{},h('div',{class:'row'},btn('Change',()=>edit(u)),u.factor&&u.name!==site.person&&btn('Phone is gone',()=>confirmBox('Switch the codes of '+u.name+' off?','Then the password alone is enough. Do this only when you know that '+u.name+' asked for it.','Switch off',()=>change({do:'factor_off',name:u.name},'The codes are off.').catch(e=>toast(e.message)))),u.name!==site.person&&btn('Remove',()=>confirmBox('Remove '+u.name+'?','This person is signed out at once. Their old answers stay in the record.','Remove',()=>change({do:'remove',name:u.name},'Removed.').catch(e=>toast(e.message))),'bad')))))))));
  box.append(head('Users','Give everybody an own login. Then you can see who answered an alert.',btn('Add a user',()=>edit(),'go','plus')),list);draw();
};

// ---- who looked ----
pages['setup/views']=async box=>{
  const {views,days}=await api('/settings/api/views'),who=h('select',{'aria-label':'Person'},h('option',{value:''},'Everybody'),[...new Set(views.map(v=>v.person))].sort().map(n=>h('option',{value:n},n)));
  const what={live:'Live picture',film:'Recording',photo:'Clear photo of an alert',video:'Video of an alert',recorder:'Camera program'},rows=h('tbody');
  const which=v=>v.what==='live'||v.what==='film'?cameraName(v.which)+(v.span?', '+clock(v.span[0])+' to '+clock(v.span[1]):''):v.what==='recorder'?'All cameras':'Seen '+clock(parseFloat(v.which));
  const draw=()=>rows.replaceChildren(...views.filter(v=>!who.value||v.person===who.value).map(v=>h('tr',{},h('td',{},clock(v.at)),h('td',{},h('b',{},v.person)),h('td',{},what[v.what]||v.what),h('td',{},which(v)))));
  who.onchange=draw;
  box.append(head('Who looked','Everybody who saw a picture or video that is not blurred. The same person at the same thing counts once in ten minutes. Kept for '+days+' days.',views.length?who:''),
    views.length?h('div',{class:'panel scroll'},h('table',{},h('thead',{},h('tr',{},['When','Who','What','Which'].map(t=>h('th',{},t)))),rows)):h('div',{class:'panel empty'},h('b',{},'Nobody has looked yet'),'Blurred pictures of alerts are not listed here.'));draw();
};

// ---- system ----
pages['setup/system']=async box=>{
  await state();const s=copy(S.settings),parts=h('div'),more=h('div');
  const show=()=>{const d=status.disk;parts.replaceChildren(status.trouble?h('p',{class:'note bad'},'The settings files have a mistake and are not used: '+status.trouble):'',h('table',{},h('tbody',{},[['Cameras and recording'+(status.recorder_version?' (Frigate '+status.recorder_version.split('-')[0]+')':''),status.recorder],...Object.entries(status.parts||{})].map(([n,ok])=>h('tr',{},h('td',{},n),h('td',{class:'num'},pill(ok?'Runs':'Stopped or starting',ok?'ok':'bad')))))),d?.total_gb?h('p',{class:'hint'},`Disk for recordings: ${d.free_gb} of ${d.total_gb} GB free`):'',status.speed?.ms?quick():'');
    more.replaceChildren(status.dashboards?h('p',{},link('Open the dashboards','https://'+location.hostname+':8445/')):h('div',{},h('p',{},'Load and memory of every part, for technicians. They are not switched on. On the computer that runs Arivien:'),h('div',{class:'code'},'sh scripts/install.sh --dashboards')))};
  const quick=()=>{const {ms,slow}=status.speed,can=Math.floor(1000/ms);return h('p',{class:slow.length?'note bad':'hint'},slow.length?'This computer is too slow for its cameras: '+slow.map(id=>site.cameras.find(c=>c.id===id)?.name||id).join(', ')+' miss pictures, so people can be seen late or not at all. Use the small stream of the cameras, fewer cameras, or a detection chip such as Hailo or Coral.':`Recognition takes ${Math.round(ms)} ms for one picture, so this computer can check about ${can} pictures a second.`)};
  show();const timer=setInterval(show,5000);leave=()=>clearInterval(timer);
  box.append(head('System','Version '+S.version,link('Camera program','https://'+location.hostname+':8444/')),h('div',{class:'cols'},
    h('div',{},h('section',{class:'panel'},h('h2',{},'How long things are kept'),h('br'),h('div',{class:'two'},field('Video (days)',number(s.keep.video_days,v=>s.keep.video_days=v,{min:0,max:365}),'0: no video at all','keep.video_days'),field('Pictures (days)',number(s.keep.picture_days,v=>s.keep.picture_days=v,{min:1,max:365}),null,'keep.picture_days')),
        field('Pause between equal alerts (seconds)',number(s.alerts.pause_s,v=>s.alerts.pause_s=v,{min:0,max:3600}),'The same kind of event in the same area gives one alert in this time.','alerts.pause_s'),saveRow('Save',async()=>{if(await save(s,'Storage and alert pause',box))route()})),
      h('section',{class:'panel'},h('h2',{},'Changes'),h('p',{},'Every saved version of the settings. You can go back to each of them.'),S.history.length?h('div',{class:'scroll'},h('table',{},h('tbody',{},S.history.map((v,i)=>h('tr',{},h('td',{},h('b',{},v.what||'Settings changed'),h('div',{class:'soft small'},v.by+', '+clock(v.at))),h('td',{class:'num'},i?btn('Go back to this',()=>confirmBox('Go back?','The settings from '+clock(v.at)+' count again. Passwords of users do not change.','Go back',async()=>{try{await api('/settings/api/back',{revision:v.revision});await refresh();toast('The old settings count again.');route()}catch(e){toast(e.message)}})):pill('Now','ok'))))))):h('p',{class:'soft'},'Nothing was changed on this screen yet.'))),
    h('div',{},h('section',{class:'panel'},h('h2',{},'Is everything running?'),h('br'),parts),h('section',{class:'panel'},h('h2',{},'Dashboards'),h('br'),more),h('section',{class:'panel'},h('h2',{},'What recognises, and what decides'),h('br'),h('p',{},'A small recognition model in the camera program finds people, vehicles, animals and things. Fixed rules decide about alerts. Neither needs the internet.'),h('br'),h('p',{class:'soft'},'A language model such as MiniCPM can also describe the blurred picture in words. It is an extra and needs its own fast computer or graphics card: see docs/04-local-setup.md. It never decides about an alert.')))));
};

start();
