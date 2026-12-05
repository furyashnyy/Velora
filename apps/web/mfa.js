'use strict';
let mfaSeq=0,mfaBusy=false,mfaActive=false,mfaConfigured=false,mfaEnabled=false;
let mfaOperation=null,mfaStateRead=null,mfaEventsSnapshot=null;
let emailDeadline=0,resendAt=0,enrollmentDeadline=0,mfaTimer=0,emailBusy=false,emailRevision=0;
const otp=$('mfa-email-code');
const otpSlots=[...document.querySelectorAll('.security-code-slots span')];
Object.assign(errors,{mfa_required:'Введите пароль и код приложения или резервный код.',mfa_invalid:'Код неверен, истёк или уже использован. Дождитесь следующего кода.',mfa_unavailable:'Двухфакторная защита временно недоступна. Обратитесь к оператору.',mfa_state_changed:'Настройка изменилась или истекла. Обновите состояние.',password_incorrect:'Неверный пароль или код подтверждения.'});

const expiresFrom=(started,value)=>started+1000*(Number.isSafeInteger(value)&&value>0?Math.min(value,600):600);
const remaining=deadline=>Math.max(0,Math.ceil((deadline-Date.now())/1000));
const formatClock=seconds=>Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0');
function syncOtpSlots(){
  for(let i=0;i<otpSlots.length;i++){
    otpSlots[i].textContent=otp.value[i]||'';
    otpSlots[i].toggleAttribute('data-next',i===otp.value.length);
  }
}
function clearOtp(){
  $('mfa-email-form').reset();otp.removeAttribute('aria-invalid');msg('mfa-email-error');syncOtpSlots();
}
function clearEmail(){
  emailRevision++;
  emailDeadline=resendAt=0;emailBusy=false;otp.readOnly=false;
  $('mfa-email-form').hidden=true;
  $('mfa-email-next').disabled=false;
  $('mfa-email-send').disabled=false;
  $('mfa-email-send').classList.remove('security-resend');
  $('mfa-email').prepend($('mfa-email-send'));
  $('mfa-email-send').textContent='Отправить код на почту';
  $('mfa-email-expiry').textContent='';
  msg('mfa-email-status');clearOtp();
}
function clearMfaEnrollment(){
  enrollmentDeadline=0;$('mfa-enrollment-expiry').textContent='';
  $('mfa-secret').textContent='';$('mfa-enrollment').hidden=true;$('mfa-confirm').reset();
  $('mfa-qr').replaceChildren();$('mfa-qr').hidden=true;$('mfa-qr-help').hidden=true;$('mfa-manual').open=true;
}
function syncMfaPhase(){
  const canStart=mfaActive&&mfaConfigured&&!mfaEnabled&&$('mfa-enrollment').hidden;
  $('mfa-begin').hidden=!canStart||passwordless;
  $('mfa-email').hidden=!canStart||!passwordless;
  $('mfa-change').hidden=!mfaActive||!mfaEnabled||!mfaConfigured;
}
function syncMfaTimer(){
  clearTimeout(mfaTimer);
  if(!mfaActive)return;
  const emailLeft=remaining(emailDeadline),enrollmentLeft=remaining(enrollmentDeadline),resendLeft=remaining(resendAt);
  if(emailDeadline&&!emailLeft){
    clearEmail();
    msg('mfa-email-status','Код истёк. Запросите новый код.',true);
  }else if(emailLeft)$('mfa-email-expiry').textContent='Код истекает через '+formatClock(emailLeft);
  if(enrollmentDeadline&&!enrollmentLeft){
    clearMfaEnrollment();syncMfaPhase();
    msg('mfa-message','Время настройки истекло. Начните настройку заново.',true);
  }else if(enrollmentLeft)$('mfa-enrollment-expiry').textContent='Осталось '+formatClock(enrollmentLeft);
  $('mfa-email-send').disabled=emailBusy||resendLeft>0;
  $('mfa-email-send').textContent=emailDeadline||resendLeft?'Отправить новый код'+(resendLeft?' · '+formatClock(resendLeft):''):'Отправить код на почту';
  $('mfa-email-next').disabled=emailBusy;
  otp.readOnly=emailBusy;
  if(emailDeadline||enrollmentDeadline||resendLeft)mfaTimer=setTimeout(syncMfaTimer,1000);
}
document.addEventListener('visibilitychange',()=>{if(!document.hidden)syncMfaTimer();});
window.addEventListener('focus',syncMfaTimer);
window.addEventListener('pageshow',syncMfaTimer);

function clearMfaPhase(){
  mfaSeq++;mfaStateRead=null;clearTimeout(mfaTimer);clearEmail();clearMfaEnrollment();
  $('mfa-begin').reset();$('mfa-change').reset();
  mfaConfigured=mfaEnabled=false;syncMfaPhase();msg('mfa-message');
}
function resetMfa(){
  mfaActive=mfaBusy=false;mfaOperation=null;mfaEventsSnapshot=null;
  $('mfa-panel').removeAttribute('aria-busy');
  $('mfa-panel').querySelectorAll('button').forEach(button=>button.disabled=false);
  clearMfaPhase();$('mfa-state').textContent='Проверяем состояние…';$('mfa-events').replaceChildren();
  $('mfa-recovery-codes').textContent='';$('mfa-recovery-screen').hidden=true;$('auth-form').hidden=false;msg('mfa-recovery-message');
}
function mfaView(view){
  const active=view==='sessions';
  if(mfaActive===active)return;
  mfaActive=active;
  if(active)void loadMfa();
  else clearMfaPhase();
}
async function loadMfa({background=false}={}){
  if(!token||!mfaActive||mfaStateRead||(background&&(mfaBusy||emailBusy)))return;
  if(!background){clearMfaPhase();$('mfa-state').textContent='Проверяем состояние…';}
  const e=epoch,s=mfaSeq,request=mfaStateRead={};
  try{
    const d=await api('/security/mfa');
    if(e!==epoch||s!==mfaSeq)return;
    const nextEnabled=d.enabled===true,nextConfigured=d.configured===true;
    if(background&&(mfaBusy||emailBusy))return;
    if(background&&(nextEnabled!==mfaEnabled||nextConfigured!==mfaConfigured)){
      clearEmail();clearMfaEnrollment();$('mfa-begin').reset();$('mfa-change').reset();msg('mfa-message');
    }
    mfaEnabled=nextEnabled;mfaConfigured=nextConfigured;
    const status=d.enabled?'Включена · резервных кодов: '+d.recovery_remaining+(d.configured?'':' · ключ сервера недоступен'):d.configured?'Выключена'+(d.pending?' · предыдущая настройка будет заменена':''):'Не настроена на сервере';
    if($('mfa-state').textContent!==status)$('mfa-state').textContent=status;
    if(typeof configurePasswordMfa==='function')configurePasswordMfa(mfaEnabled);
    syncMfaPhase();
    const snapshot=JSON.stringify(d.events||[]);
    if(snapshot!==mfaEventsSnapshot){
      mfaEventsSnapshot=snapshot;$('mfa-events').replaceChildren();
      for(const x of d.events||[])row($('mfa-events'),({enabled:'2FA включена',disabled:'2FA отключена',recovery_used:'Использован резервный код',recovery_rotated:'Резервные коды заменены'})[x.kind]||'Событие',dateLabel(x.created_at),'');
    }
  }catch(error){if(e===epoch&&s===mfaSeq&&!background)$('mfa-state').textContent=err(error);}
  finally{if(mfaStateRead===request)mfaStateRead=null;}
}
function refreshMfaStatus(){return loadMfa({background:true});}
async function mfaRun(fn,mutation=false){
  if(mfaBusy||!token)return;
  mfaBusy=true;
  const operation=mfaOperation={};
  const e=epoch,s=mfaSeq,spinner=$('mfa-panel');
  spinner.setAttribute('aria-busy','true');
  const buttons=[...spinner.querySelectorAll('button:not(#mfa-email-send):not(#mfa-email-next)')];
  buttons.forEach(b=>b.disabled=true);
  try{await fn(()=>e===epoch&&s===mfaSeq,()=>e===epoch);}
  catch(error){if(e===epoch&&s===mfaSeq)msg('mfa-message',err(error)+(mutation&&error.message==='network_error'?' Если подтверждение уже выполнено, войдите заново и замените резервные коды.':''),true);}
  finally{if(mfaOperation===operation){mfaBusy=false;mfaOperation=null;spinner.removeAttribute('aria-busy');buttons.forEach(b=>b.disabled=false);}}
}
function renderMfaQr(grid){
  if(!Array.isArray(grid)||grid.length<21||grid.length>177||(grid.length-21)%4!==0||
      !grid.every(line=>typeof line==='string'&&line.length===grid.length&&/^[01]+$/.test(line)))return;
  const ns='http://www.w3.org/2000/svg',side=grid.length+8;
  const svg=document.createElementNS(ns,'svg'),background=document.createElementNS(ns,'rect'),ink=document.createElementNS(ns,'path');
  svg.setAttribute('viewBox','0 0 '+side+' '+side);
  svg.setAttribute('role','img');
  svg.setAttribute('aria-label','QR-код для добавления Velora в приложение-аутентификатор');
  svg.setAttribute('shape-rendering','crispEdges');
  background.setAttribute('width',String(side));background.setAttribute('height',String(side));background.setAttribute('fill','#fff');
  const modules=[];
  grid.forEach((line,y)=>{for(let x=0;x<line.length;x++)if(line[x]==='1')modules.push('M'+(x+4)+' '+(y+4)+'h1v1h-1z');});
  ink.setAttribute('fill','#000');ink.setAttribute('d',modules.join(''));
  svg.append(background,ink);$('mfa-qr').replaceChildren(svg);$('mfa-qr').hidden=false;
  $('mfa-qr-help').hidden=false;$('mfa-manual').open=false;
}
function showMfaEnrollment(data,started){
  clearEmail();clearMfaEnrollment();msg('mfa-message');
  enrollmentDeadline=expiresFrom(started,data.expires_in);
  $('mfa-secret').textContent=data.secret;renderMfaQr(data.qr);
  $('mfa-enrollment').hidden=false;
  syncMfaPhase();syncMfaTimer();
  if(!$('mfa-enrollment').hidden)$('mfa-confirm-code').focus({preventScroll:true});
}
function focusOtp(){if(!document.hidden&&!$('mfa-email-form').hidden)otp.focus({preventScroll:true});}
$('mfa-email-send').onclick=async()=>{
  syncMfaTimer();
  if(!mfaActive||!passwordless||!token||$('mfa-email').hidden||emailBusy||remaining(resendAt))return;
  const e=epoch,s=mfaSeq,r=++emailRevision,started=Date.now();
  const current=()=>e===epoch&&s===mfaSeq&&r===emailRevision;
  emailBusy=true;
  clearOtp();msg('mfa-message');msg('mfa-email-status','Отправляем код…');syncMfaTimer();
  try{
    const data=await api('/security/step-up','POST',{purpose:'mfa_begin'});
    if(!current())return;
    resendAt=started+60000;emailDeadline=expiresFrom(started,data.expires_in);
    $('mfa-email-form').hidden=false;
    $('mfa-email-send').classList.add('security-resend');
    $('mfa-email').append($('mfa-email-send'));
    msg('mfa-email-status','Код отправлен на подтверждённую почту.');
    focusOtp();
  }catch(error){
    if(!current())return;
    if(error.message==='rate_limited'||error.status===429)resendAt=Date.now()+60000;
    msg('mfa-email-status',err(error),true);
  }finally{if(current()){emailBusy=false;syncMfaTimer();}}
};
async function verifyMfaEmail(){
  syncMfaTimer();
  if(!mfaActive||!passwordless||!token||emailBusy||!remaining(emailDeadline))return;
  const code=otp.value;
  if(!/^\d{6}$/.test(code)){
    otp.setAttribute('aria-invalid','true');msg('mfa-email-error','Введите все 6 цифр из письма.',true);focusOtp();return;
  }
  const e=epoch,s=mfaSeq,r=emailRevision,started=Date.now();
  const current=()=>e===epoch&&s===mfaSeq&&r===emailRevision;
  emailBusy=true;
  otp.removeAttribute('aria-invalid');msg('mfa-email-error','Проверяем код…');syncMfaTimer();
  try{
    const data=await api('/security/mfa/begin','POST',{password:code});
    if(current())showMfaEnrollment(data,started);
  }catch(error){
    if(!current())return;
    otp.value='';syncOtpSlots();
    if(error.message==='rate_limited'||error.status===429){
      msg('mfa-email-error','Слишком много попыток. Запросите новый код или повторите через минуту.',true);
      resendAt=Math.max(resendAt,started+60000);
    }else if(error.message==='password_incorrect'){
      otp.setAttribute('aria-invalid','true');
      msg('mfa-email-error','Код неверен или уже недействителен. Проверьте последнее письмо либо запросите новый код.',true);
    }else msg('mfa-email-error',err(error),true);
    focusOtp();
  }finally{if(current()){emailBusy=false;syncMfaTimer();}}
}
$('mfa-email-form').onsubmit=e=>{e.preventDefault();void verifyMfaEmail();};
function updateOtp(){
  otp.value=otp.value.replace(/[^0-9]/g,'').slice(0,6);
  otp.removeAttribute('aria-invalid');msg('mfa-email-error');syncOtpSlots();
  if(otp.value.length===6)void verifyMfaEmail();
}
otp.addEventListener('input',()=>{if(!emailBusy)updateOtp();});
otp.addEventListener('paste',event=>{
  if(!event.clipboardData)return;
  event.preventDefault();
  if(emailBusy)return;
  const pasted=event.clipboardData.getData('text').replace(/[\s-]+/g,'');
  if(!/^\d{1,6}$/.test(pasted)){
    otp.setAttribute('aria-invalid','true');msg('mfa-email-error','Вставьте только цифры кода из письма.',true);return;
  }
  if(pasted.length===6)otp.value=pasted;
  else otp.setRangeText(pasted,otp.selectionStart,otp.selectionEnd,'end');
  updateOtp();
});
function mfaReauth(codes){reset();if(MINI_BANK){const screen=$('mfa-recovery-screen');document.body.append(screen);$('mini-bank-gate').hidden=Array.isArray(codes)&&codes.length>0;}if(Array.isArray(codes)&&codes.length){$('auth-form').hidden=true;$('mfa-recovery-codes').textContent=codes.join('\n');$('mfa-recovery-screen').hidden=false;}else msg('auth-error','Настройки изменены. Войдите заново.');}
$('mfa-begin').onsubmit=ev=>{
  ev.preventDefault();if(passwordless||!token||!mfaActive||mfaBusy)return;
  const password=$('mfa-password').value,started=Date.now();$('mfa-password').value='';msg('mfa-message');
  mfaRun(async current=>{const data=await api('/security/mfa/begin','POST',{password});if(current())showMfaEnrollment(data,started);});
};
$('mfa-cancel').onclick=()=>mfaRun(async current=>{await api('/security/mfa/cancel','POST');if(current()){clearMfaPhase();await loadMfa();if(mfaActive)msg('mfa-message','Настройка отменена.');}});
$('mfa-confirm').onsubmit=ev=>{ev.preventDefault();syncMfaTimer();if(!remaining(enrollmentDeadline)||mfaBusy||!mfaActive)return;if(!confirm('Включить 2FA? Все сессии, developer-ключи и доступ Mini App будут отозваны.'))return;const code=$('mfa-confirm-code').value.trim();$('mfa-confirm').reset();mfaRun(async (current,sameUser)=>{const d=await api('/security/mfa/confirm','POST',{code});if(sameUser())mfaReauth(d.recovery_codes);},true);};
$('mfa-change').onsubmit=ev=>{ev.preventDefault();if(!mfaActive||mfaBusy)return;if(!confirm('Изменить защиту и отозвать все сессии, developer-ключи и доступ Mini App?'))return;const data={password:$('mfa-change-password').value,code:$('mfa-change-code').value.trim(),action:$('mfa-action').value};$('mfa-change').reset();mfaRun(async (current,sameUser)=>{const d=await api('/security/mfa/change','POST',data);if(sameUser())mfaReauth(d.recovery_codes);},true);};
$('mfa-copy-secret').onclick=async()=>{try{await navigator.clipboard.writeText($('mfa-secret').textContent);msg('mfa-message','Секрет скопирован. Очистите буфер обмена после настройки.');}catch{msg('mfa-message','Скопируйте секрет вручную.',true);}};
$('mfa-copy').onclick=async()=>{try{await navigator.clipboard.writeText($('mfa-recovery-codes').textContent);msg('mfa-recovery-message','Коды скопированы. Храните их отдельно от пароля.');}catch{msg('mfa-recovery-message','Скопируйте коды вручную.',true);}};
$('mfa-done').onclick=()=>{ $('mfa-recovery-codes').textContent='';if(MINI_BANK){location.replace('/mini?view=read');return;}$('mfa-recovery-screen').hidden=true;$('auth-form').hidden=false;msg('mfa-recovery-message');msg('auth-error','Войдите с новым кодом приложения.');$('password').focus(); };
