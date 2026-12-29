'use strict';
// The part of the app that works while no page is open. It shows messages and opens the
// right alert. It stores nothing: alerts and pictures stay in Arivien.
const inside=p=>typeof p==='string'&&/^#\/[\w\-./%:~]*$/.test(p)?p:'#/alerts';

self.addEventListener('install',()=>self.skipWaiting());
self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));

self.addEventListener('push',e=>{
  let m={};try{m=e.data.json()}catch{}
  // Browsers take the permission away when a message shows nothing.
  e.waitUntil(self.registration.showNotification(String(m.title||'Arivien'),{
    body:String(m.text||'Something happened. Open Arivien.'),icon:'/login/icon-192.png',badge:'/login/icon-192.png',
    tag:m.to||'arivien',renotify:true,requireInteraction:!!m.urgent,data:{to:inside(m.to)}}));
});

self.addEventListener('notificationclick',e=>{
  e.notification.close();
  const to=new URL('/'+inside(e.notification.data?.to),self.location.origin).href;
  e.waitUntil((async()=>{
    const open=(await self.clients.matchAll({type:'window',includeUncontrolled:true})).find(c=>new URL(c.url).pathname==='/');
    if(!open)return self.clients.openWindow(to);
    open.postMessage({to:new URL(to).hash});
    return open.focus().catch(()=>{});
  })());
});

// The browser gave this device a new address: tell Arivien, or the messages stop.
self.addEventListener('pushsubscriptionchange',e=>e.waitUntil((async()=>{
  const was=e.oldSubscription,now=e.newSubscription||(was&&await self.registration.pushManager.subscribe(was.options));
  if(now)await fetch('/settings/api/app/on',{method:'POST',headers:{'Content-Type':'application/json','X-Arivien-Action':'1'},body:JSON.stringify({...now.toJSON(),was:was?.endpoint})});
})()));

// Away from the network of Arivien the browser would show an error of its own.
const away=`<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="color-scheme" content="light dark"><title>Arivien</title>
<body style="font:17px/1.5 system-ui;max-width:26em;margin:20vh auto 0;padding:0 1.2em"><h1 style="font-size:1.4em">Arivien is not reachable</h1>
<p>This phone must be in the same network as Arivien, for example in the Wi-Fi of the building, or use the VPN.</p><p><a href="/">Try again</a></p>`;
self.addEventListener('fetch',e=>{
  if(e.request.mode==='navigate')e.respondWith(fetch(e.request).catch(()=>new Response(away,{status:503,headers:{'Content-Type':'text/html; charset=utf-8'}})));
});
