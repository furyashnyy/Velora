# Velora Pay · Python SDK

Python 3.10+, standard library only. Copy `velora_pay.py` into your backend.
Use simulated currencies only. Keep the device key on your server.

```python
import os
from velora_pay import VeloraPay

pay = VeloraPay(os.environ["VELORA_BASE"], os.environ["VELORA_DEVICE_KEY"])
# Persist this key with your order before the first request.
key = pay.new_order_key()
session = pay.create_checkout(amount_minor="2500", description="Order 123", idempotency_key=key)
# Persist session["id"] and open session["checkout_url"] in the customer's browser.
state = pay.get_payment(session["id"])
if state["status"] == "authorized":
    pay.capture_payment(session["id"])
# Fulfil only after get_payment confirms captured, and verify the ID and amount.
```

Sandbox:
```python
sandbox = VeloraPay(os.environ["VELORA_BASE"], test_mode=True)
s = sandbox.create_checkout(amount_minor="2500", description="Demo", idempotency_key=sandbox.new_order_key())
print(s["checkout_url"])
sandbox.confirm_test_payment(s["id"], "VELORA-TEST-0001")
```
The second card VELORA-TEST-0002 declines. Sandbox never changes user balances.
Retry creation with the same UUID and payload; verify uncertain results server-side.
No redirects are followed by the client. HTTP is allowed only on loopback.

Signed webhooks and merchant return: [setup and receiver verification](../PAY-WEBHOOKS.md).
