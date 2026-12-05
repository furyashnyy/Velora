import importlib.util
import unittest
from pathlib import Path

path = Path(__file__).resolve().parents[1] / "scripts/deploy-preflight.py"
spec = importlib.util.spec_from_file_location("preflight", path)
preflight = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preflight)


class OwnerConfigTest(unittest.TestCase):
    def setUp(self):
        self.env = {
            "APP_ENV": "development",
            "SQLITE_PATH": "/var/lib/velora/velora.sqlite3",
            "ALLOWED_HOSTS": "bank.example.test",
            "TELEGRAM_BOT_TOKEN": "123456:" + "A" * 40,
        }

    def test_owner_is_a_single_numeric_telegram_id(self):
        for value in ("123456789", "1234567890123", ""):
            with self.subTest(value=value):
                self.assertEqual(preflight.check({**self.env, "TELEGRAM_OWNER_ID": value})[0], [])
        for value in ("123,456", "0", "0123", "-123", "+123", "9223372036854775808", "@owner"):
            with self.subTest(value=value):
                errors, _ = preflight.check({**self.env, "TELEGRAM_OWNER_ID": value})
                self.assertTrue(any(error.startswith("TELEGRAM_OWNER_ID:") for error in errors))

    def test_legacy_admin_identifiers_do_not_configure_access(self):
        old = {"TELEGRAM_OWNER_IDS": "123,456", "TELEGRAM_ADMIN_IDS": "789", "VELORA_CONTROL_BOOTSTRAP_USER_ID": "obsolete"}
        errors, warnings = preflight.check({**self.env, **old})
        self.assertEqual(errors, [])
        for key in old:
            self.assertTrue(any(warning.startswith(key + ": ignored") for warning in warnings))
