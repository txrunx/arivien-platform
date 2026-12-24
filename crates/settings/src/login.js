const $=id=>document.getElementById(id);
// Back to the page that somebody wanted, and never to another website.
function target(){
  const to=new URLSearchParams(location.search).get('to')||'/';
  if(/^:844[45]\//.test(to))return 'https://'+location.hostname+to;
  return /^\/(?![/\\])/.test(to)?to+location.hash:'/'+location.hash;
}
$('form').onsubmit=async e=>{
  e.preventDefault();
  const say=t=>{$('error').textContent=t;$('error').hidden=!t};
  say('');$('go').disabled=true;$('go').textContent='Signing in';
  try{
    const r=await fetch('/login/in',{method:'POST',headers:{'Content-Type':'application/json','X-Arivien-Action':'1'},body:JSON.stringify({name:$('name').value,password:$('password').value,stay:$('stay').checked})});
    if(r.ok)return location.replace(target());
    say((await r.json()).error||'Signing in did not work.');$('password').select();
  }catch{say('No connection to Arivien.')}
  $('go').disabled=false;$('go').textContent='Sign in';
};
