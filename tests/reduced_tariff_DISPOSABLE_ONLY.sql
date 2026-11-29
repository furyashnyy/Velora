-- TEST FIXTURE ONLY. Execute as migration owner on disposable test DB.
-- Never apply to actual simulation data. Change the version with the tariff.
BEGIN;
UPDATE settings SET value=1000 WHERE key='bank_fee_minor';
UPDATE settings SET value=2000 WHERE key='bank_capital_minor';
UPDATE settings SET value=3000 WHERE key='bank_collateral_minor';
UPDATE settings SET value=value+1 WHERE key='bank_tariff_version';
COMMIT;
