-- DB-local scheduler. Work, schedule advancement and success audit use one transaction.
CREATE TABLE maintenance_schedules (
 name TEXT PRIMARY KEY NOT NULL CHECK(name IN ('payments','savings','jobs','protection','cleanup')),
 period_seconds INTEGER NOT NULL CHECK(period_seconds BETWEEN 10 AND 3600),
 next_run_at INTEGER NOT NULL DEFAULT(unixepoch()),
 failures INTEGER NOT NULL DEFAULT 0 CHECK(failures BETWEEN 0 AND 5),
 last_attempt_at INTEGER,last_success_at INTEGER,last_count INTEGER CHECK(last_count>=0),last_error TEXT
) STRICT;
INSERT INTO maintenance_schedules(name,period_seconds) VALUES ('payments',15),('savings',60),('jobs',60),('protection',60),('cleanup',300);
CREATE INDEX maintenance_due ON maintenance_schedules(next_run_at,name);
CREATE TABLE maintenance_runs (
 id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL REFERENCES maintenance_schedules(name),started_at INTEGER NOT NULL,finished_at INTEGER NOT NULL,
 outcome TEXT NOT NULL CHECK(outcome IN ('ok','retry','dead_letter')),affected INTEGER CHECK(affected>=0),error_class TEXT,
 CHECK(finished_at>=started_at),CHECK((outcome='ok')=(affected IS NOT NULL)),CHECK((outcome='ok')=(error_class IS NULL))
) STRICT;
CREATE INDEX maintenance_runs_time ON maintenance_runs(finished_at);
INSERT INTO settings(key,value) VALUES ('maintenance_retention_seconds',1209600),('maintenance_retry_cap_seconds',300),('maintenance_dead_letter_seconds',900);
