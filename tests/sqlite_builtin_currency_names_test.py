"""Exercise the public catalog's real SQLite query on fresh and upgraded databases."""
import json
from pathlib import Path
import unittest

from sqlite_core_test import connect, register


CORE = Path(__file__).resolve().parents[1] / 'experiments/sqlite-core'
MIGRATION = '0049_builtin_currency_names.sql'


class BuiltinCurrencyNames(unittest.TestCase):
    def setUp(self):
        self.db = connect(':memory:')
        self.addCleanup(self.db.close)

    def migrate(self, *, stop_before_rename=False):
        for migration in sorted((CORE / 'migrations').glob('*.sql')):
            if stop_before_rename and migration.name == MIGRATION:
                break
            self.db.executescript(migration.read_text())

    def catalog(self):
        raw = self.db.execute((CORE / 'queries' / 'catalog.sql').read_text()).fetchone()[0]
        catalog = json.loads(raw)
        return ({c['code']: c for c in catalog['currencies']},
                {bank['id']: bank for bank in catalog['institutions']})

    def test_fresh_catalog(self):
        self.migrate()
        currencies, institutions = self.catalog()
        self.assertEqual({key: (item['name'], item['decimals']) for key, item in currencies.items()},
                         {'SIM:VLR': ('Велора', 2), 'SIM:NVA': ('Назар', 2), 'SIM:ELN': ('Элион', 2)})
        for key, name, currency in (
            ('cb-vlr', 'Центральный банк Велоры', 'SIM:VLR'),
            ('cb-nva', 'Центральный банк Назара', 'SIM:NVA'),
            ('cb-eln', 'Центральный банк Элиона', 'SIM:ELN'),
        ):
            self.assertEqual(institutions[key],
                             {'id': key, 'name': name, 'kind': 'central_bank', 'currency': currency})
        self.assertEqual(institutions['velora']['name'], 'Velora Bank')
        self.assertEqual(institutions['treasury-vlr']['name'], 'Казначейство Велоры')
        self.assertEqual(institutions['treasury-nva']['name'], 'Казначейство Назара')
        self.assertEqual(institutions['treasury-eln']['name'], 'Казначейство Элиона')

    def test_upgrade_preserves_live_accounts_and_non_builtin_labels(self):
        self.migrate(stop_before_rename=True)
        register(self.db, 'currency_fixture', b'x' * 32)
        self.db.execute("UPDATE institutions SET name='Настроенный банк' WHERE id='cb-eln'")
        self.db.execute("INSERT INTO currencies VALUES ('SIM:XYZ','Новара',2)")
        self.db.execute("INSERT INTO institutions VALUES ('cb-xyz','Монетарный институт Новары','central_bank','SIM:XYZ')")
        self.db.execute("UPDATE currencies SET name='Особый Назар' WHERE code='SIM:NVA'")
        snapshot = lambda: {table: self.db.execute(f'SELECT * FROM {table} ORDER BY 1').fetchall()
                            for table in ('accounts', 'ledger_pairs', 'settlement_batches', 'grants')}
        before = snapshot()
        self.db.executescript((CORE / 'migrations' / MIGRATION).read_text())
        self.assertEqual(snapshot(), before)
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(), [])
        currencies, institutions = self.catalog()
        self.assertEqual(currencies['SIM:VLR']['name'], 'Велора')
        self.assertEqual(currencies['SIM:NVA']['name'], 'Особый Назар')
        self.assertEqual(currencies['SIM:XYZ']['name'], 'Новара')
        self.assertEqual(institutions['cb-eln']['name'], 'Настроенный банк')
        self.assertEqual(institutions['cb-xyz']['name'], 'Монетарный институт Новары')
        self.assertEqual(institutions['cb-nva']['name'], 'Центральный банк Назара')


if __name__ == '__main__':
    unittest.main()
