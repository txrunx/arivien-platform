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
    const r=await fetch('/login/in',{method:'POST',headers:{'Content-Type':'application/json','X-Arivien-Action':'1'},body:JSON.stringify({name:$('name').value,password:$('password').value,code:$('code').value,stay:$('stay').checked})});
    if(r.ok)return location.replace(target());
    const said=await r.json();
    if(said.code){
      const first=$('second').hidden;$('second').hidden=false;$('code').required=true;
      if(!first)say(said.error);$('go').disabled=false;$('go').textContent='Sign in';$('code').value='';return $('code').focus();
    }
    const typed=$('password').value;say((said.error||'Signing in did not work.')+(r.status===401&&typed!==typed.trim()?' There is a space at the start or the end of the password.':''));$('password').select();
  }catch{say('No connection to Arivien.')}
  $('go').disabled=false;$('go').textContent='Sign in';
};
