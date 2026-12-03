'use strict';
let atmState=null,atmSeq=0;
Object.assign(errors,{invalid_atm_amount:'Введите целое число VLR (от 1).',atm_unavailable:'Банкомат недоступен.',atm_stock:'В банкомате недостаточно виртуальных единиц.',atm_capacity:'Виртуальная касса заполнена.',atm_daily_limit:'Дневной лимит снятия исчерпан.',insufficient_cash:'Недостаточно средств в виртуальном кошельке.',password_incorrect:'Текущий пароль неверен.',invalid_password_change:'Новый пароль должен отличаться от текущего и содержать 12–128 байт.'});
function resetAtm(){atmSeq++;atmState=null;for(const id of ['atm-machine','atm-moves'])$(id).replaceChildren();for(const id of ['atm-wallet','atm-account','atm-stock','atm-limit','atm-message','statement-message','password-change-message'])$(id).textContent='';$('atm-form').reset();$('atm-submit').disabled=true;$('password-change-form').reset();}
function atmMachineInfo(){const m=atmState?.machines.find(x=>x.id===$('atm-machine').value);$('atm-submit').disabled=!m;$('atm-stock').textContent=m?'В кассе: '+money(m.stock_minor)+' VLR':'';if(!m){$('atm-limit').textContent='Нет доступных банкоматов.';return;}const left=BigInt(m.daily_limit_minor)-BigInt(atmState.withdrawn_today_minor);$('atm-limit').textContent=$('atm-direction').value==='withdraw'?'Лимит снятия сегодня (UTC): '+money(left>0n?left:0n)+' VLR · комиссия 0 VLR':'Вернуть можно не больше остатка кошелька · комиссия 0 VLR';}
async function loadAtmView(view){const s=++atmSeq,e=epoch;if(view!=='atm'||!token)return;try{const d=await api('/atm');if(e!==epoch||s!==atmSeq)return;atmState=d;$('atm-wallet').textContent=money(d.wallet_minor)+' VLR';$('atm-account').textContent='Остаток на счёте: '+(d.account_minor===null?'Недоступен':money(d.account_minor)+' VLR');const select=$('atm-machine'),old=select.value;select.replaceChildren();for(const m of d.machines){const o=element('option',m.label);o.value=m.id;select.append(o);}if(d.machines.some(m=>m.id===old))select.value=old;atmMachineInfo();const box=$('atm-moves');box.replaceChildren();if(!d.items.length)box.append(element('p','Операций пока нет.','muted'));for(const x of d.items){const wrap=element('div',undefined,'application-item');const title=x.direction==='withdraw'?'Снятие в кошелёк':'Возврат на счёт';wrap.append(element('h3',title),element('p',money(x.amount_minor)+' VLR · '+dateLabel(x.created_at),'muted'),action('Скачать чек',()=>downloadText('velora-atm-'+x.id+'.txt',['VELORA ATM — СИМУЛЯЦИЯ / НЕ НАСТОЯЩИЕ ДЕНЬГИ','НЕФИСКАЛЬНЫЙ ЧЕК',title,'Сумма: '+money(x.amount_minor)+' VLR','Устройство: '+x.machine,'Дата: '+x.created_at,'Операция: '+x.id,'Статус: исполнено'].join('\n'),'text/plain;charset=utf-8')));box.append(wrap);}}catch(error){if(e===epoch&&s===atmSeq)msg('atm-message',err(error),true);}}
function downloadText(name,data,type){const url=URL.createObjectURL(new Blob([data],{type})),a=document.createElement('a');a.href=url;a.download=name;document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),2000);}
$('atm-refresh').onclick=()=>loadAtmView('atm');$('atm-machine').onchange=atmMachineInfo;$('atm-direction').onchange=atmMachineInfo;
$('atm-form').onsubmit=async ev=>{ev.preventDefault();const n=minor($('atm-amount').value),direction=$('atm-direction').value,machine=$('atm-machine').value;if(!n||BigInt(n)%100n!==0n||BigInt(n)>100000000n||!machine){msg('atm-message',errors.invalid_atm_amount,true);return;}if(!confirm((direction==='withdraw'?'Снять в виртуальный кошелёк ':'Вернуть на счёт ')+money(n)+' VLR?'))return;const e=epoch;if(await mutate('/atm/movements',{machine,direction,amount_minor:n},$('atm-submit'),'atm-message')&&e===epoch){$('atm-amount').value='';await refresh();await loadAtmView('atm');}};
const passwordFields=['password-current','password-new','password-confirm','password-mfa'];
function clearPasswordChange(){
  $('password-change-form').reset();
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
    reset();
    const success='Пароль изменён. Войдите с новым паролем.';
    if(MINI_BANK)miniGate(success+' Вернитесь в Velora для входа.');
    else{authOpen('login');msg('auth-error',success);}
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
