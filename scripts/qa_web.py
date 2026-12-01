#!/usr/bin/env python3
"""Local WEB-P0.2 smoke test with an injected CLI (no media/network)."""
import argparse
import json
import signal
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

BASE = 'http://127.0.0.1:8780'
PAYLOAD = {'url': 'https://youtu.be/7Yx_7byZiFU?si=discard', 'mode': 'whisper', 'language': 'fr'}


def request(path, data=None, headers=None):
    hdr = {'Origin': BASE, 'Content-Type': 'application/json'}
    hdr.update(headers or {})
    req = urllib.request.Request(BASE + path, data=None if data is None else json.dumps(data).encode(), headers=hdr)
    try:
        with urllib.request.urlopen(req, timeout=3) as response:
            return response.status, response.read(), response.headers
    except urllib.error.HTTPError as error:
        return error.code, error.read(), error.headers


def wait_state(expected, timeout=10):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        code, body, _ = request('/api/status')
        assert code == 200
        state = json.loads(body)
        if state['state'] == expected:
            return state
        if state['state'] == 'failed' and expected != 'failed':
            raise AssertionError(state)
        time.sleep(0.1)
    raise AssertionError(f'No state {expected}')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', required=True, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as root:
        cli = Path(root) / 'fake cli'
        cli.write_text('''#!/usr/bin/env python3
import os, pathlib, sys, time
assert os.environ['GOTOO_VID2TXT_WEB_EVENTS'] == '1'
args = sys.argv[1:]
assert args[0] == 'transcribe'
assert args[1] == 'https://www.youtube.com/watch?v=7Yx_7byZiFU'
assert args[args.index('--exporter') + 1] == 'txt'
assert args[args.index('--language') + 1] == 'fr'
mode = args[args.index('--transcript-source') + 1]
def emit(line):
    print(line, file=sys.stderr, flush=True)
if mode == 'youtube':
    emit('GOTOO_WEB_STAGE captions')
    time.sleep(0.5)
    sys.exit(7)
assert mode in ('whisper', 'auto')
emit('GOTOO_WEB_STAGE acquisition')
emit('GOTOO_WEB_STAGE normalization')
emit('GOTOO_WEB_STAGE whisper')
emit('whisper_backend_init_gpu: using CUDA0 backend')
emit('PRIVATE-DIAGNOSTIC-DO-NOT-EXPOSE')
emit('x' * 20000)
emit('whisper_print_progress_callback: progress =  37%')
emit('whisper_print_progress_callback: progress =  10%')
time.sleep(2)
emit('whisper_print_progress_callback: progress = 100%')
emit('GOTOO_WEB_STAGE export')
pathlib.Path(args[args.index('--output') + 1]).write_text('Texte de test <script>non exécuté</script>\\n', encoding='utf-8')
''', encoding='utf-8')
        cli.chmod(0o700)
        server = subprocess.Popen([str(args.binary.resolve()), '--cli-bin', str(cli)])
        try:
            deadline = time.monotonic() + 10
            while True:
                assert server.poll() is None, 'Server exited (port busy?)'
                try:
                    code, body, headers = request('/')
                    if code == 200:
                        break
                except urllib.error.URLError:
                    pass
                if time.monotonic() > deadline:
                    raise AssertionError('Server startup timeout')
                time.sleep(0.1)
            assert b'gotoo_vid2txt' in body
            assert headers['Cache-Control'] == 'no-store'
            assert 'frame-ancestors' in headers['Content-Security-Policy']
            assert request('/app.js')[0] == 200
            assert request('/style.css')[0] == 200
            assert request('/api/status', headers={'Host': 'evil.test:8780'})[0] == 403
            assert request('/api/transcribe', PAYLOAD, {'Origin': 'http://evil.test'})[0] == 403
            assert request('/api/transcribe', {**PAYLOAD, 'url': 'file:///etc/passwd'})[0] == 400
            assert request('/api/transcribe', {**PAYLOAD, 'language': '--help'})[0] == 400
            assert request('/api/transcribe', {**PAYLOAD, 'output': '/tmp/forbidden'})[0] == 422
            assert request('/api/transcribe', {**PAYLOAD, 'mode': 'invalid'})[0] == 422
            assert request('/api/transcribe', {**PAYLOAD, 'url': 'x' * 5000})[0] == 413
            wait_state('idle')
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            assert request('/api/transcribe', PAYLOAD)[0] == 409
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                running = wait_state('running')
                if running['percent'] == 37:
                    break
                time.sleep(0.05)
            else:
                raise AssertionError('No real progress event observed')
            assert running['stage'] == 'whisper'
            assert running['cuda'] is True
            assert running['last_activity_ms'] is not None
            assert 'PRIVATE-DIAGNOSTIC' not in json.dumps(running)
            assert [v['stage'] for v in running['history']] == ['preparation', 'acquisition', 'normalization']
            result = wait_state('done')
            assert result['text'] == 'Texte de test <script>non exécuté</script>\n'
            assert result['elapsed_ms'] >= 1900
            assert result['stage'] == 'export'
            assert request('/api/cancel', {'job_id': result['job_id']})[0] == 409
            assert request('/api/transcribe', {**PAYLOAD, 'mode': 'youtube'})[0] == 202
            failed = wait_state('failed')
            assert 'text' not in failed
            assert request('/api/transcribe', {**PAYLOAD, 'mode': 'auto'})[0] == 202
            wait_state('done')
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            running = wait_state('running')
            assert request('/api/cancel', {'job_id': running['job_id'] - 1})[0] == 409
            assert request('/api/cancel', {'job_id': running['job_id']}, {'Origin': 'http://evil.test'})[0] == 403
            assert request('/api/cancel', {'job_id': running['job_id']})[0] == 202
            cancelled = wait_state('cancelled')
            assert 'text' not in cancelled
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            wait_state('done')
            print('WEB-P0.2 HTTP smoke: PASS')
        finally:
            if server.poll() is None:
                server.send_signal(signal.SIGINT)
                try:
                    server.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()


if __name__ == '__main__':
    main()
