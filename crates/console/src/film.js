'use strict';
// Recordings: one camera, one day. Frigate keeps the video, this page finds the moment.
const dayText=d=>d.getFullYear()+'-'+String(d.getMonth()+1).padStart(2,'0')+'-'+String(d.getDate()).padStart(2,'0');
const second=t=>new Date(t*1000).toLocaleTimeString([],{hour:'2-digit',minute:'2-digit',second:'2-digit'});
const PIECE=600;   // seconds of video in one request
pages.video=async(box,id,day,at)=>{
  const list=site.cameras.filter(c=>c.record);
  if(!list.length)return box.append(head('Recordings'),h('div',{class:'panel empty'},h('b',{},'Nothing is recorded'),site.cameras.length?'No camera records video. Switch on "Record video" at a camera, and give video at least one day under System.':'There is no camera yet.',isAdmin()&&h('div',{},link('Cameras','#/setup/cameras'))));
  const c=list.find(c=>c.id===id)||list[0],today=dayText(new Date());if(!/^\d{4}-\d\d-\d\d$/.test(day||''))day=today;
  const start=new Date(day+'T00:00').getTime()/1000,next=new Date(day+'T00:00');next.setDate(next.getDate()+1);const end=next.getTime()/1000;
  const go=(cam,d)=>location.hash='#/video/'+encodeURIComponent(cam)+'/'+d,shift=n=>{const d=new Date(day+'T12:00');d.setDate(d.getDate()+n);go(c.id,dayText(d))};
  let ranges=[],events=[],from=0,to=0,stop=false,wish=null;
  const v=h('video',{controls:true,playsinline:true,hidden:true}),none=h('div',{class:'wait'},icon('video'),h('b',{},'Looking for video')),when=h('b',{class:'num'}),stage=h('div',{class:'shot'},v,none);
  const bar=svg('svg',{class:'day',viewBox:'0 0 1440 40',preserveAspectRatio:'none',role:'slider',tabindex:0,'aria-label':'Time of the day','aria-valuemin':0,'aria-valuemax':1440}),tip=h('div',{class:'tipbox',hidden:true}),side=h('div',{class:'list films'});
  const minute=t=>(t-start)/(end-start)*1440;
  // Inside one request the pieces follow each other without the gaps between them.
  const clockAt=s=>{for(const [a,b] of ranges){const x=Math.max(a,from),y=Math.min(b,to);if(y<=x)continue;if(s<=y-x)return x+s;s-=y-x}return to};
  const mark=t=>{when.textContent=second(t);bar.querySelector('.now')?.setAttribute('transform',`translate(${minute(t)} 0)`);bar.setAttribute('aria-valuenow',Math.round(minute(t)));bar.setAttribute('aria-valuetext',second(t));side.querySelectorAll('.item').forEach((e,i)=>{const x=events[events.length-1-i];e.toggleAttribute('aria-current',t>=x.from-6&&t<=(x.to||x.from)+2)})};
  const play=t=>{
    const r=ranges.find(r=>r[1]>t+1);if(!r)return toast('There is no video after this time.');
    from=Math.floor(Math.max(t,r[0]));to=Math.ceil(Math.min(from+PIECE,ranges.at(-1)[1]));
    v.hidden=false;none.hidden=true;v.src=source(from,to);v.play().catch(()=>{});mark(from);
  };
  // Safari wants the video as a list of pieces.
  const apple=!!v.canPlayType('application/vnd.apple.mpegurl')&&/^((?!chrome|android).)*safari/i.test(navigator.userAgent);
  const source=(a,b)=>apple?`/camera/hls/${c.id}/${a}/${b}/master.m3u8`:`/camera/film/${c.id}/${a}/${b}`;
  v.ontimeupdate=()=>mark(clockAt(v.currentTime));v.onended=()=>{if(ranges.some(r=>r[1]>to+1))play(to)};
  v.onerror=()=>{if(!v.getAttribute('src'))return;v.hidden=true;none.hidden=false;none.replaceChildren(icon('video'),h('b',{},'This piece cannot be played'),'The browser may not know the video format of the camera (H.265). Download it, or set the camera to H.264.')};
  const time=e=>{const r=bar.getBoundingClientRect();return start+Math.min(1,Math.max(0,(e.clientX-r.left)/r.width))*(end-start)};
  bar.onclick=e=>play(time(e));
  bar.onpointermove=e=>{const t=time(e),r=bar.getBoundingClientRect();tip.hidden=false;tip.textContent=second(t).slice(0,5)+(ranges.some(x=>x[0]<=t&&x[1]>=t)?'':', no video');tip.style.left=e.clientX-r.left+'px'};bar.onpointerleave=()=>tip.hidden=true;
  bar.onkeydown=e=>{const m={ArrowLeft:-60,ArrowRight:60,PageDown:-3600,PageUp:3600}[e.key];if(m){e.preventDefault();play(Math.max(start,(v.src?clockAt(v.currentTime):start)+m))}};
  const draw=()=>{
    bar.replaceChildren(svg('rect',{class:'bed',width:1440,height:40}),...ranges.map(([a,b])=>svg('rect',{class:'has',x:minute(a),width:Math.max(1,minute(b)-minute(a)),height:40})),...events.map(e=>svg('rect',{class:'event '+(e.label==='person'?'person':''),x:minute(e.from)-.5,width:Math.max(2,minute(e.to||e.from)-minute(e.from)),y:26,height:14})),svg('g',{class:'now'},svg('rect',{x:-1,width:2,height:40})));
    side.replaceChildren(...[...events].reverse().map(e=>h('button',{type:'button',class:'item',onclick:()=>play(e.from-5)},h('div',{class:'thumb'},h('img',{loading:'lazy',alt:'',src:'/camera/photo/'+encodeURIComponent(e.id),onerror:x=>x.target.replaceWith(icon('live'))})),h('div',{},h('b',{},upper(plain(e.label))),h('small',{class:'num'},second(e.from)+(e.to?', '+stay(e.to-e.from):', still there')),h('small',{},(e.areas||[]).map(areaName).join(', '))))));
    if(!events.length)side.append(h('p',{class:'soft'},'Nothing was recognised on this day.'));
  };
  const load=async()=>{
    const d=await api(`/settings/api/film/${encodeURIComponent(c.id)}/${start}/${end}`);if(stop)return;ranges=d.ranges.map(([a,b])=>[Math.max(a,start),Math.min(b,end)]);events=d.events.filter(e=>e.from>=start);draw();
    const total=ranges.reduce((n,r)=>n+r[1]-r[0],0);sum.textContent=total?stay(total)+' of video, '+many(events.length,'sighting'):'';
    if(!ranges.length){v.hidden=true;none.hidden=false;none.replaceChildren(icon('video'),h('b',{},'No video on this day'),day>today?'This day is still to come.':'Arivien records only while something moves, and keeps it for some days.')}
    else if(v.src)mark(clockAt(v.currentTime));
    else if(wish){play(wish);wish=null}
    else{none.replaceChildren(icon('video'),h('b',{},'Choose a time'),'Click in the bar below, or on something that was seen.');mark(ranges.at(-1)[0])}
  };
  const sum=h('span',{class:'soft'}),pick=h('input',{type:'date',value:day,max:today,'aria-label':'Day',onchange:e=>e.target.value&&go(c.id,e.target.value)});pick.style.width='160px';
  const hours=h('div',{class:'hoursline small soft num','aria-hidden':'true'},[0,3,6,9,12,15,18,21,24].map(x=>h('span',{},String(x).padStart(2,'0'))));
  const save=()=>{const t=v.src?clockAt(v.currentTime):0;if(!t)return toast('Choose a time first.');let long=60;dialog([h('h2',{},'Download video'),h('p',{},'From '+second(t)+' on, camera '+c.name+'.'),h('br'),h('div',{class:'f'},h('label',{for:'long'},'How much'),h('select',{id:'long',onchange:e=>long=+e.target.value},[[30,'30 seconds'],[60,'1 minute'],[300,'5 minutes'],[900,'15 minutes'],[3600,'1 hour']].map(([x,t])=>{const o=h('option',{value:x},t);o.selected=x===60;return o}))),h('p',{class:'hint'},'The video is not blurred. Give it only to people who may see it.'),h('div',{class:'end'},btn('Cancel',()=>$('dialog').close()),btn('Download',()=>{h('a',{href:`/camera/film/${c.id}/${Math.floor(t)}/${Math.floor(t)+long}`,download:`${c.id}-${day}-${second(t).replaceAll(':','')}.mp4`}).click();$('dialog').close()},'go','save'))])};
  box.append(head('Recordings','Video is kept only while something moves.',h('div',{class:'row'},h('button',{type:'button',class:'btn','aria-label':'Day before',onclick:()=>shift(-1)},icon('back')),pick,h('button',{type:'button',class:'btn','aria-label':'Day after',disabled:day>=today,onclick:()=>shift(1)},icon('next')))),
    list.length>1?h('div',{class:'tabs',role:'tablist'},list.map(x=>h('button',{type:'button',role:'tab','aria-selected':String(x===c),onclick:()=>go(x.id,day)},x.name))):'',
    h('div',{class:'cols'},h('div',{class:'panel'},stage,h('div',{class:'row'},when,sum),h('div',{class:'daybox'},bar,tip,hours),h('div',{class:'row'},btn('10 seconds back',()=>v.src&&play(clockAt(v.currentTime)-10),'','back'),btn('Next sighting',()=>{const t=v.src?clockAt(v.currentTime):start,e=events.find(e=>e.from-5>t+1);e?play(e.from-5):toast('Nothing more was seen on this day.')},'','next'),btn('Download',save,'','save'))),
      h('div',{class:'panel'},h('h2',{},'What was seen'),h('br'),side)));
  if(at)wish=+at;
  const timer=day===today?setInterval(()=>load().catch(()=>{}),15000):0;leave=()=>{stop=true;clearInterval(timer);v.removeAttribute('src');v.load()};
  await load();
};
