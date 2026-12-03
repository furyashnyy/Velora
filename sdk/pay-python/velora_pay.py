"""Server-side client for Velora's simulated payment API. Python 3.10+."""
import json
import hmac
import hashlib
import time
import re
import uuid
from urllib.parse import urlsplit
from urllib.request import Request, build_opener, HTTPRedirectHandler
from urllib.error import HTTPError

_ID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I)
_KEY = re.compile(r"vpos_[0-9a-f]{64}", re.I)

class PaymentError(Exception):
    def __init__(self, status, code):
        super().__init__(code)
        self.status, self.code = status, code

class _NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None

class VeloraPay:
    def __init__(self, base_url, device_key=None, *, test_mode=False, timeout=20):
        u = urlsplit(base_url)
        if (u.username or u.password or u.query or u.fragment or u.path not in ("", "/")
            or not u.hostname or not (u.scheme == "https" or
            (u.scheme == "http" and u.hostname in ("localhost", "127.0.0.1", "::1")))):
            raise ValueError("Trusted HTTPS Velora origin required")
        if not test_mode and not _KEY.fullmatch(device_key or ""):
            raise ValueError("Device key required")
        self.base = u.scheme + "://" + u.netloc
        self.test_mode = bool(test_mode)
        self._key = None if self.test_mode else device_key
        self.timeout = timeout
        self._opener = build_opener(_NoRedirect())

    @staticmethod
    def new_order_key():
        return str(uuid.uuid4())

    def _path(self, payment_id=None):
        root = "/pay/test/sessions" if self.test_mode else "/device/payments"
        if payment_id is not None:
            if not isinstance(payment_id, str) or not _ID.fullmatch(payment_id):
                raise ValueError("Invalid payment ID")
            root += "/" + payment_id
        return root

    def _request(self, path, body=None, key=None):
        headers = {"Accept": "application/json"}
        if self._key:
            headers["Authorization"] = "Bearer " + self._key
        if key:
            headers["Idempotency-Key"] = key
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body, ensure_ascii=False).encode("utf-8")
        request = Request(self.base + "/api/v1" + path, data=data, headers=headers,
                          method="GET" if body is None else "POST")
        try:
            with self._opener.open(request, timeout=self.timeout) as response:
                return json.load(response)
        except HTTPError as exc:
            with exc:
                try:
                    code = json.load(exc).get("error", "payment_error")
                except (ValueError, AttributeError):
                    code = "payment_error"
            raise PaymentError(exc.code, code) from None

    def create_checkout(self, *, amount_minor, description, idempotency_key):
        if (not isinstance(amount_minor, str) or not re.fullmatch(r"[0-9]{1,13}", amount_minor)
            or not 1 <= int(amount_minor) <= 1_000_000_000_000
            or not isinstance(description, str) or not 1 <= len(description.strip()) <= 120
            or not isinstance(idempotency_key, str) or not _ID.fullmatch(idempotency_key)):
            raise ValueError("Invalid checkout fields or idempotency key")
        result = self._request(self._path(), {"amount_minor": amount_minor, "description": description}, idempotency_key)
        pid = result.get("id", "")
        if not isinstance(pid, str) or not _ID.fullmatch(pid):
            raise ValueError("Invalid payment response")
        expected = ("/pay/test/" if self.test_mode else "/pay/") + pid
        if result.get("checkout_path") != expected or (self.test_mode and result.get("test_mode") is not True):
            raise ValueError("Invalid checkout path or mode")
        checkout_url = result.get("checkout_url")
        if checkout_url is None or checkout_url == expected:
            checkout_url = self.base + expected
        else:
            hosted = urlsplit(checkout_url)
            if (hosted.scheme != "https" or not hosted.hostname or hosted.username is not None
                or hosted.password is not None or hosted.query or hosted.fragment
                or hosted.path not in (expected, expected.removeprefix("/pay"))):
                raise ValueError("Invalid hosted checkout URL")
        return {**result, "checkout_url": checkout_url}

    def get_payment(self, payment_id):
        return self._request(self._path(payment_id))

    def capture_payment(self, payment_id):
        if self.test_mode:
            raise ValueError("Sandbox captures on confirmation")
        return self._request(self._path(payment_id) + "/capture", {})

    def cancel_payment(self, payment_id):
        if self.test_mode:
            raise ValueError("Sandbox sessions expire automatically")
        return self._request(self._path(payment_id) + "/cancel", {})

    def confirm_test_payment(self, payment_id, test_card="VELORA-TEST-0001"):
        if not self.test_mode or test_card not in ("VELORA-TEST-0001", "VELORA-TEST-0002"):
            raise ValueError("Test cards are sandbox-only")
        return self._request(self._path(payment_id) + "/confirm", {"test_card": test_card})


def verify_webhook(raw_body, *, timestamp, signature, secret, now=None, tolerance=300):
    """Verify exact raw request bytes; deduplicate event IDs in your own database."""
    if not isinstance(timestamp, str) or not re.fullmatch(r"[0-9]{1,12}", timestamp):
        return False
    if abs((time.time() if now is None else now) - int(timestamp)) > tolerance:
        return False
    if not isinstance(signature, str) or not re.fullmatch(r"v1=[a-f0-9]{64}", signature):
        return False
    if not isinstance(secret, str) or not re.fullmatch(r"[a-fA-F0-9]{64}", secret):
        return False
    if not isinstance(raw_body, bytes):
        return False
    expected = hmac.new(secret.encode("ascii"), timestamp.encode("ascii") + b"." + raw_body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(signature[3:], expected)
