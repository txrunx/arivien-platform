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
  box.append(h('div',{class:'cams'},list.map(c=>h('div',{class:'panel'},camera(site.cameras.find(x=>x.id===c.id)||{...c,areas:[]}),h('div',{class:'head'},h('div',{},h('h2',{},c.name),h('p',{class:'small'},many(c.areas.length,'area')+', '+(c.record?'records video':'no video'))),statePill(c.enabled?status.cameras?.[c.id]:'off')),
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
pages['setup/camera']=async(box,id='new')=>{
  await state();const s=copy(S.settings),fresh=id==='new',old=s.cameras.find(c=>c.id===id);
  if(!fresh&&!old)return box.append(head('Camera'),h('div',{class:'panel empty'},h('b',{},'This camera is gone'),link('All cameras','#/setup/cameras')));
  const c=old||{id:'',name:'',address:'',small:'',user:'',password:null,enabled:true,record:true,watch:['person','vehicle'],size:null,areas:[]};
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
  let now=null,drawing=false,dirty=false;
  const img=h('img',{alt:'Picture of '+c.name}),pic=svg('svg',{preserveAspectRatio:'none'}),tip=h('p',{class:'tip note info',hidden:true}),none=h('div',{class:'none'},icon('live'),'Waiting for the camera'),draw=h('div',{class:'draw'},img,none,pic),side=h('div',{class:'panel'});
  let live=true;const next=()=>{if(live)img.src='/camera/live/'+encodeURIComponent(c.id)+'?t='+Date.now()};
  draw.style.aspectRatio=c.size?c.size.join('/'):'16/9';
  img.onload=()=>{none.hidden=true;draw.style.aspectRatio='';paint();setTimeout(next,1500)};img.onerror=()=>setTimeout(next,3000);next();
  const size=new ResizeObserver(()=>paint());size.observe(draw);
  const guard=e=>{if(dirty)e.preventDefault()};addEventListener('beforeunload',guard);
  leave=()=>{live=false;size.disconnect();removeEventListener('beforeunload',guard)};
  const place=e=>{const r=pic.getBoundingClientRect(),f=v=>Math.min(1,Math.max(0,v));return [f((e.clientX-r.left)/r.width),f((e.clientY-r.top)/r.height)]};
  const say=t=>{tip.textContent=t;tip.hidden=!t};
  function paint(){
    const W=draw.clientWidth,H=draw.clientHeight;if(!W||!H)return;pic.setAttribute('viewBox',`0 0 ${W} ${H}`);
    pic.replaceChildren(...c.areas.flatMap(a=>{
      if(!a.points.length)return [];
      const on=a===now,p=svg('polygon',{class:a.kind+(on?' now':now?' dim':''),points:a.points.map(q=>q[0]*W+','+q[1]*H).join(' ')});
      p.onclick=e=>{if(!drawing){e.stopPropagation();pick(a)}};
      const t=svg('text',{x:Math.min(...a.points.map(q=>q[0]))*W+8,y:Math.min(...a.points.map(q=>q[1]))*H+22},a.name);
      if(!on)return [p,t];
      const dots=a.points.map((q,i)=>{
        const d=svg('circle',{cx:q[0]*W,cy:q[1]*H,r:9,tabindex:0,role:'button','aria-label':'Corner '+(i+1)});
        d.onpointerdown=e=>{
          if(drawing){if(i===0&&a.points.length>2){e.stopPropagation();stop()}return}
          e.preventDefault();d.setPointerCapture(e.pointerId);
          d.onpointermove=m=>{a.points[i]=place(m);dirty=true;d.setAttribute('cx',a.points[i][0]*W);d.setAttribute('cy',a.points[i][1]*H);p.setAttribute('points',a.points.map(q=>q[0]*W+','+q[1]*H).join(' '))};
          d.onpointerup=()=>{d.onpointermove=null;paint()};
        };
        d.onclick=e=>e.stopPropagation();
        d.ondblclick=()=>{if(!drawing&&a.points.length>3){a.points.splice(i,1);dirty=true;paint()}};
        d.onkeydown=e=>{const m={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key];if(!m)return;e.preventDefault();a.points[i]=[0,1].map(k=>Math.min(1,Math.max(0,a.points[i][k]+m[k]*.01)));dirty=true;paint();pic.querySelectorAll('circle')[i].focus()};
        return d;
      });
      return [p,t,...dots];
    }));
  }
  pic.onclick=e=>{
    if(!drawing||!now)return;
    now.points.push(place(e));dirty=true;const n=now.points.length;
    say(n<3?`Corner ${n}. Click the next corner.`:'Click more corners, or press "Done drawing".');paint();form();
  };
  const begin=()=>{now.points=[];drawing=true;draw.classList.add('on');say('Click the first corner of the area on the picture.');paint();form()};
  const stop=()=>{drawing=false;draw.classList.remove('on');say('');paint();form()};
  const pick=a=>{now=a;drawing=false;draw.classList.remove('on');say('');paint();a?form():list()};
  const add=t=>{
    let name=t?.name||'New area',n=2;const taken=new Set(s.cameras.flatMap(x=>x.areas).map(a=>a.name.toLowerCase()));while(taken.has(name.toLowerCase()))name=(t?.name||'New area')+' '+n++;
    const {why,...ready}=t||{};now={id:'',kind:'closed',hours:'always',open:[],seconds:5,...copy(ready),name,points:[]};c.areas.push(now);dirty=true;begin();
  };
  const full=()=>{now.points=[[0,0],[1,0],[1,1],[0,1]];dirty=true;stop()};
  const store=async what=>{if(c.areas.some(a=>a.points.length<3))return toast('Draw the area on the picture first, with at least three corners.');dirty=false;if(await save(s,what,side)){route()}else dirty=true};
  function list(){
    const free=(industry?.areas||[]).filter(t=>!s.cameras.some(x=>x.areas.some(a=>a.name===t.name)));
    side.replaceChildren(h('h2',{},'Areas of '+c.name),h('p',{},c.areas.length?'Click an area to change it.':'An area is a part of the picture with its own rule.'),
      h('div',{class:'list'},c.areas.map(a=>h('button',{type:'button',class:'item',onclick:()=>pick(a)},h('div',{},h('b',{},a.name),h('small',{},kindName(a.kind)+', after '+stay(a.seconds)))))),h('br'),
      free.length?h('div',{},h('h3',{},'Ready areas for '+industry.name.toLowerCase()),h('p',{class:'soft small'},'Choose one, then draw it.'),h('div',{class:'choices'},free.map(t=>h('button',{type:'button',class:'choice',onclick:()=>add(t)},h('b',{},t.name),h('span',{},t.why)))),h('br')):!industry?h('p',{class:'note info'},'Say what kind of place this is, and Arivien offers ready areas.',h('a',{href:'#/setup/place'},'Choose now')):'',
      btn('Draw an own area',()=>add(),c.areas.length||free.length?'':'go','plus'));
  }
  function form(){
    const a=now,p=at+c.areas.indexOf(a)+'.',open=h('div'),drawOpen=()=>open.replaceChildren(a.hours==='own'?hoursEditor(a.open,p+'open'):a.hours==='site'?h('p',{class:'hint'},s.site.hours.length?'Opening hours: '+s.site.hours.join(', '):'No opening hours are set yet, so the rule always applies. ',!s.site.hours.length&&h('a',{href:'#/setup/place'},'Set them')):'');
    const time=a.kind==='closed'||a.kind==='watched'||a.kind==='counted'?'After how many seconds':'How long is too long (seconds)';
    drawOpen();
    side.replaceChildren(h('h2',{},a.id?a.name:'New area'),
      h('div',{class:'f','data-field':p+'points'},h('div',{class:'row'},drawing?btn('Done drawing',()=>a.points.length>2?stop():toast('Click at least three corners.'),'go','check'):btn(a.points.length?'Draw again':'Draw on the picture',begin,a.points.length?'':'go','area'),btn('Whole picture',full)),h('small',{},drawing?'Click the corners one after the other.':'Drag a corner to move it. Double-click a corner to remove it.')),
      field('Name',text(a.name,v=>{a.name=v;dirty=true;paint()},{maxlength:60}),null,p+'name'),
      h('div',{class:'f'},h('span',{class:'l'},'What is the rule?'),cards(a.kind,areaKinds,v=>{const long=k=>['waiting','valuable','loading'].includes(k);if(long(v)!==long(a.kind))a.seconds=long(v)?(v==='loading'?600:60):5;a.kind=v;dirty=true;paint();form()})),
      field('When does it apply?',choose(a.hours,[['always','Always'],['site','Outside the opening hours'],['own','Outside its own hours']],v=>{a.hours=v;if(v==='own'&&!a.open.length)a.open=['mon-fri 09:00-18:00'];dirty=true;drawOpen()}),null,p+'hours'),open,
      field(time,number(a.seconds,v=>{a.seconds=v;dirty=true},{min:5,max:3600}),'At least 5. More seconds give fewer false alarms.',p+'seconds'),
      saveRow('Save area',()=>store('Area '+a.name+(a.id?' changed':' added')),btn('Cancel',()=>{dirty=false;route()},'plain'),btn('Remove',()=>{const gone=()=>{c.areas=c.areas.filter(x=>x!==a);now=null;if(!a.id){dirty=false;paint();return list()}store('Area '+a.name+' removed')};a.id?confirmBox('Remove '+a.name+'?','Arivien stops watching this area. Old alerts stay.','Remove',gone):gone()},'bad')));
  }
  const tabs=h('div',{class:'tabs'},s.cameras.map(x=>h('button',{type:'button',role:'tab','aria-selected':String(x===c),onclick:()=>{if(!dirty||confirm('Leave without saving?')){dirty=false;location.hash='#/setup/areas/'+x.id}}},x.name)));
  box.append(head('Areas','Draw on the picture where a rule applies.'),s.cameras.length>1?tabs:'',h('div',{class:'cols'},h('div',{},tip,draw),side));list();
};

// ---- phone ----
const reported=(what,since,done)=>{let n=0;const t=setInterval(()=>{const s=status[what];if(s?.tested_at>since){clearInterval(t);done(s.state==='ok'?'':s.error||'It did not work.')}else if(++n>25){clearInterval(t);done('No answer within 25 seconds.')}else pulse()},1000)};
const tester=(what,good)=>{const out=h('span'),b=btn('Send a test',()=>busy(b,'Sending',async()=>{const since=Date.now()/1000-1;out.replaceChildren();await api('/settings/api/test',{what});await new Promise(ok=>reported(what,since,e=>{out.replaceChildren(e?pill(e,'bad'):pill(good,'ok'));ok()}))}));return h('div',{class:'row'},b,out)};
pages['setup/phone']=async box=>{
  await state();const s=copy(S.settings),p=s.phone,body=h('div'),was=p.way;
  const share=()=>[h('section',{class:'panel'},h('h2',{},'What the message says'),tick(p.details,'Area, camera and time','Off: only "Person in a closed area". The message goes through a service outside this building.',v=>p.details=v),tick(p.everything,'Also alerts that need no answer','For example "Person came in".',v=>p.everything=v),
    field('Address that opens when you tap the message',text(s.link,v=>s.link=v,{placeholder:location.origin}),'It works while the phone is in the same network as Arivien.','link'),!s.link&&!['localhost','127.0.0.1'].includes(location.hostname)&&btn('Use '+location.origin,e=>{s.link=location.origin;draw()},'plain'))];
  const draw=()=>{
    body.replaceChildren();
    if(p.way==='ntfy')body.append(h('section',{class:'panel'},was==='ntfy'?h('ol',{class:'steps'},
      h('li',{},h('h2',{},'Install the app "ntfy" on the phone'),h('p',{class:'soft'},'It is free, in Google Play and in the App Store.')),
      h('li',{},h('h2',{},'Connect the phone'),h('div',{class:'cols'},h('div',{},h('p',{},h('b',{},'Android: '),'scan this code with the camera of the phone.'),h('p',{},h('b',{},'iPhone: '),'in the app press + and type this channel:'),h('p',{class:'code'},p.topic),p.server!=='https://ntfy.sh'&&h('p',{},'Server: ',h('code',{},p.server))),qr())),
      h('li',{},h('h2',{},'Try it'),tester('phone','Sent. Look at your phone.')))
      :h('p',{class:'note info'},'Press Save. Arivien then makes a secret channel and shows the code for your phone.'),
      h('details',{class:'more'},h('summary',{},'Own ntfy server'),field('Server',text(p.server,v=>p.server=v,{placeholder:'https://ntfy.sh'}),null,'phone.server'),field('Access token',h('input',{type:'password',autocomplete:'new-password',placeholder:p.has_token?'Stored':'',oninput:e=>p.token=e.target.value||null}),null,'phone.token')),
      h('p',{class:'hint'},'Everybody who knows the channel can read the messages. Share it only with people who should get alerts.')),...share());
    if(p.way==='telegram')body.append(h('section',{class:'panel'},h('ol',{class:'steps'},h('li',{},h('h2',{},'Make a bot'),h('p',{class:'soft'},'In Telegram write to @BotFather: /newbot. It gives you a token.'),field('Token',h('input',{type:'password',autocomplete:'new-password',placeholder:p.has_token&&was==='telegram'?'Stored. Paste to change it':'',oninput:e=>p.token=e.target.value||null}),null,'phone.token')),
      h('li',{},h('h2',{},'Say who gets the messages'),h('p',{class:'soft'},'Write "hello" to your new bot. Then write to @userinfobot: it tells you your number.'),field('Number of the chat',text(p.chat,v=>p.chat=v.trim(),{inputmode:'numeric'}),null,'phone.chat')),was==='telegram'&&h('li',{},h('h2',{},'Try it'),tester('phone','Sent. Look at your phone.')))),...share());
    body.append(h('br'),saveRow('Save',async()=>{if(await save(s,p.way==='off'?'Phone alerts switched off':'Phone alerts changed',box))route()}));
  };
  const qr=()=>{const d=h('div',{class:'qr'});if(S.phone_qr){const doc=new DOMParser().parseFromString(S.phone_qr,'image/svg+xml').documentElement;doc.setAttribute('role','img');doc.setAttribute('aria-label','Code for the phone');d.append(doc)}return d};
  box.append(head('Phone alerts','Alerts reach you when nobody looks at this screen.',status.phone?.state==='ok'?pill('On','ok'):status.phone?.state==='failing'?pill('Fails','bad'):pill('Off')),
    status.phone?.state==='failing'?h('p',{class:'note bad'},status.phone.error):'',
    h('section',{class:'panel'},cards(p.way,[['off','No phone','Alerts are only on this screen'],['ntfy','App "ntfy"','Easiest: scan a code, done'],['telegram','Telegram','For groups, needs a bot']],v=>{p.way=v;draw()})),h('br'),body);draw();
};

// ---- Home Assistant ----
pages['setup/home']=async box=>{
  await state();const s=copy(S.settings),x=s.home,body=h('div'),st=status.home?.state;
  const areaOf=S.settings.cameras.flatMap(c=>c.areas).find(a=>a.kind==='closed'),node='arivien_'+(x.id||'site');
  const draw=()=>{body.replaceChildren(!x.on?'':h('div',{},h('section',{class:'panel'},h('ol',{class:'steps'},
      h('li',{},h('h2',{},'Prepare Home Assistant'),h('p',{class:'soft'},'Settings, Apps (older versions: Add-ons): install "Mosquitto broker" and start it. Then Settings, Devices & services: add "MQTT". Make a user for Arivien under Settings, People, Users.')),
      h('li',{},h('h2',{},'Say where it is'),h('div',{class:'two'},field('Address of Home Assistant',text(x.host,v=>x.host=v.trim(),{placeholder:'192.168.1.10'}),null,'home.host'),field('Port',number(x.port,v=>x.port=v||1883,{min:1,max:65535}),'1883 in most cases','home.port')),
        h('div',{class:'two'},field('User',text(x.user,v=>x.user=v,{autocomplete:'off',autocapitalize:'none'}),null,'home.user'),field('Password',h('input',{type:'password',autocomplete:'new-password',placeholder:x.has_password?'Stored. Type to change it':'',oninput:e=>x.password=e.target.value||null}),null,'home.password'))),
      h('li',{},h('h2',{},'Look in Home Assistant'),h('p',{class:'soft'},'After Save, a device "Arivien '+(s.site.name||'')+'" appears under Devices by itself.'),S.settings.home.on&&tester('home','Home Assistant has it: see "Last alert".')))),
      h('section',{class:'panel'},tick(x.pictures,'Also send the blurred picture of an alert',null,v=>x.pictures=v),h('p',{class:'hint'},'The way to Home Assistant is not encrypted. Keep both in the same trusted network.')),
      h('section',{class:'panel'},h('h2',{},'What you can do with it'),h('p',{},'Each area is a sensor that is on for one minute after an alert. "Needs an answer" stays on until somebody answers in Arivien. For example, light and siren at night:'),
        h('div',{class:'code'},`alias: Arivien siren\ntriggers:\n  - trigger: state\n    entity_id: binary_sensor.${node}_area_${areaOf?.id||'store_room'}\n    to: "on"\nactions:\n  - action: light.turn_on\n    target: { entity_id: light.yard }\n  - action: siren.turn_on\n    target: { entity_id: siren.gate }`))),
    h('br'),saveRow('Save',async()=>{if(await save(s,x.on?'Home Assistant connected':'Home Assistant switched off',box))route()}))};
  box.append(head('Home Assistant','Lamps, sirens and speakers can react to alerts.',pill({ok:'Connected',failing:'Not connected'}[st]||'Off',{ok:'ok',failing:'bad'}[st])),st==='failing'?h('p',{class:'note bad'},status.home.error):'',h('section',{class:'panel'},tick(x.on,'Connect Arivien to Home Assistant','Answers to alerts stay in Arivien. Home Assistant only gets to know about them.',v=>{x.on=v;draw()})),h('br'),body);draw();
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
  const draw=()=>list.replaceChildren(h('div',{class:'panel scroll'},h('table',{},h('thead',{},h('tr',{},h('th',{},'Name'),h('th',{},'May do'),h('th'))),h('tbody',{},S.users.map(u=>h('tr',{},h('td',{},h('b',{},u.name),u.name===site.person?' (you)':'',u.first_password&&h('div',{},pill('Still uses the first password','warn'))),h('td',{},roles.find(r=>r[0]===u.role)[1]),
    h('td',{},h('div',{class:'row'},btn('Change',()=>edit(u)),u.name!==site.person&&btn('Remove',()=>confirmBox('Remove '+u.name+'?','This person is signed out at once. Their old answers stay in the record.','Remove',()=>change({do:'remove',name:u.name},'Removed.').catch(e=>toast(e.message))),'bad')))))))));
  box.append(head('Users','Give everybody an own login. Then you can see who answered an alert.',btn('Add a user',()=>edit(),'go','plus')),list);draw();
};

// ---- system ----
pages['setup/system']=async box=>{
  await state();const s=copy(S.settings),parts=h('div'),st=status;
  const show=()=>{const d=status.disk;parts.replaceChildren(status.trouble?h('p',{class:'note bad'},'The settings files have a mistake and are not used: '+status.trouble):'',h('table',{},h('tbody',{},[['Cameras and recording'+(status.recorder_version?' (Frigate '+status.recorder_version.split('-')[0]+')':''),status.recorder],...Object.entries(status.parts||{})].map(([n,ok])=>h('tr',{},h('td',{},n),h('td',{class:'num'},pill(ok?'Runs':'Stopped or starting',ok?'ok':'bad')))))),d?.total_gb?h('p',{class:'hint'},`Disk for recordings: ${d.free_gb} of ${d.total_gb} GB free`):'')};
  show();const timer=setInterval(show,5000);leave=()=>clearInterval(timer);
  box.append(head('System','Version '+S.version,link('Dashboards','https://'+location.hostname+':8445/')),h('div',{class:'cols'},
    h('div',{},h('section',{class:'panel'},h('h2',{},'How long things are kept'),h('br'),h('div',{class:'two'},field('Video (days)',number(s.keep.video_days,v=>s.keep.video_days=v,{min:0,max:365}),'0: no video at all','keep.video_days'),field('Pictures (days)',number(s.keep.picture_days,v=>s.keep.picture_days=v,{min:1,max:365}),null,'keep.picture_days')),
        field('Pause between equal alerts (seconds)',number(s.alerts.pause_s,v=>s.alerts.pause_s=v,{min:0,max:3600}),'The same kind of event in the same area gives one alert in this time.','alerts.pause_s'),saveRow('Save',async()=>{if(await save(s,'Storage and alert pause',box))route()})),
      h('section',{class:'panel'},h('h2',{},'Changes'),h('p',{},'Every saved version of the settings. You can go back to each of them.'),S.history.length?h('div',{class:'scroll'},h('table',{},h('tbody',{},S.history.map((v,i)=>h('tr',{},h('td',{},h('b',{},v.what||'Settings changed'),h('div',{class:'soft small'},v.by+', '+clock(v.at))),h('td',{class:'num'},i?btn('Go back to this',()=>confirmBox('Go back?','The settings from '+clock(v.at)+' count again. Passwords of users do not change.','Go back',async()=>{try{await api('/settings/api/back',{revision:v.revision});await refresh();toast('The old settings count again.');route()}catch(e){toast(e.message)}})):pill('Now','ok'))))))):h('p',{class:'soft'},'Nothing was changed on this screen yet.'))),
    h('section',{class:'panel'},h('h2',{},'Is everything running?'),h('br'),parts)));
};

start();
