-- v0.16 durable DB-local maintenance scheduler. Each scheduled operation and its
-- acknowledgement commit in the same PostgreSQL transaction; no external delivery.
CREATE TABLE maintenance_schedules (
 name text PRIMARY KEY CHECK(name IN ('payments','savings','jobs','protection','cleanup')),
 period_seconds integer NOT NULL CHECK(period_seconds BETWEEN 10 AND 3600),
 next_run_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 failures integer NOT NULL DEFAULT 0 CHECK(failures BETWEEN 0 AND 5),
 last_attempt_at timestamptz, last_success_at timestamptz,
 last_count integer CHECK(last_count>=0), last_sqlstate text CHECK(last_sqlstate ~ '^[0-9A-Z]{5}$')
);
INSERT INTO maintenance_schedules(name,period_seconds) VALUES
 ('payments',15),('savings',60),('jobs',60),('protection',60),('cleanup',300);
CREATE INDEX maintenance_due ON maintenance_schedules(next_run_at,name);
CREATE TABLE maintenance_runs (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), name text NOT NULL REFERENCES maintenance_schedules(name),
 started_at timestamptz NOT NULL, finished_at timestamptz NOT NULL,
 outcome text NOT NULL CHECK(outcome IN ('ok','retry','dead_letter')),
 affected integer CHECK(affected>=0), sqlstate_code text CHECK(sqlstate_code ~ '^[0-9A-Z]{5}$'),
 CHECK(finished_at>=started_at),
 CHECK((outcome='ok')=(sqlstate_code IS NULL)), CHECK((outcome='ok')=(affected IS NOT NULL))
);
CREATE INDEX maintenance_runs_time ON maintenance_runs(finished_at);
CREATE INDEX maintenance_runs_name_time ON maintenance_runs(name,finished_at DESC);
CREATE FUNCTION maintenance_run_due() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE work maintenance_schedules%ROWTYPE; started timestamptz; finished timestamptz;
 affected_count integer; code text; attempts integer; delay_seconds integer; outcome_text text;
BEGIN
 -- Row lock is a transactional claim: a process or DB crash rolls back both work
 -- and acknowledgement. Other workers skip the held row. No stale external lease.
 SELECT * INTO work FROM maintenance_schedules WHERE next_run_at<=clock_timestamp()
 ORDER BY next_run_at,name LIMIT 1 FOR UPDATE SKIP LOCKED;
 IF NOT FOUND THEN RETURN NULL; END IF;
 started:=clock_timestamp();
 BEGIN
  CASE work.name
   WHEN 'payments' THEN affected_count:=expire_payments();
   WHEN 'savings' THEN affected_count:=mature_savings();
   WHEN 'jobs' THEN affected_count:=expire_jobs();
   WHEN 'protection' THEN affected_count:=expire_protection();
   WHEN 'cleanup' THEN
    PERFORM pg_advisory_xact_lock(61002);
    PERFORM security_cleanup(); PERFORM telegram_cleanup(); PERFORM core_cleanup();
    DELETE FROM maintenance_runs WHERE finished_at<clock_timestamp()-interval '14 days';
    affected_count:=0;
  END CASE;
  -- Surface deferred ledger failures inside the subtransaction before recording OK.
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;
 EXCEPTION WHEN OTHERS THEN
  code:=SQLSTATE; affected_count:=NULL;
 END;
 finished:=greatest(started,clock_timestamp());
 IF code IS NULL THEN
  attempts:=0; delay_seconds:=work.period_seconds; outcome_text:='ok';
  -- A full batch means there may be more due; accelerate the next bounded batch.
  IF (work.name='payments' AND affected_count>=100) OR (work.name IN ('savings','jobs','protection') AND affected_count>=50) THEN delay_seconds:=1; END IF;
  UPDATE maintenance_schedules SET failures=0,last_attempt_at=started,last_success_at=finished,last_count=affected_count,last_sqlstate=NULL,next_run_at=finished+make_interval(secs=>delay_seconds) WHERE name=work.name;
 ELSE
  attempts:=least(5,work.failures+1);
  IF attempts=5 THEN outcome_text:='dead_letter';delay_seconds:=900;
  ELSE outcome_text:='retry';delay_seconds:=least(300,work.period_seconds*(1<<attempts)); END IF;
  UPDATE maintenance_schedules SET failures=attempts,last_attempt_at=started,last_sqlstate=code,next_run_at=finished+make_interval(secs=>delay_seconds) WHERE name=work.name;
 END IF;
 INSERT INTO maintenance_runs(name,started_at,finished_at,outcome,affected,sqlstate_code) VALUES(work.name,started,finished,outcome_text,affected_count,code);
 RETURN jsonb_build_object('name',work.name,'outcome',outcome_text,'affected',affected_count,'sqlstate',code,'retry_in_seconds',delay_seconds,'failures',attempts);
END $$;
CREATE FUNCTION maintenance_status() RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(s) ORDER BY s.name) FROM maintenance_schedules s),'[]'::jsonb),
 'dead_letters_24h',(SELECT count(*) FROM maintenance_runs WHERE outcome='dead_letter' AND finished_at>now()-interval '24 hours'),
 'stored_outbox_events',(SELECT count(*) FROM outbox))
$$;
REVOKE ALL ON FUNCTION maintenance_run_due(),maintenance_status() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION maintenance_run_due(),maintenance_status() TO velora_runtime;
REVOKE EXECUTE ON FUNCTION expire_payments(),mature_savings(),expire_jobs(),expire_protection(),security_cleanup(),telegram_cleanup(),core_cleanup() FROM velora_runtime;
