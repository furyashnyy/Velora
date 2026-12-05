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
const passwordSetup=(()=>{
  const dialog=$('initial-password'),form=$('password-setup-form'),submit=$('password-setup-submit');
  const back=$('password-setup-back'),opener=$('password-setup-open');
  const fields={email:$('password-email-code'),new:$('password-setup-new'),
    confirm:$('password-setup-confirm'),mfa:$('password-setup-mfa')};
  const stages={
    send:[1,'Подтвердите почту','Для установки пароля сначала подтвердите адрес, привязанный к аккаунту.','Отправить код на почту'],
    email:[1,'Введите код из письма','Введите шесть цифр из последнего письма Velora.','Подтвердить код'],
    new:[2,'Придумайте пароль','Используйте от 12 до 128 байт. Не повторяйте пароль от других сервисов.','Продолжить'],
    confirm:[3,'Повторите пароль','После установки понадобится снова войти. Старые сессии и API-ключи будут отозваны.','Установить пароль'],
    mfa:[4,'Подтвердите двухфакторную защиту','Введите код из приложения-аутентификатора или неиспользованный резервный код.','Установить пароль']
  };
  let emailVerified=false, mfa=null, stage='send', pending='', revision=0, timer=0;
  let codeUntil=0,resendAt=0,proofUntil=0,proof='',draft='';
  function visible(){return !!token&&passwordless&&emailVerified&&!opener.closest('[data-panel]').hidden;}
  function clearFields(){for(const field of Object.values(fields)){field.value='';field.removeAttribute('aria-invalid');}}
  function status(text='',error=false,field=null){
    msg('password-code-status',text,error);
    if(field){field.setAttribute('aria-invalid','true');field.focus({preventScroll:true});}
  }
  function releaseData(){clearFields();draft='';proof='';codeUntil=proofUntil=0;}
  function clear(){
    revision++;pending='';clearTimeout(timer);releaseData();resendAt=0;stage='send';
    form.removeAttribute('aria-busy');status();
    if(dialog.open)dialog.close();
  }
  function sync(){
    clearTimeout(timer);
    if(!dialog.open)return;
    const now=Date.now();
    if(!pending&&((stage==='email'&&codeUntil<=now)||(['new','confirm','mfa'].includes(stage)&&proofUntil<=now))){
      releaseData();render('send','Срок подтверждения истёк. Запросите новый код.',true);return;
    }
    const seconds=stage==='send'?Math.max(0,Math.ceil((resendAt-now)/1000)):0;
    const label=stage==='confirm'&&mfa===true?'Продолжить':stages[stage][3];
    submit.textContent=seconds?label+' · '+seconds+' с':label;
    submit.disabled=!!pending||seconds>0;
    back.disabled=pending==='commit';
    form.setAttribute('aria-busy',String(!!pending));
    for(const field of Object.values(fields))field.disabled=!!pending;
    const expiry=stage==='email'?codeUntil:['new','confirm','mfa'].includes(stage)?proofUntil:0;
    if(seconds||(!pending&&expiry>now))timer=setTimeout(sync,Math.min(expiry>now?expiry-now:1000,1000));
  }
  function render(next,text='',error=false){
    clearFields();stage=next;
    const [i,title,hint]=stages[next];
    $('password-setup-step').textContent='Шаг '+i+' из '+(mfa===true?4:3);
    $('password-setup-title').textContent=title;$('password-setup-hint').textContent=hint;
    for(const [key,field] of Object.entries(fields))field.closest('label').hidden=key!==stage;
    status(text,error);sync();
    if(dialog.open)(fields[stage]||$('password-setup-title')).focus({preventScroll:true});
  }
  function onBack(){
    if(pending==='commit')return;
    if(pending){revision++;pending='';}
    if(stage==='confirm'||stage==='mfa'){
      draft='';render('new');
    }else if(stage==='email'||stage==='new'){
      releaseData();render('send');
    }else{
      const cooldown=resendAt;clear();resendAt=cooldown;opener.focus({preventScroll:true});
    }
  }
  opener.onclick=()=>{
    if(!visible()||dialog.open||busy)return;
    const cooldown=resendAt;clear();resendAt=cooldown;
    dialog.showModal();render('send');
    const r=revision,e=epoch;
    api('/security/mfa').then(data=>{
      if(r===revision&&e===epoch&&dialog.open&&typeof data.enabled==='boolean')configureMfa(data.enabled);
    }).catch(()=>{});
  };
  back.onclick=onBack;
  dialog.addEventListener('cancel',event=>{event.preventDefault();onBack();});
  dialog.addEventListener('close',()=>{if(!dialog.open)releaseData();});
  window.addEventListener('pagehide',clear);
  for(const event of ['visibilitychange','pageshow','focus'])
    (event==='visibilitychange'?document:window).addEventListener(event,()=>{if(!document.hidden)sync();});
  for(const [key,field] of Object.entries(fields))field.addEventListener('input',()=>{
    if(key==='email')field.value=field.value.replace(/[^0-9]/g,'').slice(0,6);
    field.removeAttribute('aria-invalid');if(!pending)status();
  });
  const validPassword=value=>{
    const n=new TextEncoder().encode(value).length;
    return n>=12&&n<=128;
  };
  function configureMfa(enabled){
    mfa=enabled===true;
    if(dialog.open){
      $('password-setup-step').textContent='Шаг '+stages[stage][0]+' из '+(mfa||stage==='mfa'?4:3);
      sync();
    }
  }
  async function commit(code){
    const e=epoch,r=revision;
    const data={proof,new_password:draft,...(code?{code}:{})};
    draft='';clearFields();pending='commit';status('Устанавливаем пароль…');sync();
    try{
      await api('/security/password/initial','POST',data);
      if(e===epoch)finishPasswordChange('Пароль установлен. Теперь можно войти по почте и паролю.');
    }catch(error){
      if(e!==epoch||r!==revision||!dialog.open)return;
      pending='';
      if(error.message==='mfa_required'||error.message==='mfa_invalid'){
        configureMfa(true);
        render('new','Чтобы установить пароль, введите его снова и подтвердите 2FA.',true);
      }else if(error.message==='password_incorrect'||error.message==='invalid_code'){
        releaseData();render('send','Подтверждение почты истекло или уже использовано. Запросите новый код.',true);
      }else{
        releaseData();
        render('send',err(error)+(['network_error','request_timeout'].includes(error.message)?' Если пароль установлен, войдите с ним.':''),true);
      }
    }finally{
      data.new_password='';data.proof='';if(code)data.code='';
      if(e===epoch&&r===revision&&dialog.open){pending='';sync();}
    }
  }
  form.onsubmit=async event=>{
    event.preventDefault();sync();
    if(!visible()||!dialog.open||pending||submit.disabled||busy)return;
    if(stage==='new'){
      if(!validPassword(fields.new.value)){
        fields.new.value='';status('Пароль должен содержать 12–128 байт.',true,fields.new);return;
      }
      draft=fields.new.value;render('confirm');return;
    }
    if(stage==='confirm'){
      if(draft!==fields.confirm.value){
        draft='';render('new','Пароли не совпадают. Введите новый пароль снова.',true);return;
      }
      fields.confirm.value='';
      if(mfa===null){
        const e=epoch,r=revision;
        pending='mfa-check';status('Проверяем двухфакторную защиту…');sync();
        try{
          const data=await api('/security/mfa');
          if(e!==epoch||r!==revision||!dialog.open)return;
          if(typeof data.enabled!=='boolean')throw Error('database_error');
          mfa=data.enabled;
        }catch{
          if(e===epoch&&r===revision&&dialog.open){
            draft='';pending='';render('new','Не удалось проверить двухфакторную защиту. Повторите попытку.',true);
          }
          return;
        }
        pending='';sync();
        if(stage!=='confirm')return;
      }
      if(mfa===true){render('mfa');return;}
      await commit();return;
    }
    if(stage==='mfa'){
      const code=fields.mfa.value.trim();
      if(!code){status('Введите код из приложения или резервный код.',true,fields.mfa);return;}
      await commit(code);return;
    }
    const r=revision,e=epoch,action=stage;
    const current=()=>r===revision&&e===epoch&&dialog.open&&visible();
    const email_code=fields.email.value;
    if(action==='email'&&!/^[0-9]{6}$/.test(email_code)){
      status('Введите все 6 цифр из письма.',true,fields.email);return;
    }
    pending=action;clearFields();sync();
    status(action==='send'?'Отправляем код…':'Проверяем код…');
    try{
      if(action==='send'){
        const data=await api('/security/step-up','POST',{purpose:'password_set'});
        if(!current())return;
        const ttl=Number.isSafeInteger(data.expires_in)&&data.expires_in>0?Math.min(data.expires_in,600):600;
        codeUntil=Date.now()+ttl*1000;resendAt=Date.now()+60000;
        pending='';render('email','Код отправлен на подтверждённую почту.');
      }else{
        const data=await api('/security/password/initial/verify','POST',{email_code});
        if(!current())return;
        if(typeof data.proof!=='string'||!data.proof||!Number.isSafeInteger(data.expires_in)||data.expires_in<1)
          throw Error('invalid_code');
        proof=data.proof;proofUntil=Date.now()+Math.min(300,data.expires_in)*1000;
        codeUntil=0;pending='';render('new');
      }
    }catch(error){
      if(!current())return;
      pending='';sync();
      if(action==='send'&&(error.status===429||error.message==='rate_limited')){
        resendAt=Date.now()+60000;sync();
      }
      const wrong=action==='email'&&['password_incorrect','invalid_code'].includes(error.message);
      status(wrong?'Код из письма неверен или истёк. Проверьте последнее письмо.':err(error),true,
        action==='email'&&stage==='email'?fields.email:null);
    }finally{
      if(current()){pending='';sync();}
    }
  };
  return {clear,configureMfa,configure(mode,verified){
    if(emailVerified!==verified||!mode){clear();mfa=null;}
    emailVerified=verified;
    $('password-heading').textContent=mode?'Установить пароль':'Изменить пароль';
    $('password-setup').hidden=!mode;
    $('password-email-required').hidden=!mode||verified;
    opener.hidden=!mode||!verified;
  }};
})();
function configurePasswordSetup(mode,verified){passwordSetup.configure(mode,verified);}
function configurePasswordMfa(enabled){passwordSetup.configureMfa(enabled);}
function clearPasswordSetup(){passwordSetup.clear();}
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
