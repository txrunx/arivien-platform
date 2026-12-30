// The parts of the screen that decide something. No packages: node --test tests/screen
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const file=name=>readFileSync(new URL('../../crates/console/src/'+name,import.meta.url),'utf8');
const same=(a,b,why)=>assert.deepEqual(JSON.parse(JSON.stringify(a)),b,why);
const player=(extra={})=>{const c=vm.createContext({AbortController,URL:{revokeObjectURL(){},createObjectURL:()=>'blob:1'},window:{},...extra});vm.runInContext(file('play.js'),c);return c};

// As Frigate 0.18.4 sent them on 30 December 2026
const MASTER='#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-INDEPENDENT-SEGMENTS\n\n#EXT-X-STREAM-INF:BANDWIDTH=6009508,RESOLUTION=1280x720,FRAME-RATE=15.000,CODECS="avc1.42c01f",AVERAGE-BANDWIDTH=6009508\nindex-v1.m3u8\n';
const PIECES='#EXTM3U\n#EXT-X-TARGETDURATION:18\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI="init-v1-x3.mp4"\n#EXTINF:18.000,\nseg-1-v1-x3.m4s\n#EXTINF:10.000,\nseg-2-v1-x3.m4s\n#EXTINF:8.000,\nseg-3-v1-x3.m4s\n#EXT-X-ENDLIST\n';

test('BUG-01: the length of a recording is known before any video is loaded',()=>{
  const p=player();
  same(p.readMaster(MASTER),{list:'index-v1.m3u8',codecs:'avc1.42c01f'});
  const l=p.readPieces(PIECES);
  same([l.begin,l.length,l.pieces.map(x=>[x.name,x.from,x.to])],['init-v1-x3.mp4',36,[['seg-1-v1-x3.m4s',0,18],['seg-2-v1-x3.m4s',18,28],['seg-3-v1-x3.m4s',28,36]]]);
});

test('BUG-01: what is no such list is refused',()=>{
  const p=player();
  for(const odd of ['','<html>404</html>','#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nx.m3u8','#EXTM3U\n#EXT-X-STREAM-INF:CODECS="avc1"'])assert.equal(p.readMaster(odd),null,odd);
  same(p.readPieces('<html>404</html>').pieces,[]);
});

test('BUG-01: each sighting is its own short part of the day',()=>{
  const p=player(),now=10000;
  same(p.around(1000.4,1008.2,now),[995,1014]);
  same(p.around(1060,1061,now),[1055,1066]);
  same(p.around(9990,null,now),[9985,10000],'still there');
  same(p.around(9999.5,null,now),[9994,10000],'just came');
  same(p.around(1000,5000,now),[995,1595],'never more than ten minutes');
});

test('BUG-01: only the pieces near the shown moment are loaded',()=>{
  const p=player(),{pieces}=p.readPieces('#EXTM3U\n'+Array.from({length:60},(_,i)=>'#EXTINF:10.0,\ns'+i).join('\n'));
  assert.equal(p.nextPiece(pieces,[],0),0);
  assert.equal(p.nextPiece(pieces,[[0,10]],0),1);
  assert.equal(p.nextPiece(pieces,[[0,30]],0),-1,'enough for now');
  assert.equal(p.nextPiece(pieces,[[0,30]],300),30,'after a jump: that place first');
  assert.equal(p.nextPiece(pieces,[[0,30],[300,330]],595),59);
  assert.equal(p.nextPiece(pieces,[[590,599.9]],599.9),-1,'the end');
  assert.equal(p.nextPiece(pieces,[[590,598]],598,new Set([59])),-1,'a last piece that is too short is not loaded again');
});

test('BUG-01: a new choice stops everything that the one before loads',async()=>{
  const asked=[],video={src:'',pause(){this.paused=true},load(){},play:async()=>{},removeAttribute(){this.src=''},canPlayType:()=>''};
  const p=player({clearInterval,fetch:(url,{signal})=>{asked.push({url,signal});return new Promise((_,no)=>signal.addEventListener('abort',()=>no(Object.assign(Error(),{name:'AbortError'}))))}});
  p.window.MediaSource=class{static isTypeSupported(){return true}};
  let bad=0;const halt=p.play(video,'gate',1000,1020,{bad:()=>bad++});
  assert.equal(asked[0].url,'/camera/hls/gate/1000/1020/master.m3u8');
  halt();await new Promise(r=>setTimeout(r,5));
  assert.ok(asked[0].signal.aborted&&video.paused&&video.src==='');assert.equal(bad,0,'stopping is no mistake');
});

test('BUG-01: a recording that is not there is said once',async()=>{
  const video={pause(){},load(){},play:async()=>{},removeAttribute(){},canPlayType:()=>''};
  const p=player({clearInterval,fetch:async()=>({ok:false,status:404})});p.window.MediaSource=class{};
  let bad=0;p.play(video,'gate',1,2,{bad:()=>bad++});await new Promise(r=>setTimeout(r,5));
  assert.equal(bad,1);
});

test('BUG-05: an answer says what was saved and where the alert is now',()=>{
  const app=file('app.js'),from=app.indexOf('function answered(s)'),c=vm.createContext({});
  vm.runInContext(app.slice(from,app.indexOf('/** Stays until')),c);
  same(c.answered({verdict:'approved'}),['Saved as real','The alert is now under Answered.',true]);
  same(c.answered({verdict:'rejected'}),['Saved as a false alarm','The alert is now under Answered.',true]);
  same(c.answered({verdict:'approved',ticket:7}),['Saved as real. Ticket 7 is open','The alert is now under Answered.',true]);
  const [title,text,good]=c.answered({verdict:'approved',ticket_error:'OPA is down'});
  assert.ok(!good&&/without a ticket/.test(title)&&/OPA is down/.test(text)&&/open the ticket there/.test(text));
});

const part=(from,to)=>{const app=file('app.js'),a=app.indexOf(from);assert.ok(a>0,from);return app.slice(a,app.indexOf(to,a))};
const pause=ms=>new Promise(r=>setTimeout(r,ms));

test('Reports: what is new appears by itself, and nothing is drawn again without a reason',async()=>{
  const c=vm.createContext({setInterval,clearInterval,document:{hidden:false},$:()=>null});vm.runInContext(part('function fresh(','function checklist'),c);
  let n=1,down=false;const drawn=[],stop=c.fresh(async()=>{if(down)throw Error('gone');return {n}},d=>drawn.push(d.n),5);
  await stop.ready;await pause(40);assert.deepEqual(drawn,[1]);
  n=2;await pause(40);assert.deepEqual(drawn,[1,2]);
  down=true;await pause(40);down=false;n=3;await pause(40);assert.deepEqual(drawn,[1,2,3],'goes on after the connection was away');
  stop();n=4;await pause(40);assert.deepEqual(drawn,[1,2,3],'the page was left');
});

test('Reports: a page that does not load at first says so',async()=>{
  const c=vm.createContext({setInterval,clearInterval,document:{hidden:false},$:()=>null});vm.runInContext(part('function fresh(','function checklist'),c);
  await assert.rejects(c.fresh(async()=>{throw Error('no connection')},()=>{},5).ready,/no connection/);
});

test('Reports: a person who came in is called so',()=>{
  const c=vm.createContext({areaName:x=>x,cameraName:x=>x,plain:x=>x,upper:x=>x});
  vm.runInContext(part('const kinds=','function bars').replace('const kinds','var kinds')+part('function seen(','const spanDays'),c);
  const seen=x=>JSON.parse(JSON.stringify(c.seen({label:'person',camera:'Door',area:'Hall',counted:1,...x})));
  assert.deepEqual(seen({event_type:'person_entered'}),['Person came in','Hall, Door']);
  assert.deepEqual(seen({event_type:'unauthorized_presence'}),['Person in a closed area','Hall, Door']);
  assert.deepEqual(seen({event_type:'unauthorized_presence',counted:0}),['Person came in','Hall, Door']);
  assert.deepEqual(seen({event_type:'person_presence',area:null}),['Person seen','Outside your areas, Door']);
});
