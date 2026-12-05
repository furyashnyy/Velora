"""Regression with the real local Velora router and a disposable SQLite database."""
import json
from uuid import uuid4

from service_hosts_live import BANK, request, server


def main():
    with server() as port:
        def get(path, headers=None):
            return request(port, BANK, 'GET', path, headers=headers)

        def post(path, body=None, headers=None):
            return request(port, BANK, 'POST', path, json.dumps(body or {}),
                           {'Content-Type': 'application/json', 'Origin': 'https://' + BANK, **(headers or {})})

        old = '/api/v1/mini/admin'
        retired_id = str(uuid4())
        owner = {'Authorization': 'Bearer vown_' + 'a' * 64}
        for path in ('', '/overview', '/finance', '/audit', '/schema', '/jobs', '/catalog',
                     '/users', f'/users/{retired_id}', '/support', f'/support/{retired_id}',
                     '/banks', f'/banks/{retired_id}', '/bank-terms', '/bank-applications',
                     '/payment-tariffs', '/card-authorization'):
            assert get(old + path, owner)[0] == 404, path
        for path in ('/exchange', '/recovery', '/actions/maintenance', '/card-authorization',
                     '/catalog', '/banks', f'/bank-applications/{retired_id}',
                     '/payment-tariffs/SIM:VLR', f'/users/{retired_id}/suspend',
                     f'/users/{retired_id}/role', f'/users/{retired_id}/card',
                     f'/users/{retired_id}/balance', f'/support/{retired_id}'):
            assert post(old + path, headers=owner)[0] == 404, path
        assert post('/api/v1/auth/browser/recovery')[0] == 404
        assert get('/admin')[0] == 404
        assert get('/assets/mini-admin.css')[0] == 404
        assert get('/assets/mini-admin.js')[0] == 404

        for url in ('/mini?view=admin', '/mini?view=%61dmin&extra=discard'):
            assert get(url)[:2] == (303, '/mini?view=read'), url
        for path in ('/mini?view=read', '/mini?view=fast-pay', '/mini'):
            status, _, page = get(path)
            assert status == 200 and b'/assets/mini.js' in page
            assert b'mini-admin' not in page and b'admin-nav' not in page
        status, _, page = get('/bank')
        assert status == 200 and b'data-screen="login"' in page and b'owner-recovery' not in page
        assert get('/assets/mini.js')[0] == 200
        assert get('/assets/bank.js')[0] == 200
        # The old privileged token cannot become an ordinary account session.
        assert get('/api/v1/me', owner)[0] == 401
        assert post('/api/v1/mini/logout', headers=owner)[0] == 401
        # No bot is configured in this isolated HTTP fixture; ordinary Mini bank
        # routes are present, retain their configuration gate, and are not 404.
        assert get('/mini/bank')[0] == 503
        assert post('/api/v1/mini/bank-session', {'init_data': ''})[0] == 503
        assert get('/api/v1/network/merchants/' + retired_id + '/card-authorization')[0] == 401
        assert get('/api/v1/managed-banks/velora/card-authorization')[0] == 401

    print('PASS: removed admin routes and old credentials, safe legacy redirect, normal Bank/Mini pages and guarded business routes')


if __name__ == '__main__':
    main()
