// Velora Pay server-side SDK. No dependencies; Node.js 18+.
// Never import this module into browser bundles or expose the vpos key.
import { randomUUID, createHmac, timingSafeEqual } from 'node:crypto';
const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export class VeloraPay {
  #base; #key; #test;
  constructor({baseUrl,deviceKey,testMode=false}){
    const u=new URL(baseUrl);
    if(u.username||u.password||u.search||u.hash||u.pathname!=='/'||
       !(u.protocol==='https:'||(u.protocol==='http:'&&['localhost','127.0.0.1','[::1]'].includes(u.hostname))))throw new TypeError('Expected trusted HTTPS Velora origin');
    if(!testMode&&!/^vpos_[0-9a-f]{64}$/i.test(deviceKey||''))throw new TypeError('Device key required');
    this.#base=u.origin;this.#key=testMode?'':deviceKey;this.#test=!!testMode;
  }
  async #request(path,body,key){
    const headers={Accept:'application/json'};
    if(this.#key)headers.Authorization='Bearer '+this.#key;
    if(body!==undefined)headers['Content-Type']='application/json';
    if(key)headers['Idempotency-Key']=key;
    const r=await fetch(this.#base+'/api/v1'+path,{method:body===undefined?'GET':'POST',headers,body:body===undefined?undefined:JSON.stringify(body),redirect:'error',cache:'no-store',signal:AbortSignal.timeout(20000)});
    const d=await r.json();if(!r.ok){const e=new Error(d.error||'payment_error');e.status=r.status;throw e;}return d;
  }
  #path(id=''){if(id&&!uuid.test(id))throw new TypeError('Invalid payment ID');return (this.#test?'/pay/test/sessions':'/device/payments')+(id?'/'+id:'');}
  async createCheckout({amountMinor,description,idempotencyKey}){
    if(typeof amountMinor!=='string'||!/^\d{1,13}$/.test(amountMinor)||BigInt(amountMinor)<1n||BigInt(amountMinor)>1000000000000n||typeof description!=='string'||!description.trim()||[...description.trim()].length>120||!uuid.test(idempotencyKey||''))throw new TypeError('Invalid checkout; stable UUID idempotency key required');
    const d=await this.#request(this.#path(),{amount_minor:amountMinor,description},idempotencyKey);
    const expected=(this.#test?'/pay/test/':'/pay/')+d.id;
    if(!uuid.test(d.id)||d.checkout_path!==expected||(this.#test&&d.test_mode!==true))throw new Error('Invalid checkout response');
    let checkoutUrl = new URL(expected,this.#base).href;
    if (d.checkout_url != null && d.checkout_url !== expected) {
      const hosted = new URL(d.checkout_url);
      const hostedPath = (this.#test ? '/test/' : '/') + d.id;
      if (hosted.protocol !== 'https:' || hosted.username || hosted.password || hosted.search || hosted.hash ||
          ![expected, hostedPath].includes(hosted.pathname)) throw new Error('Invalid hosted checkout URL');
      checkoutUrl = hosted.href;
    }
    return {...d,checkoutUrl};
  }
  getPayment(id){return this.#request(this.#path(id));}
  capturePayment(id){if(this.#test)throw new Error('Sandbox checkout captures on confirmation');return this.#request(this.#path(id)+'/capture',{});}
  cancelPayment(id){if(this.#test)throw new Error('Sandbox sessions expire automatically');return this.#request(this.#path(id)+'/cancel',{});}
  confirmTestPayment(id,testCard='VELORA-TEST-0001'){if(!this.#test)throw new Error('Test cards are sandbox-only');return this.#request(this.#path(id)+'/confirm',{test_card:testCard});}
  static newOrderKey(){return randomUUID();}
}

// Verify the exact raw HTTP body, before JSON parsing. Persist event IDs for deduplication.
export function verifyWebhook(rawBody,{timestamp,signature,secret,now=Math.floor(Date.now()/1000),tolerance=300}){
 if(typeof timestamp!=='string'||!/^\d{1,12}$/.test(timestamp)||Math.abs(now-Number(timestamp))>tolerance||typeof signature!=='string'||!/^v1=[a-f0-9]{64}$/.test(signature)||typeof secret!=='string'||!(/^[a-f0-9]{64}$/i.test(secret)))return false;
 if(typeof rawBody!=='string'&&!Buffer.isBuffer(rawBody))return false;
 const expected=createHmac('sha256',secret).update(timestamp+'.').update(rawBody).digest();return timingSafeEqual(expected,Buffer.from(signature.slice(3),'hex'));
}
