'use strict';
(()=>{
 const scene=document.querySelector('.va-scene'),body=document.body;
 if(scene){
  const reduced=matchMedia('(prefers-reduced-motion: reduce)');
  const light=matchMedia('(max-width:640px), (hover:none) and (pointer:coarse)');
  // Include paint time before deferred JS, rather than starting a second wait.
  // This also avoids a layout query while the first cards are being painted.
  const cssReady=performance.getEntriesByType('resource').find(entry=>entry.name.endsWith('/assets/auth-ui.css'))?.responseEnd;
  const start=performance.now();
  const mobileStart=Number.isFinite(cssReady)&&cssReady>0?cssReady:start;
  let finished=false,timer;
  const welcomeAuth=document.getElementById('auth');
  const webWelcome=()=>body.classList.contains('bank')&&!body.classList.contains('mini-bank')&&!!welcomeAuth&&!welcomeAuth.hidden&&(!welcomeAuth.dataset.screen||welcomeAuth.dataset.screen==='welcome');
  // Show the actual welcome screen during session restoration, but prevent a
  // second auth flow from racing the initial session request.
  const lockedWelcome=webWelcome();
  if(lockedWelcome)welcomeAuth.inert=true;
  body.classList.add('va-loading');
  function sync(){
   const auth=document.getElementById('auth'),gate=document.getElementById('mini-bank-gate');
   const av=!!auth&&!auth.hidden&&!body.classList.contains('mini-bank'),gv=!!gate&&!gate.hidden,entry=body.classList.contains('entry-mode');
   const bank=document.getElementById('dashboard'),signed=document.getElementById('signed'),inside=(!av&&!gv&&!entry)&&((bank&&!bank.hidden)||(signed&&!signed.hidden));
   for(const [cls,yes] of [['va-auth-visible',av||gv||entry],['va-forms',gv||entry||(av&&auth.dataset.screen!=='welcome')],['va-signed-visible',!!inside]])if(body.classList.contains(cls)!==yes)body.classList.toggle(cls,yes);
  }
  const observer=new MutationObserver(sync);observer.observe(body,{attributes:true,attributeFilter:['class']});
  for(const id of ['auth','mini-bank-gate','entry','email-gate','signed','dashboard']){const el=document.getElementById(id);if(el)observer.observe(el,{attributes:true,attributeFilter:['hidden','data-screen']});}
  function complete(){
   finished=true;sync();body.classList.remove('va-loading');body.classList.add('va-ready');
   document.getElementById('velora-preloader')?.classList.add('is-done');
   if(lockedWelcome)welcomeAuth.inert=false;
  }
  sync();window.VeloraIntro={finish(){
   if(finished||timer)return;
   // The welcome fan already animates in place; do not wait for a splash.
   if(webWelcome())complete();
   else {
    const mobile=light.matches;
    timer=setTimeout(complete,Math.max(0,(reduced.matches?0:mobile?660:1270)-(performance.now()-(mobile?mobileStart:start))));
   }
  }};
 }
 const numeric=new Set(['email-code','reset-code','gate-code','mfa-confirm-code']),mfa=new Set(['login-mfa','mini-bank-code','mini-mfa','mfa-change-code','password-mfa','key-mfa','deletion-mfa']),dynamic=new Set(['mfa-password','mfa-change-password','deletion-password','mini-password']);
 const instances=new Map(),tr=(ru,en)=>document.documentElement.lang==='en'?en:ru;
 function icon(d){const ns='http://www.w3.org/2000/svg',s=document.createElementNS(ns,'svg'),p=document.createElementNS(ns,'path');for(const [k,v] of Object.entries({viewBox:'0 0 24 24',fill:'none',stroke:'currentColor','stroke-width':'1.8','stroke-linecap':'round','stroke-linejoin':'round','aria-hidden':'true'}))s.setAttribute(k,v);p.setAttribute('d',d);s.append(p);return s;}
 function install(input){
  if(instances.has(input))return;
  const recovery=mfa.has(input.id),conditional=dynamic.has(input.id),alpha=input.id==='code'&&!!input.closest('#gate-form'),count=alpha?8:6;
  // Enrollment's keypad must not collapse on pointer-down and move the password
  // panel before the clicked button beneath it can receive pointer-up.
  const enrollment=input.id==='mfa-confirm-code'?matchMedia('(max-width:640px), (pointer:coarse)'):null;
  if(!recovery&&!conditional&&!alpha&&!numeric.has(input.id))return;
  const make=(tag,cls)=>{const el=document.createElement(tag);el.className=cls;return el;};
  const wrap=make('span','vo-wrap'),cells=make('span','vo-cells'),tools=make('div','vo-tools'),pad=make('div','vo-keypad'),toggle=make('button','vo-toggle'),status=make('p','vo-status');
  cells.setAttribute('aria-hidden','true');pad.setAttribute('role','group');pad.setAttribute('aria-label',tr('Цифровая клавиатура','Numeric keypad'));toggle.type='button';status.setAttribute('role','status');
  const label=input.closest('label');input.before(wrap);wrap.append(cells,input);
  // Put the keypad beneath the relevant confirmation action, not beneath the input.
  const scope=input.closest('.rev-screen,#gate-code-step')||input.form;
  const confirm=scope?.querySelector('#gate-confirm,button[type="submit"],button:not([type])');
  (confirm||label||wrap).after(tools);tools.append(pad,toggle,status);wrap.classList.toggle('vo-eight',alpha);
  const boxes=Array.from({length:count},()=>{const el=make('span','vo-cell');cells.append(el);return el;});
  let recoveryMode=false,enabled=!conditional||input.autocomplete==='one-time-code',internal=false;
  const descriptor=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value'),oldPlaceholder=input.placeholder;
  const segmented=()=>enabled&&!recoveryMode,clean=v=>(alpha?v.replace(/\s/g,''):v.replace(/[^0-9]/g,'')).slice(0,count);
  function render(){const v=input.value,at=input.selectionStart??v.length;
   const always=!!input.closest('#auth,#email-gate,#mini-bank-gate'),active=document.activeElement;
   pad.hidden=!segmented()||alpha||(enrollment?!enrollment.matches:!always&&active!==input&&!pad.contains(active));boxes.forEach((box,k)=>{box.textContent=segmented()?(v[k]||''):'';box.classList.toggle('vo-current',k===Math.min(at,count-1));});}
  function select(a,b=a){try{input.setSelectionRange(a,b);}catch{}render();}
  function syncMode(){
   enabled=!conditional||input.autocomplete==='one-time-code';wrap.classList.toggle('vo-text',!segmented());input.classList.toggle('vo-native',segmented());input.classList.toggle('vo-recovery',recoveryMode);
   cells.hidden=!segmented();tools.hidden=!enabled;pad.hidden=!segmented()||alpha;toggle.hidden=!recovery;
   if(segmented()){input.inputMode=alpha?'text':'none';if(!conditional)input.maxLength=count;input.placeholder='';}
   else if(recoveryMode){input.inputMode='text';input.maxLength=32;input.placeholder=tr('Резервный код','Recovery code');}else input.placeholder=oldPlaceholder;
   pad.querySelector('[data-key="paste"]').setAttribute('aria-label',tr('Вставить код','Paste code'));pad.querySelector('[data-key="delete"]').setAttribute('aria-label',tr('Удалить цифру','Delete digit'));
   toggle.textContent=recoveryMode?tr('Использовать код приложения','Use authenticator code'):tr('Использовать резервный код','Use recovery code');render();
  }
  Object.defineProperty(input,'value',{configurable:true,get(){return descriptor.get.call(this);},set(v){descriptor.set.call(this,segmented()?clean(String(v)):v);render();}});
  function write(v,pos){internal=true;input.value=v;select(pos);input.dispatchEvent(new Event('input',{bubbles:true}));internal=false;}
  function edit(value,erase=false){
   if(!segmented()||input.disabled||input.readOnly)return;
   const old=input.value;let a=input.selectionStart??old.length,b=input.selectionEnd??a;
   if(erase){if(a===b)a=Math.max(0,a-1);write(old.slice(0,a)+old.slice(b),a);return;}
   const incoming=clean(value);if(!incoming)return;if(incoming.length===count){write(incoming,count);return;}
   if(count-old.length+(b-a)<=0&&a<count)b=Math.max(b,a+1);
   const ins=incoming.slice(0,count-old.length+(b-a));write(old.slice(0,a)+ins+old.slice(b),a+ins.length);
  }
  function button(label,key,graphic){const btn=make('button','vo-key');btn.type='button';btn.dataset.key=key;if(graphic){btn.append(graphic);btn.setAttribute('aria-label',label);}else btn.textContent=label;btn.addEventListener('pointerdown',e=>e.preventDefault());btn.addEventListener('click',async()=>{if(input.disabled||input.readOnly||btn.disabled)return;input.focus({preventScroll:true});status.textContent='';if(key==='paste'){try{edit(await navigator.clipboard.readText());}catch{status.textContent=tr('Вставьте код через меню поля или Ctrl+V.','Paste using the field menu or Ctrl+V.');}return;}edit(key,key==='delete');});pad.append(btn);}
  for(let k=1;k<=9;k++)button(String(k),String(k));button(tr('Вставить код','Paste code'),'paste',icon('M8 5H5v16h14V5h-3M9 3h6v5H9z'));button('0','0');button(tr('Удалить цифру','Delete digit'),'delete',icon('M9 5h12v14H9l-7-7zM11 9l6 6m0-6-6 6'));
  toggle.onclick=()=>{if(input.disabled||toggle.disabled)return;recoveryMode=!recoveryMode;descriptor.set.call(input,'');syncMode();input.dispatchEvent(new Event('input',{bubbles:true}));input.focus({preventScroll:true});};
  input.addEventListener('input',()=>{if(segmented()&&!internal){const at=input.selectionStart??input.value.length,v=clean(input.value);if(v!==input.value){descriptor.set.call(input,v);select(Math.min(at,v.length));}}render();});
  input.addEventListener('paste',e=>{if(!segmented()||!e.clipboardData)return;e.preventDefault();edit(e.clipboardData.getData('text'));});
  const position=e=>{const k=boxes.findIndex(box=>e.clientX<=box.getBoundingClientRect().right);select(Math.min(k<0?count:k,input.value.length));};
  input.addEventListener('pointerdown',e=>{if(!segmented()||e.button!==0||e.pointerType==='touch')return;e.preventDefault();input.focus({preventScroll:true});position(e);});
  input.addEventListener('click',e=>{if(segmented()&&e.detail===1&&e.clientX)position(e);});
  for(const ev of ['focus','keyup','click','select'])input.addEventListener(ev,render);
  input.addEventListener('blur',()=>queueMicrotask(render));
  enrollment?.addEventListener('change',render);
  input.form?.addEventListener('reset',()=>queueMicrotask(()=>{recoveryMode=false;syncMode();}));
  new MutationObserver(syncMode).observe(input,{attributes:true,attributeFilter:['autocomplete','disabled','readonly']});instances.set(input,{syncMode});syncMode();
 }
 for(const input of document.querySelectorAll('input'))install(input);
 document.addEventListener('velora:lang',()=>{for(const instance of instances.values())instance.syncMode();});
})();
