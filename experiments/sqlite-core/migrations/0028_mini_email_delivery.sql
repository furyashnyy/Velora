-- Old pending codes have unknown delivery state. Invalidate only these challenges.
ALTER TABLE mini_email_challenges ADD COLUMN delivered_at INTEGER;
DELETE FROM mini_email_challenges;
