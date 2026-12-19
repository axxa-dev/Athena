#!/usr/bin/env python3
"""Send the signed CI artifact to Google Play testing. Never publish to production."""

import base64
import hashlib
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

OAUTH = 'https://oauth2.googleapis.com/token'
API = 'https://androidpublisher.googleapis.com/androidpublisher/v3/applications/ro.athena/edits'
UPLOAD = 'https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/ro.athena/edits'
# A track's status per mode. An app Google Play has not yet published (a draft app) takes only draft releases outside
# internal testing; its alpha release is sent for review from the Play Console.
MODES = {'draft-internal': {'internal': 'draft'}, 'internal-alpha': {'internal': 'completed', 'alpha': 'draft'}}


def encoded(data):
    return base64.urlsafe_b64encode(data).rstrip(b'=').decode('ascii')


def authenticate():
    account = json.loads(os.environ.pop('PLAY_SERVICE_ACCOUNT_JSON'))
    now = int(time.time())
    claims = {'iss': account['client_email'], 'scope': 'https://www.googleapis.com/auth/androidpublisher',
              'aud': OAUTH, 'iat': now, 'exp': now + 3600}
    header = encoded(b'{"alg":"RS256","typ":"JWT"}')
    unsigned = f'{header}.{encoded(json.dumps(claims).encode())}'
    # The Linux runner passes an anonymous in-memory file to OpenSSL, never a path on disk or a key in argv.
    with os.fdopen(os.memfd_create('play-signing'), 'w+b') as key:
        key.write(account['private_key'].encode())
        key.seek(0)
        signature = subprocess.run(['openssl', 'dgst', '-sha256', '-sign', f'/proc/self/fd/{key.fileno()}'],
                                   pass_fds=(key.fileno(),), input=unsigned.encode(), capture_output=True,
                                   timeout=15, check=True).stdout
    data = urllib.parse.urlencode({'grant_type': 'urn:ietf:params:oauth:grant-type:jwt-bearer',
                                   'assertion': f'{unsigned}.{encoded(signature)}'}).encode()
    with urllib.request.urlopen(OAUTH, data, timeout=60) as response:
        return json.load(response)['access_token']


def publisher(token):
    def request(method, url, body=None):
        headers = {'Authorization': f'Bearer {token}'}
        upload = hasattr(body, 'fileno')
        if upload:
            headers['Content-Type'] = 'application/octet-stream'
            headers['Content-Length'] = str(os.fstat(body.fileno()).st_size)
        elif body is not None:
            headers['Content-Type'] = 'application/json'
            body = json.dumps(body).encode()
        req = urllib.request.Request(url, data=body, method=method, headers=headers)
        with urllib.request.urlopen(req, timeout=1800 if upload else 120) as response:
            payload = response.read()
        return json.loads(payload) if payload else {}
    return request


def release(call, bundle, code, name, mode):
    tracks = MODES[mode]
    with open(bundle, 'rb') as file:
        digest = hashlib.file_digest(file, 'sha256').hexdigest()
        file.seek(0)
        edit = call('POST', API, {})['id']
        commit_started = False
        try:
            uploaded = call('POST', f'{UPLOAD}/{edit}/bundles?uploadType=media', file)
            if str(uploaded['versionCode']) != code or uploaded['sha256'].lower() != digest:
                raise ValueError('Uploaded bundle differs from the signed build')
            for track, status in tracks.items():
                body = {'track': track, 'releases': [{'name': name, 'versionCodes': [code], 'status': status}]}
                call('PUT', f'{API}/{edit}/tracks/{track}', body)
            call('POST', f'{API}/{edit}:validate')
            # Never repeat a commit after an ambiguous response.
            commit_started = True
            call('POST', f'{API}/{edit}:commit')
        finally:
            if not commit_started:
                call('DELETE', f'{API}/{edit}')
    check = call('POST', API, {})['id']
    try:
        for track, status in tracks.items():
            state = call('GET', f'{API}/{check}/tracks/{track}')
            if state.get('track') != track or not any(
                r.get('status') == status and code in r.get('versionCodes', []) for r in state.get('releases', [])
            ):
                raise ValueError(f'{track} does not contain the expected release after commit')
            print(f'Verified Google Play: {track}, build {code}, {status}')
    finally:
        call('DELETE', f'{API}/{check}')


if __name__ == '__main__':
    if len(sys.argv) != 5 or sys.argv[4] not in MODES or not sys.argv[2].isdecimal():
        sys.exit('Expected bundle, build number, release name and a testing mode')
    try:
        release(publisher(authenticate()), *sys.argv[1:])
    except urllib.error.HTTPError as error:
        # Google's own explanation: no credential or token is in it.
        try:
            reason = json.loads(error.read()).get('error', {}).get('message', '')
        except (OSError, ValueError, AttributeError):
            reason = ''
        sys.exit(f'Google Play HTTP {error.code}: {reason[:300]} Check the Play Console before retrying.')
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f'Play upload or verification failed ({type(error).__name__}). Check Play Console before retrying.')
