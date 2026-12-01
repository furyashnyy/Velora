# Velora Pay · server SDK

Node.js 18+ (no npm dependencies). This library is for simulated currency only.
Copy `index.mjs` into your server project. Use a configured Velora HTTPS origin.
Do not place the POS key in browser code, mobile app packages or repositories.

```js
import { VeloraPay } from './index.mjs';
const pay = new VeloraPay({
  baseUrl: process.env.VELORA_BASE,
  deviceKey: process.env.VELORA_DEVICE_KEY
});
// Store the UUID in your own order record before making the request.
// Retry the same order with the same key and payload.
const orderKey = VeloraPay.newOrderKey();
const session = await pay.createCheckout({
  amountMinor: '2500',
  description: 'Order 123',
  idempotencyKey: orderKey
});
// Store session.id on your server and redirect the customer to session.checkoutUrl.
// Poll status server-side, validate it against your order, never trust browser redirects.
const state = await pay.getPayment(session.id);
if (state.status === 'authorized') await pay.capturePayment(session.id);
const final = await pay.getPayment(session.id);
// Fulfil the order only after server confirms final.status === 'captured'.
```

## Sandbox

```js
const sandbox = new VeloraPay({baseUrl: process.env.VELORA_BASE, testMode: true});
const session = await sandbox.createCheckout({
  amountMinor: '2500', description: 'Test order', idempotencyKey: VeloraPay.newOrderKey()
});
console.log(session.checkoutUrl);
// Open link in a browser, or test directly:
await sandbox.confirmTestPayment(session.id, 'VELORA-TEST-0001');
console.log(await sandbox.getPayment(session.id));
```

`VELORA-TEST-0002` returns a declined test payment. The sandbox is public by
unguessable session ID; don't send personal information or real card data.
No accounts, virtual card balance, cashbacks or ledger entries are affected.
Pending sessions expire after 15 minutes. Results remain available until cleanup.

For apps, create orders on your backend and open the URL in the system browser.
For sites, use a redirect, not an iframe. Webhook delivery and signed merchant
return URLs are not available yet. Use authenticated polling.

Signed webhooks and merchant return: [setup and receiver verification](../PAY-WEBHOOKS.md).
