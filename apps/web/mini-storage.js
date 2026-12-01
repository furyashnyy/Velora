'use strict';
(() => {
 const queues=new Map();
 function native(method,key,value){
  return new Promise(resolve=>{
   let done=false;const finish=v=>{if(!done){done=true;clearTimeout(timer);resolve(v)}};
   const timer=setTimeout(()=>finish(null),1500);
   try{
    const tg=window.Telegram?.WebApp,store=tg?.SecureStorage;
    if(!store||typeof store[method]!=='function'||(tg.isVersionAtLeast&&!tg.isVersionAtLeast('9.0'))){finish(null);return;}
    const cb=(error,data)=>finish(error?null:data);
    if(method==='setItem')store.setItem(key,value,cb);else store[method](key,cb);
   }catch{finish(null);}
  });
 }
 function nativeKey(key){return key.replace(/[^A-Za-z0-9_-]/g,'_').slice(0,128)}
 function queued(key,fn){const previous=queues.get(key)||Promise.resolve();const next=previous.catch(()=>{}).then(fn);queues.set(key,next);next.finally(()=>{if(queues.get(key)===next)queues.delete(key)});return next;}
 function put(key,value){return queued(key,async()=>{
  let session=false;try{sessionStorage.setItem(key,value);session=true}catch{}
  const saved=await native('setItem',nativeKey(key),value);
  try{localStorage.removeItem(key)}catch{}
  return session||saved===true;
 });}
 async function read(key){
  await (queues.get(key)||Promise.resolve()).catch(()=>{});
  try{const v=sessionStorage.getItem(key);if(v)return v}catch{}
  const secure=await native('getItem',nativeKey(key));if(typeof secure==='string'&&secure){try{sessionStorage.setItem(key,secure)}catch{}try{localStorage.removeItem(key)}catch{}return secure;}
  let old=null;try{old=localStorage.getItem(key)}catch{}
  if(old){await put(key,old);return old;}
  return null;
 }
 function clear(key){return queued(key,async()=>{try{sessionStorage.removeItem(key)}catch{}try{localStorage.removeItem(key)}catch{}await native('removeItem',nativeKey(key));});}
 window.VeloraMiniStore={read,put,clear};
})();
