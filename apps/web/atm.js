'use strict';
let atmState=null,atmSeq=0;
Object.assign(errors,{invalid_atm_amount:'Введите целое число VLR (от 1).',atm_unavailable:'Банкомат недоступен.',atm_stock:'В банкомате недостаточно виртуальных единиц.',atm_capacity:'Виртуальная касса заполнена.',atm_daily_limit:'Дневной лимит снятия исчерпан.',insufficient_cash:'Недостаточно средств в виртуальном кошельке.',password_incorrect:'Текущий пароль неверен.',invalid_password_change:'Новый пароль должен отличаться от текущего и содержать 12–128 байт.'});
function resetAtm(){atmSeq++;atmState=null;for(const id of ['atm-machine','atm-moves'])$(id).replaceChildren();for(const id of ['atm-wallet','atm-account','atm-stock','atm-limit','atm-message','statement-message','password-change-message'])$(id).textContent='';$('atm-form').reset();$('atm-submit').disabled=true;clearPasswordChange();}
function atmMachineInfo(){const m=atmState?.machines.find(x=>x.id===$('atm-machine').value);$('atm-submit').disabled=!m;$('atm-stock').textContent=m?'В кассе: '+money(m.stock_minor)+' VLR':'';if(!m){$('atm-limit').textContent='Нет доступных банкоматов.';return;}const left=BigInt(m.daily_limit_minor)-BigInt(atmState.withdrawn_today_minor);$('atm-limit').textContent=$('atm-direction').value==='withdraw'?'Лимит снятия сегодня (UTC): '+money(left>0n?left:0n)+' VLR · комиссия 0 VLR':'Вернуть можно не больше остатка кошелька · комиссия 0 VLR';}
async function loadAtmView(view){const s=++atmSeq,e=epoch;if(view!=='atm'||!token)return;try{const d=await api('/atm');if(e!==epoch||s!==atmSeq)return;atmState=d;$('atm-wallet').textContent=money(d.wallet_minor)+' VLR';$('atm-account').textContent='Остаток на счёте: '+(d.account_minor===null?'Недоступен':money(d.account_minor)+' VLR');const select=$('atm-machine'),old=select.value;select.replaceChildren();for(const m of d.machines){const o=element('option',m.label);o.value=m.id;select.append(o);}if(d.machines.some(m=>m.id===old))select.value=old;atmMachineInfo();const box=$('atm-moves');box.replaceChildren();if(!d.items.length)box.append(element('p','Операций пока нет.','muted'));for(const x of d.items){const wrap=element('div',undefined,'application-item');const title=x.direction==='withdraw'?'Снятие в кошелёк':'Возврат на счёт';wrap.append(element('h3',title),element('p',money(x.amount_minor)+' VLR · '+dateLabel(x.created_at),'muted'),action('Скачать чек',()=>downloadText('velora-atm-'+x.id+'.txt',['VELORA ATM — СИМУЛЯЦИЯ / НЕ НАСТОЯЩИЕ ДЕНЬГИ','НЕФИСКАЛЬНЫЙ ЧЕК',title,'Сумма: '+money(x.amount_minor)+' VLR','Устройство: '+x.machine,'Дата: '+x.created_at,'Операция: '+x.id,'Статус: исполнено'].join('\n'),'text/plain;charset=utf-8')));box.append(wrap);}}catch(error){if(e===epoch&&s===atmSeq)msg('atm-message',err(error),true);}}
function downloadText(name,data,type){const url=URL.createObjectURL(new Blob([data],{type})),a=document.createElement('a');a.href=url;a.download=name;document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),2000);}
$('atm-refresh').onclick=()=>loadAtmView('atm');$('atm-machine').onchange=atmMachineInfo;$('atm-direction').onchange=atmMachineInfo;
$('atm-form').onsubmit=async ev=>{ev.preventDefault();const n=minor($('atm-amount').value),direction=$('atm-direction').value,machine=$('atm-machine').value;if(!n||BigInt(n)%100n!==0n||BigInt(n)>100000000n||!machine){msg('atm-message',errors.invalid_atm_amount,true);return;}if(!confirm((direction==='withdraw'?'Снять в виртуальный кошелёк ':'Вернуть на счёт ')+money(n)+' VLR?'))return;const e=epoch;if(await mutate('/atm/movements',{machine,direction,amount_minor:n},$('atm-submit'),'atm-message')&&e===epoch){$('atm-amount').value='';await refresh();await loadAtmView('atm');}};
const passwordFields=['password-current','password-new','password-confirm','password-mfa'];
const passwordSetupFields=['password-email-code','password-setup-new','password-setup-confirm','password-setup-mfa'];
let passwordEmailConfirmed=false,passwordSetupDeadline=0,passwordSetupResend=0,passwordSetupRevision=0,passwordSetupTimer=0,passwordSendBusy=false;
function passwordSetupVisible(){return token&&passwordless&&passwordEmailConfirmed&&!document.querySelector('[data-panel="sessions"]').hidden;}
function configurePasswordSetup(mode,verified){
  const changed=passwordEmailConfirmed!==verified;passwordEmailConfirmed=verified;
  if(changed)clearPasswordSetup();
  $('password-heading').textContent=mode?'Установить пароль':'Изменить пароль';
  $('password-setup').hidden=!mode;
  $('password-email-required').hidden=!mode||verified;
  $('password-code-send').hidden=!mode||!verified;
}
function configurePasswordMfa(enabled){$('password-setup-mfa-label').hidden=!enabled;if(!enabled)$('password-setup-mfa').value='';}
function schedulePasswordSetup(){
  clearTimeout(passwordSetupTimer);
  const now=Date.now();
  if(passwordSetupDeadline&&passwordSetupDeadline<=now){
    clearPasswordSetup();
    msg('password-code-status','Код истёк. Запросите новый.',true);
    return;
  }
  const seconds=Math.max(0,Math.ceil((passwordSetupResend-now)/1000));
  const send=$('password-code-send');
  send.disabled=passwordSendBusy||$('password-setup-submit').disabled||seconds>0;
  send.textContent=passwordSetupDeadline?'Отправить новый код'+(seconds?' · '+seconds+' с':''):'Отправить код на почту'+(seconds?' · '+seconds+' с':'');
  if(passwordSetupDeadline||seconds)passwordSetupTimer=setTimeout(schedulePasswordSetup,1000);
}
function clearPasswordSetup(){
  clearTimeout(passwordSetupTimer);passwordSetupRevision++;
  passwordSetupDeadline=passwordSetupResend=0;passwordSendBusy=false;
  $('password-setup-form').reset();$('password-setup-form').hidden=true;
  $('password-code-send').disabled=false;$('password-code-send').textContent='Отправить код на почту';
  for(const id of passwordSetupFields)$(id).removeAttribute('aria-invalid');
  msg('password-code-status');
}
for(const event of ['visibilitychange','pageshow','focus']) (event==='visibilitychange'?document:window).addEventListener(event,()=>{if(!document.hidden&&passwordSetupVisible())schedulePasswordSetup();});
$('password-code-send').onclick=async()=>{
  schedulePasswordSetup();
  if(!passwordSetupVisible()||passwordSendBusy||busy||Date.now()<passwordSetupResend)return;
  const e=epoch,r=++passwordSetupRevision,started=Date.now();
  const current=()=>e===epoch&&r===passwordSetupRevision&&passwordSetupVisible();
  passwordSendBusy=true;passwordSetupDeadline=0;
  $('password-setup-form').hidden=true;$('password-setup-form').reset();
  msg('password-change-message');msg('password-code-status','Отправляем код…');
  schedulePasswordSetup();
  try{
    const data=await api('/security/step-up','POST',{purpose:'password_set'});
    if(!current())return;
    const ttl=Number.isSafeInteger(data.expires_in)&&data.expires_in>0?Math.min(data.expires_in,600):600;
    passwordSetupDeadline=started+ttl*1000;passwordSetupResend=started+60000;
    $('password-setup-form').hidden=false;
    msg('password-code-status','Код отправлен на подтверждённую почту. Откройте последнее письмо.');
    $('password-email-code').focus();
  }catch(error){
    if(!current())return;
    if(error.status===429||error.message==='rate_limited')passwordSetupResend=Date.now()+60000;
    msg('password-code-status',err(error),true);
  }finally{if(current()){passwordSendBusy=false;schedulePasswordSetup();}}
};
$('password-email-code').addEventListener('input',()=>{const el=$('password-email-code');el.value=el.value.replace(/[^0-9]/g,'').slice(0,6);});
for(const id of passwordSetupFields)$(id).addEventListener('input',()=>{
  $(id).removeAttribute('aria-invalid');
  if(!busy)msg('password-change-message');
});
$('password-setup-form').onsubmit=async ev=>{
  ev.preventDefault();schedulePasswordSetup();
  if(busy||!passwordSetupVisible()||!passwordSetupDeadline)return;
  const form=$('password-setup-form'),b=$('password-setup-submit');
  const email_code=$('password-email-code').value,new_password=$('password-setup-new').value,code=$('password-setup-mfa').value.trim();
  const length=new TextEncoder().encode(new_password).length;
  if(!/^\d{6}$/.test(email_code))return passwordChangeError('password-email-code','Введите все 6 цифр из письма.');
  if(length<12||length>128)return passwordChangeError('password-setup-new','Пароль должен содержать 12–128 байт.');
  if(new_password!==$('password-setup-confirm').value)return passwordChangeError('password-setup-confirm','Пароли не совпадают. Проверьте повтор нового пароля.');
  if(!$('password-setup-mfa-label').hidden&&!code)return passwordChangeError('password-setup-mfa','Введите код приложения или резервный код.');
  const e=epoch,r=passwordSetupRevision;
  busy=true;b.disabled=true;$('password-code-send').disabled=true;form.setAttribute('aria-busy','true');msg('password-change-message','Устанавливаем пароль…');
  try{
    await api('/security/password/initial','POST',{email_code,new_password,...(code?{code}:{})});
    if(e!==epoch)return;
    finishPasswordChange('Пароль установлен. Теперь можно войти по почте и паролю.');
  }catch(error){
    if(e!==epoch||r!==passwordSetupRevision||!passwordSetupVisible())return;
    $('password-setup-mfa').value='';
    for(const id of ['password-setup-new','password-setup-confirm'])$(id).value='';
    if(error.message==='password_incorrect'||error.message==='invalid_code'){
      $('password-email-code').value='';
      passwordChangeError('password-email-code','Код из письма неверен или истёк. Проверьте последнее письмо либо запросите новый код.');
    }else if(error.message==='mfa_required'||error.message==='mfa_invalid'){
      configurePasswordMfa(true);
      passwordChangeError('password-setup-mfa',err(error));
    }else passwordChangeError(null,err(error)+(['network_error','request_timeout'].includes(error.message)?' Если пароль уже установлен, войдите с ним.':''));
  }finally{
    b.disabled=false;form.removeAttribute('aria-busy');
    if(e===epoch){busy=false;if(r===passwordSetupRevision)schedulePasswordSetup();}
  }
};
function finishPasswordChange(success){
  reset();
  if(MINI_BANK)miniGate(success+' Вернитесь в Velora для входа.');
  else{authOpen('login');msg('auth-error',success);}
}
function clearPasswordChange(){
  $('password-change-form').reset();
  clearPasswordSetup();
  for(const id of passwordFields)$(id).removeAttribute('aria-invalid');
  msg('password-change-message');
}
function passwordChangeError(id,text){
  msg('password-change-message',text,true);
  if(id){$(id).setAttribute('aria-invalid','true');$(id).focus();}
}
for(const id of passwordFields)$(id).addEventListener('input',()=>{
  $(id).removeAttribute('aria-invalid');
  if(!busy)msg('password-change-message');
});
$('password-change-form').onsubmit=async ev=>{
  ev.preventDefault();
  if(busy||passwordless||!token)return;
  const current=$('password-current').value,next=$('password-new').value,code=$('password-mfa').value.trim();
  const bytes=new TextEncoder(),nextLength=bytes.encode(next).length;
  if(!current)return passwordChangeError('password-current','Введите текущий пароль.');
  if(bytes.encode(current).length>128)return passwordChangeError('password-current','Текущий пароль слишком длинный.');
  if(nextLength<12||nextLength>128)return passwordChangeError('password-new',errors.invalid_password_change);
  if(current===next)return passwordChangeError('password-new','Новый пароль должен отличаться от текущего.');
  if(next!==$('password-confirm').value)return passwordChangeError('password-confirm','Пароли не совпадают. Проверьте повтор нового пароля.');
  if(!confirm('Сменить пароль и отозвать все сессии и API-ключи?'))return;
  const e=epoch,b=$('password-change-submit'),form=$('password-change-form');
  busy=true;b.disabled=true;form.setAttribute('aria-busy','true');msg('password-change-message','Меняем пароль…');
  try{
    await api('/security/password','POST',{current_password:current,new_password:next,...(code?{code}:{})});
    if(e!==epoch)return;
    finishPasswordChange('Пароль изменён. Войдите с новым паролем.');
  }catch(error){
    if(e!==epoch||form.closest('[data-panel]').hidden)return;
    form.reset();
    const field=error.message==='password_incorrect'?'password-current':error.message.startsWith('mfa_')&&error.message!=='mfa_unavailable'?'password-mfa':null;
    const text=error.message==='password_incorrect'?'Текущий пароль неверен.':error.message==='mfa_required'?'Введите код приложения или резервный код.':error.message==='mfa_invalid'?'Код 2FA не подошёл. Попробуйте новый код из приложения.':error.message==='invalid_action'?errors.invalid_password_change:err(error);
    passwordChangeError(field,text+(['network_error','request_timeout'].includes(error.message)?' Если изменение прошло, войдите с новым паролем.':''));
  }finally{
    if(e===epoch)busy=false;
    b.disabled=false;form.removeAttribute('aria-busy');
  }
};
$('statement-export').onclick=async()=>{if(!token)return;const e=epoch,b=$('statement-export');b.disabled=true;try{const r=await fetch('/api/v1/history/export',{headers:{Authorization:'Bearer '+token},cache:'no-store'});if(!r.ok||!r.headers.get('content-type')?.startsWith('text/csv'))throw Error('database_error');const data=await r.text();if(e===epoch){downloadText('velora-simulation-statement.csv',data,'text/csv;charset=utf-8');msg('statement-message','Выписка подготовлена.');}}catch(error){if(e===epoch)msg('statement-message','Не удалось получить выписку.',true);}finally{b.disabled=false;}};
