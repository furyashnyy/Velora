"""Authenticated campaign HTTP → queue → TLS SMTP and HTTPS Telegram protocol.

Only the Rust test executable can redirect these transports. This runner configures
that executable with no inherited application secrets and opens IPv4 loopback only.
"""
import argparse
from contextlib import contextmanager, ExitStack
from email import policy
from email.parser import BytesParser
import http.server
import json
import os
from pathlib import Path
import secrets
import socket
import socketserver
import sqlite3
import ssl
import subprocess
import tempfile
import threading
import time
from uuid import uuid4

from control_center_live import TEST_TELEGRAM
from control_center_live import (
    BANK, PREFIX, TEST_BOT, admin_step_up, api, attach_test_telegram, ok,
    signed_telegram,
)
from mfa_smoke import totp

PREFS = '/api/v1/notifications/campaign-preferences'
CAMPAIGNS = PREFIX + '/resources/notice-campaigns'
NOTICES = PREFIX + '/resources/notice-templates'
DELIVERIES = PREFIX + '/resources/notice-deliveries'
TOPIC = 'Loopback notice'
RETRY_TOPIC = 'Loopback retry'
BODY = 'Синтетическое уведомление. <b>Текст</b> https://example.invalid/'
SENDER = 'wire@fixture.invalid'
ACCEPTED = 'wire_accept@fixture.invalid'
REVOKED = 'wire_revoke@fixture.invalid'
ACCEPTED_TG = 50001
REVOKED_TG = 50002
DEADLINE = 20


def setup_tls(root):
    ca, key = root/'ca.pem', root/'ca.key'
    csr, cert, relay_key = root/'relay.csr', root/'relay.pem', root/'relay.key'
    ext = root/'extensions.cnf'
    ext.write_text('subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n', encoding='ascii')

    def cmd(*args):
        subprocess.run(['openssl', *args], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=True, timeout=15)

    cmd('req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-subj',
        '/CN=Velora disposable notice CA', '-days', '1', '-keyout', str(key), '-out', str(ca),
        '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign,cRLSign')
    cmd('req', '-new', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=127.0.0.1',
        '-keyout', str(relay_key), '-out', str(csr))
    cmd('x509', '-req', '-in', str(csr), '-CA', str(ca), '-CAkey', str(key), '-set_serial', '42',
        '-extfile', str(ext), '-days', '1', '-out', str(cert))
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_cert_chain(cert, relay_key)
    return ca, ctx


class Transcript:
    def __init__(self):
        self.items = []
        self.errors = []

    def result(self, channel, title, recipient):
        count = sum(x[:3] == (channel, title, recipient) for x in self.items)
        return 'retry' if title == RETRY_TOPIC and count == 0 else 'accepted'


class Smtp(socketserver.BaseRequestHandler):
    def handle(self):
        relay, sock = self.server, self.request
        sock.settimeout(8)
        f = sock.makefile('rb')
        secured = isinstance(sock, ssl.SSLSocket)
        sender = recipient = None

        def send(s):
            sock.sendall(s)

        try:
            send(b'220 localhost fixture SMTP\r\n')
            for _ in range(20):
                line = f.readline(4096)
                if not line:
                    break
                command = line.strip()
                if command.startswith(b'EHLO'):
                    send(b'250-localhost\r\n250 STARTTLS\r\n' if not secured else b'250 localhost\r\n')
                elif command == b'STARTTLS':
                    assert not secured
                    send(b'220 Ready for TLS\r\n')
                    f.close()
                    sock = relay.tls.wrap_socket(sock, server_side=True)
                    f = sock.makefile('rb')
                    secured = True
                elif command.startswith(b'MAIL FROM:'):
                    assert secured and command.startswith(f'MAIL FROM:<{SENDER}>'.encode())
                    sender = SENDER
                    send(b'250 Sender OK\r\n')
                elif command.startswith(b'RCPT TO:'):
                    assert secured and sender
                    recipient = command[len(b'RCPT TO:<'):-1].decode()
                    assert recipient in (ACCEPTED, REVOKED)
                    send(b'250 Recipient OK\r\n')
                elif command == b'DATA':
                    assert secured and sender and recipient
                    send(b'354 Send synthetic data\r\n')
                    lines = []
                    for _ in range(120):
                        part = f.readline(4096)
                        assert part
                        if part == b'.\r\n':
                            break
                        lines.append(part[1:] if part.startswith(b'..') else part)
                    else:
                        raise AssertionError('missing final SMTP DATA line')
                    msg = BytesParser(policy=policy.default).parsebytes(b''.join(lines))
                    title = str(msg['Subject']).removeprefix('Velora · ')
                    assert title in (TOPIC, RETRY_TOPIC)
                    assert msg.get_content_type() == 'text/plain' and msg.get_content_charset() == 'utf-8'
                    assert BODY in msg.get_content()
                    assert str(msg['To']) == recipient and str(msg['From']) == sender
                    assert str(msg['Message-ID']).endswith('@velora.invalid>')
                    outcome = relay.transcript.result('email', title, recipient)
                    relay.transcript.items.append(('email', title, recipient, outcome, str(msg['Message-ID'])))
                    send(b'451 Temporary fixture refusal\r\n' if outcome == 'retry' else b'250 Accepted by fixture\r\n')
                    sender = recipient = None
                elif command == b'QUIT':
                    send(b'221 Bye\r\n')
                    break
                else:
                    raise AssertionError('unknown SMTP command')
        except Exception as error:
            relay.transcript.errors.append(('SMTP', repr(error)))
            raise
        finally:
            f.close()
            sock.close()


class Telegram(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        relay = self.server
        try:
            assert self.path == f'/bot{TEST_BOT}/sendMessage'  # Exact synthetic path; never log it.
            assert self.headers['Content-Type'] == 'application/json'
            size = int(self.headers['Content-Length'])
            assert 0 < size < 4096
            payload = json.loads(self.rfile.read(size))
            user = payload['chat_id']
            assert user in (ACCEPTED_TG, REVOKED_TG)
            title, text = payload['text'].removeprefix('Velora · ').split('\n\n', 1)
            assert title in (TOPIC, RETRY_TOPIC) and text == BODY
            assert payload['protect_content'] is True and payload['link_preview_options'] == {'is_disabled': True}
            assert 'parse_mode' not in payload
            outcome = relay.transcript.result('telegram', title, user)
            relay.transcript.items.append(('telegram', title, user, outcome, None))
            response = (429, {'ok': False, 'error_code': 429, 'parameters': {'retry_after': 80}}) if outcome == 'retry' else (
                200, {'ok': True, 'result': {'message_id': 9}})
            wire = json.dumps(response[1]).encode()
            self.send_response(response[0])
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(wire)))
            self.end_headers()
            self.wfile.write(wire)
        except Exception as error:
            relay.transcript.errors.append(('Telegram HTTPS', repr(error)))
            raise


@contextmanager
def local_provider(kind, handler, tls, transcript, tls_on_connect=False):
    with kind(('127.0.0.1', 0), handler) as server:
        server.tls = tls
        server.transcript = transcript
        if tls_on_connect:
            server.socket = tls.wrap_socket(server.socket, server_side=True)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server.server_address[1]
        finally:
            server.shutdown()
            worker.join(timeout=3)


class SmtpFixture(socketserver.ThreadingTCPServer):
    daemon_threads = True


def until(predicate):
    end = time.monotonic() + DEADLINE
    result = predicate()
    while not result and time.monotonic() < end:
        time.sleep(0.10)
        result = predicate()
    assert result, 'fixture timed out; inspect provider transcript and server logs'
    return result


@contextmanager
def server(binary, env):
    child = [binary, '--ignored', '--exact', 'notice_wire_fixture::launch', '--nocapture']
    with open(Path(env['SQLITE_PATH']).parent/'server.log','ab') as log:
        proc = subprocess.Popen(child, env=env, stdout=log, stderr=subprocess.STDOUT)
        port = int(env['APP_BIND'].split(':')[1])

        def ready():
            assert proc.poll() is None, 'fixture server exited'
            try:
                return api(port, '/healthz')[0] == 200
            except OSError:
                return False
        try:
            until(ready)
            yield port
        except Exception:
            log.flush()
            print(Path(log.name).read_text(errors='replace')[-3500:])
            raise
        finally:
            proc.terminate()
            proc.wait(timeout=8)


def set_preference(port, bearer, channel, enabled):
    auth = {'Authorization': f'Bearer {bearer}'}
    rows = ok(api(port, PREFS, headers=auth))['channels']
    row = next(x for x in rows if x['channel'] == channel)
    assert row['available']
    body = dict(channel=channel, version=row['version'], enabled=enabled)
    updated = ok(api(port, PREFS, body, headers=auth))
    assert next(x for x in updated['channels'] if x['channel'] == channel)['enabled'] == enabled
    return row


def verify(binary, root, smtp_port, tg_port, ca, transcript, implicit):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    db_path = root/'wire-fixture.sqlite3'
    env = dict(PATH=os.environ['PATH'], APP_ENV='development', APP_BIND=f'127.0.0.1:{port}',
               ALLOWED_HOSTS=BANK, SQLITE_PATH=str(db_path), VELORA_LOG_HTTP='false',
               VELORA_MFA_KEY=secrets.token_hex(32), TELEGRAM_BOT_TOKEN=TEST_BOT,
               TELEGRAM_MINI_ORIGIN=f'https://{BANK}', VELORA_TELEGRAM_POLLING='0',
               SMTP_HOST='127.0.0.1', SMTP_PORT='465' if implicit else '587', SMTP_TLS='true', SMTP_FROM=SENDER,
               VELORA_TEST_SMTP_NOTICE_PORT=str(smtp_port),
               VELORA_TEST_NOTICE_CA=str(ca), VELORA_TEST_TELEGRAM_NOTICE_PORT=str(tg_port),
               VELORA_CONTROL_NOTICE_EMAIL='1', VELORA_CONTROL_NOTICE_TELEGRAM='1',
               VELORA_CONTROL_NOTICE_CAMPAIGNS='1', VELORA_TEST_NOTICE_MODE='serve')
    cmd = [binary, '--ignored', '--exact', 'notice_wire_fixture::launch']
    subprocess.run(cmd, env={**env, 'VELORA_TEST_NOTICE_MODE': 'init'}, check=True, timeout=30)
    owner = dict(username='wire_owner', password=secrets.token_hex(18))
    with server(binary, env) as port:
        owner_token = ok(api(port, '/api/v1/auth/register', owner))['token']
        auth = {'Authorization': f'Bearer {owner_token}'}
        mfa = ok(api(port, '/api/v1/security/mfa/begin', {'password': owner['password']}, headers=auth))
        activated = int(time.time()) // 30
        ok(api(port, '/api/v1/security/mfa/confirm', {'code': totp(mfa['secret'], activated)}, headers=auth))
        clients = {}
        for suffix, tid in (('accept', ACCEPTED_TG), ('revoke', REVOKED_TG)):
            login = f'wire_{suffix}'
            user = ok(api(port, '/api/v1/auth/register', dict(username=login, password=secrets.token_hex(18))))
            clients[suffix] = user['token']
            attach_test_telegram(db_path, login, tid)
    owner_id = attach_test_telegram(db_path, owner['username'])
    # Hold the disposable queue until both withdrawals are committed. This changes
    # only fixture scheduling, not application authorization, transport, or claims.
    with sqlite3.connect(db_path) as db:
        db.execute("""CREATE TRIGGER fixture_hold_notice AFTER INSERT ON control_notice_deliveries
             BEGIN UPDATE control_notice_deliveries SET next_attempt_at=unixepoch()+3600 WHERE id=NEW.id; END""")
    with server(binary, {**env, 'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM)}) as port:
        step = dict(password=owner['password'], code=totp(mfa['secret'], max(activated + 1, int(time.time()) // 30)),
                    init_data=signed_telegram())
        status, _, cookie = admin_step_up(port, step)
        assert status == 200, status
        token = cookie.split(';', 1)[0].split('=', 1)[1]
        csrf = ok(api(port, PREFIX+'/bootstrap', cookie=token))['csrf']
        headers = {'X-CSRF-Token': csrf}

        def admin(path, body=None, key=None):
            h = {**headers, 'Idempotency-Key': key or str(uuid4())} if body is not None else headers
            return api(port, path, body, token, h)

        def post(path, body, key=None):
            return admin(path, {**body, 'reason':'Local synthetic regression verification'}, key)

        def plan(channel, topic, names):
            return post(f'{CAMPAIGNS}/new/actions/plan-{channel}', dict(template=templates[topic], recipients=names))

        def rows(campaign):
            with sqlite3.connect(db_path) as db:
                return db.execute("""SELECT r.login_preview,d.id,d.state,d.attempts,d.campaign_skip_reason
                     FROM control_notice_campaign_recipients r JOIN control_notice_deliveries d ON d.notice_id=r.notice_id
                     WHERE r.campaign_id=? ORDER BY r.ordinal""", (campaign,)).fetchall()

        def release(campaign):
            with sqlite3.connect(db_path) as db:
                db.execute("""UPDATE control_notice_deliveries SET next_attempt_at=unixepoch()
                    WHERE notice_id IN (SELECT notice_id FROM control_notice_campaign_recipients WHERE campaign_id=?)
                    AND state IN ('queued','retry')""", (campaign,))

        templates = {topic: ok(post(f'{NOTICES}/new/actions/register', dict(title=topic, body=BODY)))['id']
                     for topic in (TOPIC, RETRY_TOPIC)}
        for channel in ('email', 'telegram'):
            no_consent = plan(channel, TOPIC, 'wire_accept wire_revoke')
            assert no_consent[0] == 400 and no_consent[1]['error'] == 'campaign_recipients_unavailable', no_consent
            for bearer in clients.values():
                assert not set_preference(port, bearer, channel, True)['enabled']
        assert transcript.items == []

        for topic in (TOPIC, RETRY_TOPIC):
            for channel in ('email', 'telegram'):
                names = 'wire_accept wire_revoke' if topic == TOPIC else 'wire_accept'
                cid = ok(plan(channel, topic, names))['id']
                preview = ok(admin(f'{CAMPAIGNS}/{cid}'))['record']
                assert preview['channel'] == channel and [r['login'] for r in preview['recipients']] == names.split()
                assert preview['title'] == topic and preview['body'] == BODY and rows(cid) == []
                publish = f'{CAMPAIGNS}/{cid}/actions/publish'
                assert post(publish, dict(confirmation='ОПУБЛИКОВАТЬ'))[0] == 400
                key = str(uuid4())
                receipt = ok(post(publish, dict(confirmation='ОТПРАВИТЬ'), key))
                assert receipt['status'] == 'published'
                assert ok(post(publish, dict(confirmation='ОТПРАВИТЬ'), key))==receipt
                published = ok(admin(f'{CAMPAIGNS}/{cid}'))['record']
                assert [r['delivery_state'] for r in published['recipients']] == ['queued'] * len(names.split())
                jobs = rows(cid)
                assert [j[2:4] for j in jobs] == [('queued',0)] * len(jobs)
                if topic == TOPIC:
                    assert set_preference(port,clients['revoke'],channel,False)['enabled']
                    assert not set_preference(port,clients['revoke'],channel,True)['enabled']
                    assert rows(cid)[1][2:] == ('cancelled',0,'consent_or_binding_changed')
                release(cid)
                if topic == RETRY_TOPIC:
                    until(lambda: rows(cid)[0][2] == 'retry')
                    status = ok(admin(f'{DELIVERIES}/{jobs[0][1]}'))['record']
                    assert status['result_class'] == 'provider_retry' and status['attempts'] == 1
                    assert status['next_attempt_at'] >= int(time.time()) + (45 if channel=='email' else 65)
                    release(cid)
                until(lambda: rows(cid)[0][2] == 'submitted')
                status = ok(admin(f'{DELIVERIES}/{jobs[0][1]}'))['record']
                assert status['result_class'] == 'accepted'
                assert status['attempts'] == (2 if topic == RETRY_TOPIC else 1)

    assert not transcript.errors, transcript.errors
    for channel, recipient in (('email', ACCEPTED), ('telegram', ACCEPTED_TG)):
        assert [x[:4] for x in transcript.items if x[0]==channel] == [
            (channel, TOPIC, recipient, 'accepted'),
            (channel, RETRY_TOPIC, recipient, 'retry'),
            (channel, RETRY_TOPIC, recipient, 'accepted'),
        ]
    ids = [x[4] for x in transcript.items if x[:2]==('email',RETRY_TOPIC)]
    assert len(set(ids))==1, 'SMTP retry must preserve its delivery identity'
    smtp_mode = 'implicit TLS' if implicit else 'STARTTLS'
    print(f'PASS: consented SMTP {smtp_mode} and Telegram HTTPS captured on loopback; no-consent denied, withdrawal blocked queued wire delivery, retry status and provider acceptance persisted.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('test_binary', type=lambda path: Path(path).resolve())
    parser.add_argument('--implicit-smtp',action='store_true',help="test the application's port 465 mode instead of STARTTLS")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='velora-notice-wire-') as tmp, ExitStack() as stack:
        root = Path(tmp)
        ca, tls = setup_tls(root)
        transcript = Transcript()
        smtp = stack.enter_context(local_provider(SmtpFixture, Smtp, tls, transcript, args.implicit_smtp))
        telegram = stack.enter_context(local_provider(http.server.ThreadingHTTPServer, Telegram, tls, transcript, True))
        verify(args.test_binary, root, smtp, telegram, ca, transcript, args.implicit_smtp)


if __name__ == '__main__':
    main()
