'use strict';
// The Arivien app: this page on the first screen of a phone, with messages while it is closed.
const app={ready:null,wrong:'',install:null};
const installed=()=>matchMedia('(display-mode:standalone)').matches||navigator.standalone===true;
const apple=/iPhone|iPad|iPod/.test(navigator.userAgent)||(/Macintosh/.test(navigator.userAgent)&&navigator.maxTouchPoints>1);
const handheld=apple||/Android/.test(navigator.userAgent);
const deviceName=()=>{const u=navigator.userAgent,on=apple?(/iPad|Macintosh/.test(u)?'iPad':'iPhone'):/Android/.test(u)?'Android phone':/Windows/.test(u)?'Windows computer':/Macintosh/.test(u)?'Mac':'Linux computer';
  return on+', '+(/Edg/.test(u)?'Edge':/SamsungBrowser/.test(u)?'Samsung Internet':/Firefox|FxiOS/.test(u)?'Firefox':/Chrome|CriOS/.test(u)?'Chrome':'Safari')};
const fromBase64=s=>Uint8Array.from(atob(s.replace(/-/g,'+').replace(/_/g,'/')),c=>c.charCodeAt(0));
const sameKey=(sub,key)=>{const k=sub.options?.applicationServerKey;return !k||String(new Uint8Array(k))===String(fromBase64(key))};

if('serviceWorker' in navigator){
  app.ready=navigator.serviceWorker.register('/sw.js',{updateViaCache:'none'}).then(()=>navigator.serviceWorker.ready).catch(()=>{app.wrong='certificate';return null});
  navigator.serviceWorker.addEventListener('message',e=>{if(/^#\//.test(e.data?.to))location.hash=e.data.to});
}
addEventListener('beforeinstallprompt',e=>{e.preventDefault();app.install=e;app.draw?.()});
addEventListener('appinstalled',()=>{app.install=null;app.draw?.()});

/** Asks the browser for its address and gives it to Arivien */
async function messagesOn(key){
  const worker=await app.ready;if(!worker)throw Error('The browser does not trust the certificate of Arivien yet. Do step 1 first.');
  let sub=await worker.pushManager.getSubscription();
  if(sub&&!sameKey(sub,key)){await sub.unsubscribe();sub=null} // Arivien was installed anew
  try{sub=sub||await worker.pushManager.subscribe({userVisibleOnly:true,applicationServerKey:fromBase64(key)})}
  catch(e){throw Error(Notification.permission==='denied'?'Messages are blocked for this page. Allow them in the settings of the browser.':'The push service of this browser does not answer. Does this device reach the internet? ('+e.message+')')}
  const {id}=await api('/settings/api/app/on',{...sub.toJSON(),name:deviceName(),device:localStorage.device});
  localStorage.device=id;
}
/** Before somebody signs out: the next person at this screen must not get the alerts of this one */
async function messagesOff(){
  if(!localStorage.device)return;
  await api('/settings/api/app/off',{device:localStorage.device});delete localStorage.device;
  const sub=await (await app.ready)?.pushManager?.getSubscription();await sub?.unsubscribe();
}
/** The address of a browser can change. One that was removed from the list stays removed. */
async function messagesAgain(){
  if(!localStorage.device||!('PushManager' in window)||Notification.permission!=='granted')return;
  const v=await api('/settings/api/app');
  if(v.devices.some(d=>d.id===localStorage.device))await messagesOn(v.key);else delete localStorage.device;
}

pages.app=async box=>{
  let v=await api('/settings/api/app');
  const body=h('div'),again=async()=>{v=await api('/settings/api/app');draw()};
  const on=()=>v.devices.some(d=>d.id===localStorage.device);
  const said=h('div',{role:'status'});
  const test=btn('Send a test',()=>busy(test,'Sending',async()=>{
    said.replaceChildren();const since=Date.now()/1000-1;await api('/settings/api/app/test',{});
    const r=await new Promise(ok=>{let n=0;const t=setInterval(async()=>{await pulse();const a=status.phone?.app;if(a?.tested_at>since||++n>40){clearInterval(t);ok(a?.tested_at>since?a:{error:'No answer within 40 seconds.'})}},1000)});
    said.replaceChildren(r.error?h('p',{class:'note bad'},r.error):h('p',{class:'note ok'},'Sent. It should ring in a few seconds.'));await again();
  }),'');
  const draw=()=>{
    const can='PushManager' in window&&'Notification' in window&&app.ready,far=!handheld;
    const steps=[];
    if(far&&v.qr){const d=h('div',{class:'qr'}),doc=new DOMParser().parseFromString(v.qr,'image/svg+xml').documentElement;doc.setAttribute('role','img');doc.setAttribute('aria-label','Address of Arivien for the phone');d.append(doc);
      steps.push(h('section',{class:'panel'},h('div',{class:'cols'},h('div',{},h('h2',{},'On a phone'),h('p',{},'Connect the phone to the same network, scan this code with the camera, sign in, and open "App" in the menu there.'),h('p',{class:'code'},v.link)),d)),h('br'))}
    else if(far)steps.push(h('p',{class:'note info'},'To use the app on a phone, the phone must reach Arivien. Now it is open on this computer only: run "make install NETWORK=1", then open this page with the address of this computer.'));
    steps.push(h('section',{class:'panel'},h('ol',{class:'steps'},
      h('li',{},h('h2',{},'Trust Arivien'),app.wrong?h('p',{class:'note warn'},'This browser does not trust the certificate of Arivien yet. Without that it allows no app and no messages.'):h('p',{class:'soft'},'Done: this browser trusts the certificate.'),
        app.wrong&&h('p',{},link('Get the certificate','/login/certificate.crt','go')),
        app.wrong&&h('ul',{},apple?h('li',{},'Open the file, then Settings, "Profile Downloaded", Install. After that: Settings, General, About, Certificate Trust Settings, and switch Arivien on.'):handheld?h('li',{},'Settings, search for "CA certificate", Install anyway, and choose the file.'):h('li',{},'Add the file to the trusted root certificates of this computer or browser.'),h('li',{},'Close the browser completely and open Arivien again.'))),
      h('li',{},h('h2',{},'Put Arivien on the first screen'),installed()?h('p',{class:'soft'},'Done: you use the app now.'):app.install?btn('Install the app',async()=>{const p=app.install;app.install=null;await p.prompt();draw()},'go'):h('p',{class:'soft'},apple?'In Safari tap Share, then "Add to Home Screen". Open Arivien from there: only then an iPhone allows messages (iOS 16.4 or newer).':handheld?'In the menu of the browser choose "Add to Home screen" or "Install app".':'If you want: "Install" in the address bar or the menu of the browser. Messages work without it too.')),
      h('li',{},h('h2',{},'Switch the messages on'),
        !can?h('p',{class:'note warn'},apple&&!installed()?'First do step 2 and open Arivien from the first screen.':'This browser cannot get messages. Try Chrome, Edge, Firefox or Safari.')
        :on()?h('div',{},h('p',{},pill('On for this device','ok')),test,' ',btn('Switch off',()=>messagesOff().then(again).catch(e=>toast(e.message)),'plain'))
        :(()=>{const b=btn('Switch on',()=>busy(b,'One moment',async()=>{
            if(await Notification.requestPermission()!=='granted')throw Error('Messages are blocked for this page. Allow them in the settings of the browser.');
            await messagesOn(v.key);toast('This device gets alerts now. Send a test.');await again();
          }),'go');return b})(),said))));
    const others=v.devices.filter(d=>d.id!==localStorage.device);
    if(others.length)steps.push(h('br'),h('section',{class:'panel'},h('h2',{},'Your other devices'),h('div',{class:'list'},others.map(d=>h('div',{class:'item'},h('div',{},h('b',{},d.name),h('small',{},'since '+clock(d.added))),btn('Remove',()=>confirmBox('Remove this device?',d.name+' gets no alerts any more.','Remove',()=>api('/settings/api/app/off',{device:d.id}).then(again).catch(e=>toast(e.message))),'plain'))))));
    steps.push(h('p',{class:'hint'},'Each message is encrypted for one device. The push service of your browser (Google, Apple, Mozilla or Microsoft) carries it and cannot read it. Pictures and video never leave the building this way. '+(isAdmin()?'What a message says is set under Phone alerts.':'An administrator decides what a message says.')));
    body.replaceChildren(...steps);
  };
  app.draw=draw;leave=()=>{app.draw=null};
  box.append(head('Arivien app','Alerts on your phone or computer, also while Arivien is closed.'),body);
  await Promise.race([app.ready,new Promise(ok=>setTimeout(ok,3000))]);draw();
};
