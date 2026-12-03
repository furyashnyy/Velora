"""Live localhost-only SMTP/HTTP test on a disposable SQLite database."""
import json, os, queue, re, secrets, socket, socketserver, sqlite3, subprocess, sys, tempfile, threading, time, urllib.request, urllib.error
from email import message_from_bytes, policy
messages=queue.Queue()
class Smtp(socketserver.StreamRequestHandler):
    def handle(self):
        self.wfile.write(b'220 example.test ESMTP\r\n')
        body=None
        for line in self.rfile:
            cmd=line.strip().upper()
            if body is not None:
                if cmd==b'.':
                    messages.put(b''.join(body))
                    body=None
                    self.wfile.write(b'250 OK\r\n')
                else: body.append(line)
            elif cmd.startswith(b'EHLO'): self.wfile.write(b'250-example.test\r\n250 8BITMIME\r\n')
            elif cmd.startswith((b'MAIL FROM',b'RCPT TO',b'RSET')): self.wfile.write(b'250 OK\r\n')
            elif cmd==b'DATA':
                body=[]
                self.wfile.write(b'354 End with .\r\n')
            elif cmd==b'QUIT':
                self.wfile.write(b'221 Bye\r\n')
                break
            else: self.wfile.write(b'500 Unrecognized\r\n')

if __name__ != '__main__':
    raise SystemExit('Run directly with a locally built velora-server binary.')

with socketserver.ThreadingTCPServer(('127.0.0.1',0),Smtp) as smtp, tempfile.TemporaryDirectory(prefix='velora-disposable-stage-') as d:
    threading.Thread(target=smtp.serve_forever,daemon=True).start()
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0))
        addr=f'127.0.0.1:{sock.getsockname()[1]}'
    db=d+'/fixture.sqlite3'
    env={'PATH':os.environ['PATH'],'APP_ENV':'development','APP_BIND':addr,'ALLOWED_HOSTS':addr,'SQLITE_PATH':db,'SMTP_HOST':'127.0.0.1','SMTP_PORT':str(smtp.server_address[1]),'SMTP_TLS':'false','SMTP_FROM':'velora@example.test'}
    subprocess.run([sys.argv[1],'--init'],env=env,check=True,stdout=subprocess.DEVNULL)
    with subprocess.Popen([sys.argv[1]],env=env,stdout=subprocess.DEVNULL) as p:
        def http(path,payload=None,token=None):
            headers={'Content-Type':'application/json'}
            if token: headers['Authorization']='Bearer '+token
            req=urllib.request.Request('http://'+addr+'/api/v1'+path,None if payload is None else json.dumps(payload).encode(),headers)
            try:
                with urllib.request.urlopen(req,timeout=15) as r: return r.status,json.load(r)
            except urllib.error.HTTPError as e: return e.code,e.read()
        try:
            for _ in range(80):
                try:
                    with urllib.request.urlopen('http://'+addr+'/healthz',timeout=.5) as r:
                        assert r.status==200
                        break
                except OSError: time.sleep(.1)
            else: raise AssertionError('server startup')
            name,old,email='stage_fixture',secrets.token_hex(24),'fixture@example.test'
            status,reg=http('/auth/register',{'username':name,'password':old})
            assert status==200
            t=reg['token']
            with sqlite3.connect(db) as c:
                c.execute('UPDATE users SET telegram_only=1,email=?,email_verified=1 WHERE username=?',(email,name))
                c.execute('INSERT INTO telegram_links(user_id,telegram_id) SELECT id,5412398 FROM users WHERE username=?',(name,))
                c.execute('INSERT INTO mini_consents(user_id) SELECT id FROM users WHERE username=?',(name,))
            assert http('/security/step-up',{'purpose':'password_set'},t)==(200,{'ok':True,'expires_in':600})
            msg=message_from_bytes(messages.get(timeout=5),policy=policy.default)
            assert msg.get_content_type()=='multipart/alternative'
            assert msg['Subject']=='Velora · Установка пароля'
            plain=msg.get_body(preferencelist=('plain',)).get_content()
            html=msg.get_body(preferencelist=('html',)).get_content()
            otp=re.search(r'(?<!\d)(\d{6})(?!\d)',plain).group(1)
            assert re.search(r'>'+otp+r'</p>',html) and '10 минут' in html and '10 минут' in plain
            assert 'href=' not in html and 'src=' not in html
            wrong='000000' if otp!='000000' else '000001'
            verify='/security/password/initial/verify'
            final='/security/password/initial'
            new=secrets.token_hex(24)
            assert http(final,{'email_code':otp,'new_password':new},t)[0]==422
            assert http(verify,{'email_code':wrong},t)[0]==403
            status,grant=http(verify,{'email_code':otp},t)
            assert status==200 and grant['ok'] is True and grant['expires_in']==300
            assert http('/me',token=t)[1]['telegram_only'] is True
            assert http(verify,{'email_code':otp},t)[0]==403
            assert http(final,{'proof':grant['proof'],'new_password':new},t)==(200,{'ok':True,'reauthenticate':True})
            assert http('/me',token=t)[0]==401
            status,reg=http('/auth/email/login',{'email':email,'password':new})
            assert status==200 and http('/me',token=reg['token'])[1]['telegram_only'] is False
            assert http('/telegram/mini',token=reg['token'])[1]['enabled'] is True
            print('PASS: live email OTP verification, no state change before final, no OTP replay/direct completion, new email login and retained Telegram consent')
        finally:
            p.terminate()
            p.wait(timeout=8)
            smtp.shutdown()
