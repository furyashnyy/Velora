-- Fixed endpoint/outcome counters, not request logs.
-- No network addresses, headers, raw keys, queries, request/response payloads
-- or end-user/resource IDs are stored here. Live window: at most 168 hourly bins.
CREATE TABLE developer_key_usage (
 key_id TEXT NOT NULL REFERENCES developer_keys(id) ON DELETE CASCADE,
 bucket_start INTEGER NOT NULL CHECK(bucket_start>=0 AND bucket_start%3600=0),
 endpoint TEXT NOT NULL CHECK(endpoint IN ('accounts','history')),
 success_count INTEGER NOT NULL DEFAULT 0 CHECK(success_count>=0),
 scope_denied_count INTEGER NOT NULL DEFAULT 0 CHECK(scope_denied_count>=0),
 last_seen_at INTEGER NOT NULL CHECK(last_seen_at>=bucket_start AND last_seen_at<bucket_start+3600),
 PRIMARY KEY(key_id,bucket_start,endpoint),
 CHECK(success_count+scope_denied_count>0)
) STRICT;
CREATE INDEX developer_key_usage_retention ON developer_key_usage(bucket_start);
CREATE VIEW control_developer_key_usage_7d AS
 SELECT key_id,sum(success_count) AS success_7d,sum(scope_denied_count) AS scope_denied_7d,
        max(last_seen_at) AS last_seen_at
 FROM developer_key_usage WHERE bucket_start >= (unixepoch()/3600-167)*3600
 GROUP BY key_id;
