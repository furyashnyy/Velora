#!/usr/bin/env python3
"""Disposable PostgreSQL maintenance tests. All injected function failures are rolled back."""
import os
from regulation_smoke import sql

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MAINTENANCE_TEST')=='1'
    sql("""BEGIN;
    -- Lock all rows; the live worker will skip them while this test controls the scheduler.
    UPDATE maintenance_schedules SET next_run_at=now()+interval '1 day';
    UPDATE maintenance_schedules SET next_run_at=now()-interval '1 second',failures=0 WHERE name='payments';
    DO $$ DECLARE r jsonb; BEGIN
      SELECT maintenance_run_due() INTO r;
      IF r->>'name' IS DISTINCT FROM 'payments' OR r->>'outcome' IS DISTINCT FROM 'ok' THEN RAISE EXCEPTION 'success claim failed: %',r; END IF;
      IF maintenance_run_due() IS NOT NULL THEN RAISE EXCEPTION 'duplicate claim'; END IF;
      IF NOT EXISTS(SELECT 1 FROM maintenance_runs WHERE name='payments' AND outcome='ok') THEN RAISE EXCEPTION 'audit missing'; END IF;
    END $$;
    CREATE OR REPLACE FUNCTION expire_payments() RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $f$ BEGIN RAISE EXCEPTION USING ERRCODE='P0001',MESSAGE='injected disposable failure'; END $f$;
    DO $$ DECLARE r jsonb; i integer; BEGIN
      FOR i IN 1..5 LOOP
        UPDATE maintenance_schedules SET next_run_at=now()-interval '1 second' WHERE name='payments';
        SELECT maintenance_run_due() INTO r;
        IF r->>'outcome' IS DISTINCT FROM CASE WHEN i=5 THEN 'dead_letter' ELSE 'retry' END OR (r->>'failures')::int<>i OR r->>'sqlstate' IS DISTINCT FROM 'P0001' THEN RAISE EXCEPTION 'retry mismatch: %',r; END IF;
        IF i=5 AND (r->>'retry_in_seconds')::int<>900 THEN RAISE EXCEPTION 'dead letter cooldown missing'; END IF;
      END LOOP;
      IF maintenance_run_due() IS NOT NULL THEN RAISE EXCEPTION 'cooldown not respected'; END IF;
      IF has_table_privilege('velora_runtime','maintenance_schedules','UPDATE') OR has_function_privilege('velora_runtime','expire_payments()','EXECUTE') OR NOT has_function_privilege('velora_runtime','maintenance_run_due()','EXECUTE') THEN RAISE EXCEPTION 'scheduler permissions'; END IF;
    END $$;
    ROLLBACK;""")
    print('PASS: durable claim, completion, audit, retry, dead-letter cooldown, privileges (rollback fixture)')
if __name__=='__main__':main()
