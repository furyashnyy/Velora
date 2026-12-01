# Velora Pay — webhooks and merchant return

Simulation currency only. Operator-controlled HTTPS targets; never accept an endpoint from an untrusted browser or API request. Use a separate public HTTPS receiver on the merchant's verified domain. Do not configure internal services, redirects, URL credentials, or shared secrets in source control.

Set the following environment variable in Coolify, replacing the example values with the merchant's terminal UUID, verified HTTPS URLs and independently generated secret (`openssl rand -hex 32`).

```json
[
  {
    "terminal_id": "00000000-0000-4000-8000-000000000001",
    "webhook_url": "https://merchant.example/api/velora/webhook",
    "signing_secret": "REPLACE_WITH_64_HEX_CHARACTERS",
    "return_url": "https://merchant.example/payment/result"
  }
]
```

Variable: `VELORA_PAY_TARGETS`. Default: `[]`. The active Compose file forwards this variable to the application. Restart after changing configuration; use identical config on all replicas. The return URL is snapshotted at payment creation. Only a configured terminal emits events; sandbox payments do not emit these live events.

## Delivery

Events: payment.created, payment.authorized, payment.captured, payment.cancelled, payment.expired, payment.refunded. JSON: id (stable event UUID), type, created_at (Unix seconds), data (payment ID, terminal ID, amount_minor string, SIM:VLR, status). No buyer/card details. The durable SQLite queue is written in the same transaction as the payment event. Delivery is at-least-once, no ordering guarantee, retries with exponential backoff, max 12 attempts. Non-2xx including redirects is failure. A config change pauses pending events for the previous endpoint/secret rather than delivering them to a new destination. Inspect exhausted events with a read-only query on pay_webhook_events where delivered_at IS NULL AND attempts=12.

Headers: Velora-Event-Id, Velora-Timestamp, Velora-Signature (v1=lowercase hex). Verify HMAC-SHA256 with the literal ASCII signing-secret string as key over timestamp + "." + exact raw request bytes. Enforce a 300-second timestamp window; store event IDs durably to prevent duplicate fulfilment. A valid event is not a substitute for checking your own order and the latest status via authenticated device API. Fulfil only on captured, never authorized.

JS: `verifyWebhook(rawBody, {timestamp, signature, secret})` (Buffer or string).
Python: `verify_webhook(raw_body, timestamp=..., signature=..., secret=...)` (bytes).
Return 2xx only after durable processing.

## Buyer return

The hosted checkout exposes an explicit Return to merchant link after a buyer's payment status is available. Query parameter `velora_payment_id` identifies the payment. No automatic navigation or user-controlled redirect. The URL is NOT a signed proof of payment. Merchant backend must retrieve the stored order ID, terminal, amount and latest payment status via the authenticated API before showing success or fulfilling an order.
