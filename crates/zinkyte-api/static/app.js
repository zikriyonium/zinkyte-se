(()=>{
const L=localStorage,$=s=>document.querySelector(s);
const get=(k,d)=>{try{return JSON.parse(L.getItem(k))??d}catch{return d}};
const set=(k,v)=>L.setItem(k,JSON.stringify(v));
const root=document.documentElement;
const theme=t=>root.dataset.theme=t;
theme(get('zk_theme',matchMedia('(prefers-color-scheme:dark)').matches?'dark':'light'));
addEventListener('DOMContentLoaded',()=>{
const q=$('#q'),dd=$('#dd'),drawer=$('#drawer'),clr=$('#clear');
let items=[],sel=-1,timer,pf;
const syncClr=()=>{if(clr&&q)clr.hidden=!q.value.length};
syncClr();
$('#theme')?.addEventListener('click',()=>{const t=root.dataset.theme==='dark'?'light':'dark';theme(t);set('zk_theme',t)});
const aiBtn=$('#ai-toggle'),aiCard=$('#ai-card');
const paintAI=()=>{const on=get('zk_ai',true);if(aiBtn){aiBtn.textContent='Tanzeel AI: '+(on?'ON':'OFF');aiBtn.classList.toggle('on',on)}if(aiCard)aiCard.hidden=!on};
aiBtn?.addEventListener('click',()=>{set('zk_ai',!get('zk_ai',true));paintAI()});paintAI();
const blocked=get('zk_block',[]);
document.querySelectorAll('.res').forEach(a=>{if(blocked.includes(a.querySelector('[data-block]')?.dataset.block))a.hidden=true});
const close=()=>{if(dd){dd.hidden=true;sel=-1}};
const prefetch=term=>{if(!term)return;if(!pf){pf=document.createElement('link');pf.rel='prefetch';document.head.append(pf)}pf.href='/search?q='+encodeURIComponent(term)};
const paint=()=>{dd.innerHTML='';items.forEach((s,i)=>{const li=document.createElement('li');li.textContent=s;if(i===sel)li.className='on';li.onmousedown=e=>{e.preventDefault();go(s)};dd.append(li)});dd.hidden=!items.length;if(items[0])prefetch(items[0])};
const go=s=>{q.value=s;q.form.submit()};
q?.addEventListener('input',()=>{syncClr();clearTimeout(timer);const v=q.value.trim();if(!v||v.startsWith('!'))return close();timer=setTimeout(async()=>{try{const r=await fetch('/v1/suggest?q='+encodeURIComponent(v));items=(await r.json()).slice(0,8);sel=-1;paint()}catch{close()}},110)});
q?.addEventListener('blur',close);
q?.addEventListener('keydown',e=>{if(dd.hidden||!items.length)return;if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();sel=(sel+(e.key==='ArrowDown'?1:-1)+items.length)%items.length;paint()}else if(e.key==='Enter'&&sel>=0){e.preventDefault();go(items[sel])}});
clr?.addEventListener('click',()=>{q.value='';syncClr();q.focus();close()});
document.querySelectorAll('[data-bang]').forEach(el=>el.addEventListener('click',()=>{if(!q)return;q.value=el.dataset.bang;syncClr();q.focus()}));
const shut=()=>{if(drawer){drawer.hidden=true}};
$('#dclose')?.addEventListener('click',shut);
document.addEventListener('click',async e=>{
const c=e.target.closest('[data-clean]'),b=e.target.closest('[data-block]');
if(c&&drawer){drawer.hidden=false;$('#dbody').textContent='Loading Clean View…';try{const u=c.dataset.url||'';const r=await fetch('/clean?id='+encodeURIComponent(c.dataset.clean)+'&url='+encodeURIComponent(u));$('#dbody').innerHTML=await r.text()}catch{$('#dbody').textContent='Clean View unavailable.'}}
if(b){const d=b.dataset.block;if(!blocked.includes(d)){blocked.push(d);set('zk_block',blocked)}b.closest('.res').hidden=true}});
document.addEventListener('keydown',e=>{
if(e.key==='/'&&document.activeElement!==q&&!e.metaKey&&!e.ctrlKey){e.preventDefault();q?.focus();q?.select()}
else if(e.key==='Escape'){shut();close()}});
});
})();
