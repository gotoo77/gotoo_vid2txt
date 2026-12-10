#!/usr/bin/env python3
"""Local WEB-P0.2 smoke test with an injected CLI (no media/network)."""
import argparse
import hashlib
import json
import select
import signal
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

BASE = 'http://127.0.0.1:8780'
PAYLOAD = {'url': 'https://youtu.be/7Yx_7byZiFU?si=discard', 'mode': 'whisper', 'language': 'fr'}
FACEBOOK = 'https://www.facebook.com/reel/2293031198220525'
INSTAGRAM = 'https://www.instagram.com/reels/DaxwLfnMZEU/'


def legacy_key(cli, model, url, language, mode):
    """Independent v1 identity oracle; also used to seed a hostile cache hit."""
    tool_hash = hashlib.sha256(cli.read_bytes()).hexdigest()
    identity = {
        'version': 1, 'url': url, 'language': language, 'mode': mode,
        'config': {
            'profile': {'default': {'source': 'yt_dlp', 'audio': 'ffmpeg',
                                    'transcriber': 'whisper_cpp', 'exporter': 'txt'}},
            'backends': {'yt_dlp': {'binary': str(cli)}, 'ffmpeg': {'binary': str(cli)},
                         'whisper_cpp': {'binary': str(cli), 'model': str(model)}}},
        'cli': tool_hash, 'yt_dlp': tool_hash,
        'ffmpeg': None if mode == 'youtube' else tool_hash,
        'whisper': None if mode == 'youtube' else tool_hash,
        'model': None if mode == 'youtube' else hashlib.sha256(model.read_bytes()).hexdigest(),
    }
    return hashlib.sha256(json.dumps(identity, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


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


def start_server(command):
    # Never probe an existing operator service or send it fixture video URLs.
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind(('127.0.0.1', 8780))
    server = subprocess.Popen(command, stdout=subprocess.PIPE)
    try:
        # This line is emitted by our child only after it has bound the port.
        # Waiting for it also closes the preflight-to-bind readiness race.
        assert select.select([server.stdout], [], [], 10)[0], 'Server startup timeout'
        line = server.stdout.readline()
        assert line == b'gotoo_vid2txt Web : http://127.0.0.1:8780\n', 'Server failed to bind/start'
        assert server.poll() is None, 'Server exited during startup'
        return server
    except BaseException:
        if server.poll() is None:
            server.send_signal(signal.SIGINT)
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
        server.stdout.close()
        raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', required=True, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as root:
        cli = Path(root) / 'fake cli'
        cli.write_text('''#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys, time
assert os.environ['GOTOO_VID2TXT_WEB_EVENTS'] == '1'
args = sys.argv[1:]
with (pathlib.Path(__file__).parent / 'invocations').open('a') as log:
    log.write('run\\n')
with (pathlib.Path(__file__).parent / 'argv.jsonl').open('a') as log:
    log.write(json.dumps(args) + '\\n')
assert args[0] == 'transcribe'
assert args[1] in ('https://www.youtube.com/watch?v=7Yx_7byZiFU',
                   'https://www.facebook.com/reel/2293031198220525',
                   'https://www.instagram.com/reels/DaxwLfnMZEU/')
assert args[args.index('--source') + 1] == 'yt-dlp'
assert args[args.index('--exporter') + 1] == 'txt'
language = args[args.index('--language') + 1]
assert language in ('fr', 'en')
mode = args[args.index('--transcript-source') + 1]
diarization = args[args.index('--diarize') + 1] if '--diarize' in args else None
if diarization:
    assert diarization in ('simple', 'adaptive')
    assert mode == 'whisper'
    assert args[args.index('--diarization-device') + 1] == 'cuda:0'
    assert args[args.index('--nemo-bin') + 1] == str(pathlib.Path(__file__))
    assert pathlib.Path(args[args.index('--output') + 1]).name == 'dialogue.md'
def emit(line):
    print(line, file=sys.stderr, flush=True)
if (pathlib.Path(__file__).parent / 'fail').exists():
    sys.exit(7)
if mode == 'youtube':
    assert 'youtube.com' in args[1], 'Non-YouTube URL must never reach captions mode'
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
if language == 'en':
    child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])
    fixture = pathlib.Path(__file__).parent
    (fixture / 'child.pid').write_text(str(child.pid))
    (fixture / 'workspace.path').write_text(os.environ['TMPDIR'])
    emit('whisper_print_progress_callback: progress =  37%')
    child.wait()
    sys.exit(9)
emit('whisper_print_progress_callback: progress =  37%')
emit('whisper_print_progress_callback: progress =  10%')
time.sleep(2)
emit('whisper_print_progress_callback: progress = 100%')
if diarization:
    emit('GOTOO_WEB_STAGE diarization')
    if (pathlib.Path(__file__).parent / 'diarization-fail').exists():
        sys.exit(8)
    if (pathlib.Path(__file__).parent / 'diarization-cancel').exists():
        child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])
        fixture = pathlib.Path(__file__).parent
        (fixture / 'diar-child.pid').write_text(str(child.pid))
        (fixture / 'diar-workspace.path').write_text(os.environ['TMPDIR'])
        child.wait()
        sys.exit(9)
    time.sleep(0.5)
emit('GOTOO_WEB_STAGE export')
if diarization:
    pathlib.Path(args[args.index('--output') + 1]).write_text('# Dialogue acoustique\\n\\n**speaker_1** Test\\n', encoding='utf-8')
    sys.exit(0)
pathlib.Path(args[args.index('--output') + 1]).write_text('Texte de test <script>non exécuté</script>\\n', encoding='utf-8')
''', encoding='utf-8')
        cli.chmod(0o700)
        model = Path(root) / 'model.bin'
        model.write_bytes(b'model-v1')
        cache = Path(root) / 'cache'
        launch = [str(args.binary.resolve()), '--cli-bin', str(cli),
                  '--yt-dlp-bin', str(cli), '--ffmpeg-bin', str(cli),
                  '--whisper-bin', str(cli), '--model', str(model), '--cache-dir', str(cache)]
        server = start_server(launch)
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
            idle = wait_state('idle')
            assert idle['diarization_available'] is False
            assert request('/api/transcribe', {**PAYLOAD, 'diarization': 'simple'})[0] == 400
            assert wait_state('idle') == idle
            assert not (Path(root) / 'invocations').exists()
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
            assert result['cache_state'] == 'miss' and result['cache_saved'] is True
            assert len(list(cache.glob('*.json'))) == 1
            assert cache.stat().st_mode & 0o777 == 0o700
            entry = next(cache.glob('*.json'))
            assert entry.stat().st_mode & 0o777 == 0o600
            assert entry.stem == legacy_key(cli, model, 'https://www.youtube.com/watch?v=7Yx_7byZiFU', 'fr', 'whisper')
            counter = Path(root) / 'invocations'
            assert len(counter.read_text().splitlines()) == 1
            assert request('/api/transcribe', {**PAYLOAD, 'url': 'https://www.youtube.com/watch?v=7Yx_7byZiFU'})[0] == 202
            hit = wait_state('done')
            assert hit['cache_state'] == 'hit' and hit['text'] == result['text']
            assert hit['cache_original_ms'] == result['cache_original_ms']
            assert hit['cuda'] is False
            assert len(counter.read_text().splitlines()) == 1
            # Verify persistence across server restart.
            server.send_signal(signal.SIGINT)
            server.wait(timeout=5)
            server = start_server(launch)
            deadline = time.monotonic() + 10
            while True:
                assert server.poll() is None
                try:
                    if request('/')[0] == 200:
                        break
                except urllib.error.URLError:
                    pass
                assert time.monotonic() < deadline
                time.sleep(0.1)
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            hit = wait_state('done')
            assert hit['cache_state'] == 'hit'
            assert len(counter.read_text().splitlines()) == 1
            assert request('/api/transcribe', {**PAYLOAD, 'refresh': True})[0] == 202
            fresh = wait_state('done')
            assert fresh['cache_state'] == 'bypass' and fresh['cache_saved'] is True
            assert len(counter.read_text().splitlines()) == 2
            # Corrupt entry is not trusted.
            entry.write_text('broken', encoding='utf-8')
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            repaired = wait_state('done')
            assert repaired['cache_state'] == 'invalid' and repaired['cache_saved'] is True
            assert len(counter.read_text().splitlines()) == 3
            # Model content change invalidates the previous key.
            model.write_bytes(b'model-v2')
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            result = wait_state('done')
            assert result['cache_state'] == 'miss' and result['cache_saved'] is True
            assert len(counter.read_text().splitlines()) == 4
            assert request('/api/cancel', {'job_id': result['job_id']})[0] == 409
            assert request('/api/transcribe', {**PAYLOAD, 'mode': 'youtube'})[0] == 202
            failed = wait_state('failed')
            assert 'text' not in failed
            assert len(list(cache.glob('*.json'))) == 2
            assert request('/api/transcribe', {**PAYLOAD, 'mode': 'auto'})[0] == 202
            wait_state('done')
            assert request('/api/transcribe', {**PAYLOAD, 'language': 'en'})[0] == 202
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                running = wait_state('running')
                if running['percent'] == 37:
                    break
                time.sleep(0.05)
            else:
                raise AssertionError('Cancellation fixture never entered Whisper')
            child_pid = int((Path(root) / 'child.pid').read_text())
            workspace = Path((Path(root) / 'workspace.path').read_text())
            assert workspace.is_dir()
            assert request('/api/cancel', {'job_id': running['job_id'] - 1})[0] == 409
            assert request('/api/cancel', {'job_id': running['job_id']}, {'Origin': 'http://evil.test'})[0] == 403
            assert request('/api/cancel', {'job_id': running['job_id']})[0] == 202
            cancelled = wait_state('cancelled')
            assert 'text' not in cancelled
            assert len(list(cache.glob('*.json'))) == 3
            assert not workspace.exists(), 'Private job directory leaked'
            # The runner may not reap an orphan immediately; a zombie is not
            # executing. Reject a live descendant after group cancellation.
            deadline = time.monotonic() + 3
            while time.monotonic() < deadline:
                try:
                    state = Path(f'/proc/{child_pid}/stat').read_text().rsplit(')', 1)[1].split()[0]
                except FileNotFoundError:
                    break
                if state == 'Z':
                    break
                time.sleep(0.05)
            else:
                raise AssertionError('Cancellation left a live descendant')
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            assert wait_state('done')['cache_state'] == 'hit'

            cases = [
                (FACEBOOK, 'Facebook Reels', [
                    FACEBOOK + '/', FACEBOOK + '?', FACEBOOK + '#',
                    FACEBOOK.replace('www.facebook.com', 'm.facebook.com'),
                    FACEBOOK.replace('www.facebook.com', 'www.facebook.com:443'),
                    FACEBOOK.replace('/reel/', '/watch/'),
                    'https://fb.watch/2293031198220525',
                    'https://www.facebook.com/reel/%31',
                    'https://www.facebook.com/other/../reel/1',
                ]),
                (INSTAGRAM, 'Instagram Reels', [
                    INSTAGRAM.rstrip('/'),
                    INSTAGRAM + '?', INSTAGRAM + '#',
                    INSTAGRAM + '?igsh=x',
                    INSTAGRAM.replace('/reels/', '/reel/'),
                    INSTAGRAM.replace('/reels/', '/p/'),
                    INSTAGRAM.replace('www.instagram.com', 'instagram.com'),
                    INSTAGRAM.replace('www.instagram.com', 'www.instagram.com:443'),
                    INSTAGRAM.replace('www.instagram.com', 'www.instagram.com.evil.test'),
                    INSTAGRAM.replace('DaxwLfnMZEU', '%44axwLfnMZEU'),
                    INSTAGRAM.replace('/reels/', '/other/../reels/'),
                ]),
            ]
            for platform_url, platform_label, invalid_urls in cases:
                # Platform input allowlist is enforced before job/cache admission.
                media = {**PAYLOAD, 'url': platform_url}
                before = len(counter.read_text().splitlines())
                previous = json.loads(request('/api/status')[1])
                for url in invalid_urls:
                    assert request('/api/transcribe', {**media, 'url': url})[0] == 400, url
                # Seed a structurally valid legacy captions-mode record. Rejection
                # must happen even if that cache key can produce a HIT.
                forbidden_key = legacy_key(cli, model, platform_url, 'fr', 'youtube')
                forbidden = cache / (forbidden_key + '.json')
                forbidden.write_text(json.dumps({'key': forbidden_key, 'text': 'MUST NOT BE REUSED',
                                                 'original_ms': 1, 'created_unix': 1}))
                forbidden.chmod(0o600)
                for refresh in (False, True):
                    code, error, _ = request('/api/transcribe', {**media, 'mode': 'youtube', 'refresh': refresh})
                    assert code == 400 and b'YouTube' in error
                    assert json.loads(request('/api/status')[1]) == previous
                    assert len(counter.read_text().splitlines()) == before
                forbidden.unlink()

                assert request('/api/transcribe', media)[0] == 202
                media_result = wait_state('done')
                assert media_result['cache_state'] == 'miss' and media_result['cache_saved'] is True
                assert media_result['text'] == result['text']
                media_entry = cache / (legacy_key(cli, model, platform_url, 'fr', 'whisper') + '.json')
                assert media_entry.is_file()
                assert request('/api/transcribe', media)[0] == 202
                hit = wait_state('done')
                assert hit['cache_state'] == 'hit' and hit['text'] == media_result['text']
                assert len(counter.read_text().splitlines()) == before + 1
                server.send_signal(signal.SIGINT)
                server.wait(timeout=5)
                server = start_server(launch)
                deadline = time.monotonic() + 10
                while True:
                    assert server.poll() is None
                    try:
                        if request('/')[0] == 200:
                            break
                    except urllib.error.URLError:
                        pass
                    assert time.monotonic() < deadline
                    time.sleep(0.1)
                assert request('/api/transcribe', media)[0] == 202
                assert wait_state('done')['cache_state'] == 'hit'
                assert len(counter.read_text().splitlines()) == before + 1
                assert request('/api/transcribe', {**media, 'refresh': True})[0] == 202
                assert wait_state('done')['cache_state'] == 'bypass'
                assert len(counter.read_text().splitlines()) == before + 2
                assert request('/api/transcribe', {**media, 'mode': 'auto'})[0] == 202
                auto = wait_state('done')
                assert auto['cache_state'] == 'miss' and auto['cache_saved'] is True
                assert auto['captions_possible'] is False
                assert request('/api/transcribe', {**media, 'mode': 'auto'})[0] == 202
                assert wait_state('done')['cache_state'] == 'hit'
                assert len(counter.read_text().splitlines()) == before + 3
                observed = [json.loads(line) for line in (Path(root) / 'argv.jsonl').read_text().splitlines()][before:]
                assert len(observed) == 3
                for argv, mode in zip(observed, ('whisper', 'whisper', 'auto')):
                    assert argv[:2] == ['transcribe', platform_url]
                    assert argv[argv.index('--transcript-source') + 1] == mode
                    assert argv[argv.index('--language') + 1] == 'fr'

                # Neither a CLI error nor cancellation publishes a platform entry.
                records = set(cache.glob('*.json'))
                fail = Path(root) / 'fail'
                fail.touch()
                media_en = {**media, 'language': 'en'}
                assert request('/api/transcribe', media_en)[0] == 202
                failed = wait_state('failed')
                assert 'text' not in failed and set(cache.glob('*.json')) == records
                fail.unlink()
                assert request('/api/transcribe', media_en)[0] == 202
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    running = wait_state('running')
                    if running['percent'] == 37:
                        break
                    time.sleep(0.05)
                else:
                    raise AssertionError('Platform cancellation fixture did not start')
                assert running['cache_state'] == 'miss'
                workspace = Path((Path(root) / 'workspace.path').read_text())
                assert request('/api/cancel', {'job_id': running['job_id']})[0] == 202
                assert 'text' not in wait_state('cancelled')
                assert set(cache.glob('*.json')) == records and not workspace.exists()
                assert len(counter.read_text().splitlines()) == before + 5
                assert request('/api/transcribe', media)[0] == 202
                assert wait_state('done')['cache_state'] == 'hit'
                assert len(counter.read_text().splitlines()) == before + 5
                code, html, headers = request('/')
                assert code == 200 and platform_label.encode() in html and b'mode-help' in html
                assert 'Access-Control-Allow-Origin' not in headers
                assert request('/api/transcribe', media, {'Origin': 'http://evil.test'})[0] == 403
            print('WEB-P0.2 + Facebook + Instagram HTTP/cache/argv (injected CLI): PASS')

            # Enable diarization only through trusted server settings.
            server.send_signal(signal.SIGINT)
            server.wait(timeout=5)
            server = start_server(launch + ['--diarization-device', 'cuda:0', '--nemo-bin', str(cli)])
            assert wait_state('idle')['diarization_available'] is True
            records = {p.name: p.read_bytes() for p in cache.glob('*.json')}
            before = len(counter.read_text().splitlines())
            for payload, expected in [
                ({**PAYLOAD, 'diarization': 'invalid'}, 422),
                ({**PAYLOAD, 'diarization': 'simple', 'diarization_device': 'cpu'}, 422),
                ({**PAYLOAD, 'diarization': 'simple', 'nemo_bin': '/bin/false'}, 422),
                ({**PAYLOAD, 'diarization': 'simple', 'mode': 'youtube'}, 400),
            ]:
                assert request('/api/transcribe', payload)[0] == expected
            assert wait_state('idle')['job_id'] == 0
            assert len(counter.read_text().splitlines()) == before
            for mode in ('simple', 'adaptive', 'adaptive'):
                # A compatible historical TXT cache entry exists; it must not be used.
                assert request('/api/transcribe', {**PAYLOAD, 'diarization': mode, 'mode': 'auto'})[0] == 202
                dialogue = wait_state('done')
                assert dialogue['diarization'] == mode and dialogue['mode'] == 'whisper'
                assert not dialogue['captions_possible']
                assert dialogue['cache_state'] == 'unavailable' and dialogue['cache_saved'] is False
                assert dialogue['text'] == '# Dialogue acoustique\n\n**speaker_1** Test\n'
                assert [v['stage'] for v in dialogue['history']] == ['preparation', 'acquisition', 'normalization', 'whisper', 'diarization']
                assert dialogue['stage'] == 'export'
                assert {p.name: p.read_bytes() for p in cache.glob('*.json')} == records
            assert len(counter.read_text().splitlines()) == before + 3
            fail = Path(root) / 'diarization-fail'
            fail.touch()
            assert request('/api/transcribe', {**PAYLOAD, 'diarization': 'simple'})[0] == 202
            failed = wait_state('failed')
            assert failed['stage'] == 'diarization' and 'text' not in failed
            fail.unlink()
            marker = Path(root) / 'diarization-cancel'
            marker.touch()
            assert request('/api/transcribe', {**PAYLOAD, 'diarization': 'adaptive'})[0] == 202
            deadline = time.monotonic() + 8
            workspace_file = Path(root) / 'diar-workspace.path'
            pid_file = Path(root) / 'diar-child.pid'
            while time.monotonic() < deadline:
                running = wait_state('running')
                if running['stage'] == 'diarization' and workspace_file.is_file() and pid_file.is_file():
                    break
                time.sleep(0.05)
            else:
                raise AssertionError('No diarization cancellation fixture')
            assert running['percent'] is None
            workspace = Path(workspace_file.read_text())
            pid = int(pid_file.read_text())
            assert request('/api/cancel', {'job_id': running['job_id']})[0] == 202
            assert 'text' not in wait_state('cancelled')
            assert not workspace.exists()
            marker.unlink()
            deadline = time.monotonic() + 3
            while time.monotonic() < deadline:
                try:
                    state = Path(f'/proc/{pid}/stat').read_text().rsplit(')', 1)[1].split()[0]
                except FileNotFoundError:
                    break
                if state == 'Z':
                    break
                time.sleep(0.05)
            else:
                raise AssertionError('Diarization cancellation left a live descendant')
            assert {p.name: p.read_bytes() for p in cache.glob('*.json')} == records
            assert len(counter.read_text().splitlines()) == before + 5
            assert request('/api/transcribe', PAYLOAD)[0] == 202
            assert wait_state('done')['cache_state'] == 'hit'
            assert len(counter.read_text().splitlines()) == before + 5
            print('DIAR-P054A HTTP/cache isolation/stages/cancellation: PASS')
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
