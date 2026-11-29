#!/usr/bin/env python3
"""Read-only Telegram Bot API preflight. Token exclusively via environment or hidden prompt.
Never calls getUpdates, changes webhook, or logs URLs / API response bodies.
"""
import argparse, getpass, json, os, re, sys, urllib.error, urllib.request

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):return None

def valid_token(token):
    return re.fullmatch(r'[0-9]+:[A-Za-z0-9_-]{20,100}', token or '') is not None

def call(token,method,opener=None):
    if method not in ('getMe','getWebhookInfo'):raise ValueError('unsupported method')
    if not valid_token(token):return None,'invalid token format'
    # Ignore ambient proxies; HTTPS certificate checks remain enabled.
    opener=opener or urllib.request.build_opener(urllib.request.ProxyHandler({}),NoRedirect())
    request=urllib.request.Request('https://api.telegram.org/bot'+token+'/'+method,data=b'{}',headers={'Content-Type':'application/json'},method='POST')
    try:
        with opener.open(request,timeout=15) as response:
            raw=response.read(65537)
        if len(raw)>65536:return None,'oversized response'
        obj=json.loads(raw)
        if not isinstance(obj,dict) or obj.get('ok') is not True or not isinstance(obj.get('result'),dict):return None,'API rejected or malformed response'
        return obj['result'],None
    except urllib.error.HTTPError as e:return None,f'HTTP {e.code}'
    except (OSError,ValueError,TypeError):return None,'network/TLS/JSON error'

def check(token,opener=None):
    me,error=call(token,'getMe',opener)
    if error:return False,'getMe: '+error
    if me.get('is_bot') is not True or type(me.get('id')) is not int or me['id']<=0 or not re.fullmatch(r'[A-Za-z0-9_]{1,64}',str(me.get('username',''))):return False,'invalid bot identity'
    info,error=call(token,'getWebhookInfo',opener)
    if error:return False,'getWebhookInfo: '+error
    if not isinstance(info.get('url'),str):return False,'invalid webhook status'
    if info['url']:return False,'webhook configured; long polling would conflict (not modified)'
    return True,'Bot identity verified; webhook absent. No polling or message delivery tested.'

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--prompt',action='store_true');args=p.parse_args()
    token=getpass.getpass('Telegram bot token: ') if args.prompt else os.environ.get('TELEGRAM_BOT_TOKEN','')
    ok,message=check(token);print(('PASS: ' if ok else 'FAIL: ')+message);return 0 if ok else 1
if __name__=='__main__':sys.exit(main())
