#!/usr/bin/env python3
"""Exercise the actual running SQLite worker; detailed retry injection in Rust tests."""
import os
import sqlite_fixture as fixture

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MAINTENANCE_TEST')=='1'
    prior=fixture.schedule_payments()
    fixture.wait_for(lambda:fixture.payment_runs()>prior)
    assert fixture.payment_runs()==prior+1
    assert fixture.payment_cooldown()
    fixture.ledger()
    print('PASS: running worker claims due task, audit, cooldown, ledger')
if __name__=='__main__':main()
