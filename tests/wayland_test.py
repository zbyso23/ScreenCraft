#!/usr/bin/env python3
"""Wayland backend end-to-end: real libdbus client against a mock Screenshot portal and Mutter
DisplayConfig on a private dbus-daemon (no service activation). Python stdlib only."""
import atexit
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from x11_fixture import xvfb, Desk

ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release').resolve()
BIN, MCP = ROOT / 'screencraft', ROOT / 'screencraft-mcp'
HERE = Path(__file__).resolve().parent
PASS = 0

def passed(name):
    global PASS
    PASS += 1
    print('PASS', name, flush=True)

def png(file):
    b = Path(file).read_bytes(); assert b[:8] == b'\x89PNG\r\n\x1a\n'
    off, idat, hdr = 8, [], None
    while off < len(b):
        n, = struct.unpack_from('>I', b, off); t = b[off+4:off+8]; d = b[off+8:off+8+n]; off += 12 + n
        if t == b'IHDR': hdr = struct.unpack('>IIBBBBB', d)
        elif t == b'IDAT': idat.append(d)
    w, h = hdr[:2]; raw = zlib.decompress(b''.join(idat)); stride = w*3 + 1; rows = []
    for y in range(h):
        r = bytearray(raw[y*stride+1:(y+1)*stride])
        if raw[y*stride] == 1:
            for i in range(3, len(r)): r[i] = (r[i] + r[i-3]) & 255
        rows.append(r)
    return w, h, rows

def px(im, x, y): return tuple(im[2][y][x*3:x*3+3])
RED, GREEN, BLUE, BLACK = (200, 30, 30), (30, 200, 60), (0, 0, 255), (0, 0, 0)

with tempfile.TemporaryDirectory(prefix='screencraft-wayland-') as td:
    d = Path(td); mock = d / 'mock'; mock.mkdir(); home = d / 'home'; home.mkdir(); cfg = d / 'cfg'
    conf = d / 'bus.conf'
    conf.write_text(f'''<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-BUS Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path={d}/bus</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>''')
    daemon = subprocess.Popen(['dbus-daemon', f'--config-file={conf}', '--nofork', '--print-address=1'],
                              stdout=subprocess.PIPE, text=True)
    atexit.register(daemon.kill)  # never leave the bus behind when an assert fails
    address = daemon.stdout.readline().strip(); assert address.startswith('unix:'), address
    env = {k: v for k, v in os.environ.items() if k not in ('DISPLAY', 'SCREENCRAFT_BENCH')}
    env.update(DBUS_SESSION_BUS_ADDRESS=address, XDG_SESSION_TYPE='wayland', WAYLAND_DISPLAY='wayland-0',
               HOME=str(home), XDG_CONFIG_HOME=str(cfg), MOCK_DIR=str(mock), XDG_RUNTIME_DIR=str(d / 'run'),
               TMPDIR=str(d / 'tmp'), XDG_CACHE_HOME=str(d / 'cache'))
    ctl = lambda **kw: (mock / 'control.json').write_text(json.dumps(kw))
    ctl()
    m = subprocess.Popen([sys.executable, str(HERE / 'portal_mock.py')], env=env, stdout=subprocess.PIPE, text=True)
    try:
        assert m.stdout.readline().strip() == 'mock ready'
        def calls():
            f = mock / 'calls.jsonl'
            out = [json.loads(l) for l in f.read_text().splitlines()] if f.exists() else []
            f.unlink(missing_ok=True); return out
        def run(*args, ok=True):
            p = subprocess.run([str(BIN), *map(str, args)], env=env, capture_output=True, timeout=30)
            assert (p.returncode == 0) == ok, (args, p.returncode, p.stdout, p.stderr)
            return p.stdout.decode().strip(), p.stderr.decode()
        out = d / 'out'

        # Primary monitor on a mixed-DPI layout (2560x1440 @2 next to 1024x768 @1).
        ctl(layout='hidpi'); calls()
        path, err = run('--silent', '--dir', out)
        im = png(path)
        assert im[:2] == (2560, 1440), im[:2]
        assert px(im, 0, 0) == BLUE and px(im, 19, 19) == BLUE and px(im, 20, 20) == GREEN
        assert px(im, 2559, 1439) == GREEN
        c = calls()
        assert [x['call'] for x in c] == ['Register', 'GetCurrentState', 'Screenshot'], c
        assert c[0]['app_id'] == 'io.github.zbyso23.ScreenCraft'
        assert c[2]['interactive'] is False and c[2]['modal'] is False and c[2]['parent'] == ''
        assert not Path(c[2]['file']).exists(), 'portal file left behind'
        passed('portal screenshot → primary monitor of a HiDPI layout at full resolution; portal file removed')

        # Saved crop in layout coordinates, spanning both monitors.
        (cfg / 'screencraft').mkdir(parents=True); (cfg / 'screencraft/config.ini').write_text('crop=1000,100,48,50\n')
        im = png(run('--silent', '--dir', out)[0])
        assert im[:2] == (96, 100), im[:2]          # (1000..1048)x(100..150) layout → 2x pixels
        assert px(im, 0, 0) == RED and px(im, 47, 50) == RED and px(im, 48, 50) == GREEN and px(im, 95, 99) == GREEN
        im = png(run('--silent', '--dir', out, '--crop', '2200,700,500,500')[0])
        assert im[:2] == (208, 136) and px(im, 0, 0) == GREEN and px(im, 0, 135) == BLACK
        im = png(run('--silent', '--dir', out, '--full')[0]); assert im[:2] == (2560, 1440)
        run('--silent', '--dir', out, '--crop', '5000,5000,10,10', ok=False)
        passed('saved crop and --crop in layout coordinates (scaled, clipped), --full')

        _, err = run('--silent', '--dir', out, '--cursor'); assert 'cursor is not available' in err
        _, err = run('--set-crop', ok=False); assert 'needs Xwayland' in err, err
        passed('--cursor warns; --set-crop without Xwayland refused')

        # --set-crop: the portal's frozen desktop in a fullscreen Xwayland window (Xvfb stands in).
        # Xwayland's root is in layout pixels (scale 1) or, with native scaling, physical (scale 2).
        saved = (cfg / 'screencraft/config.ini').read_text()
        for k in (1, 2):
            with xvfb(2304 * k, 768 * k) as (display, fixture):
                e, x, S = dict(env, DISPLAY=display), Desk(fixture), (lambda v: v * k)
                def overlay():
                    p = subprocess.Popen([str(BIN), '--set-crop'], env=e, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    time.sleep(1.0); assert p.poll() is None, p.communicate(); return p
                (cfg / 'screencraft/config.ini').write_text(''); ctl(layout='hidpi'); calls(); p = overlay()
                assert x.pixel(S(500), S(300)) == (100, 15, 15)      # left monitor, dimmed red
                assert x.pixel(S(1026), S(3)) == (0, 0, 127)         # marker at the primary's top-left
                x.drag(S(100), S(100), S(300) - 1, S(200) - 1); x.key('ret')
                so, err = p.communicate(timeout=10); assert p.returncode == 0, (so, err)
                assert so.decode().strip() == 'crop=100,100,200,100', (k, so)
                assert 'crop=100,100,200,100' in (cfg / 'screencraft/config.ini').read_text()
                assert [c['call'] for c in calls()] == ['Register', 'GetCurrentState', 'Screenshot']
                p = overlay()
                assert x.pixel(S(150), S(150)) == (200, 30, 30)      # saved crop preselected, bright
                x.key('esc'); so, err = p.communicate(timeout=10)
                assert p.returncode == 1 and b'cancelled' in err, (p.returncode, err)
                assert 'crop=100,100,200,100' in (cfg / 'screencraft/config.ini').read_text()
                assert x.children() == [], 'overlay window left behind'
        (cfg / 'screencraft/config.ini').write_text(saved)
        passed('--set-crop on Wayland: frozen portal image, layout coordinates at Xwayland scale 1 and 2, Esc')

        # --window: the compositor's interactive picker; the image comes back as is, no Mutter needed.
        calls(); path, _ = run('--window', '--silent', '--dir', out)
        im = png(path); assert im[:2] == (300, 200) and px(im, 150, 100) == (90, 60, 200), (im[:2], px(im, 150, 100))
        c = calls(); assert [x['call'] for x in c] == ['Register', 'Screenshot'] and c[1]['interactive'] is True, c
        assert not Path(c[1]['file']).exists()
        ctl(layout='hidpi', response=1); _, err = run('--window', '--silent', '--dir', out, ok=False); assert 'cancelled' in err
        # A portal file outside temporary locations (desktop keeps its own copy) is left alone.
        pics = home / 'Pictures' / 'Screenshots'; ctl(layout='hidpi', dir=str(pics)); calls()
        run('--window', '--silent', '--dir', out); kept = calls()[1]['file']; assert Path(kept).exists() and Path(kept).parent == pics
        ctl(layout='hidpi')
        passed('--window on Wayland: interactive portal picker, cancel, portal file kept outside temp dirs')

        ctl(layout='hidpi', response=1); before = set(out.iterdir())
        _, err = run('--silent', '--dir', out, ok=False); assert 'denied' in err and set(out.iterdir()) == before
        ctl(layout='hidpi', response=2); _, err = run('--silent', '--dir', out, ok=False); assert 'failed' in err
        passed('portal denial / failure: exit 1, nothing saved')

        (cfg / 'screencraft/config.ini').write_text('')
        ctl(layout='hidpi', mutter=False)
        _, err = run('--silent', '--dir', out, ok=False); assert 'primary monitor' in err and 'crop' in err, err
        im = png(run('--silent', '--dir', out, '--crop', '0,0,100,50')[0]); assert im[:2] == (100, 50) and px(im, 5, 5) == RED
        ctl(layout='single', mutter=True)
        im = png(run('--silent', '--dir', out)[0]); assert im[:2] == (1600, 900) and px(im, 99, 0) == (10, 20, 30)
        passed('without Mutter: crop in image pixels, primary refused; single monitor without primary flag')

        # MCP on Wayland.
        ctl(layout='hidpi')
        p = subprocess.Popen([str(MCP)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        n = 0
        def tool(name, ok=True, **a):
            global n
            n += 1
            p.stdin.write(json.dumps({'jsonrpc': '2.0', 'id': n, 'method': 'tools/call', 'params': {'name': name, 'arguments': a}}) + '\n'); p.stdin.flush()
            r = json.loads(p.stdout.readline())['result']; assert r['isError'] == (not ok), (name, r['content'][0]['text']); return r
        info = tool('get_screen_info')['structuredContent']
        assert info['backend'] == 'wayland-portal' and info['screen'] == {'x': 0, 'y': 0, 'width': 2304, 'height': 768}
        assert {'x': 1024, 'y': 0, 'width': 1280, 'height': 720, 'primary': True} in info['monitors'] and info['max_scale'] == 2
        s = tool('take_screenshot', directory=str(out), sound=False)['structuredContent']
        assert s['source'] == 'primary_monitor' and s['pixels'] == {'width': 2560, 'height': 1440} and png(s['path'])[:2] == (2560, 1440)
        r = tool('take_screenshot', directory=str(out), sound=False, region={'x': 0, 'y': 0, 'width': 10, 'height': 10}, return_image=True)
        assert r['structuredContent']['pixels'] == {'width': 20, 'height': 20} and any(c['type'] == 'image' for c in r['content'])
        tool('set_crop', x=1100, y=10, width=100, height=100)
        s = tool('take_screenshot', directory=str(out), sound=False)['structuredContent']
        assert s['source'] == 'saved_crop' and s['pixels'] == {'width': 200, 'height': 200}
        assert 'Wayland' in tool('list_windows', ok=False)['content'][0]['text']
        tool('screenshot_window', ok=False, id=1)
        p.stdin.close(); assert p.wait(timeout=5) == 0
        passed('MCP on Wayland: screen info from Mutter, primary/region/saved crop, return_image, window tools refused')
    finally:
        m.terminate(); m.wait(timeout=5)
    p = subprocess.run([str(BIN), '--silent', '--dir', str(out), '--crop', '0,0,5,5'], env=env, capture_output=True, timeout=60)
    assert p.returncode == 1 and b'portal unavailable' in p.stderr, p.stderr
    daemon.terminate(); daemon.wait(timeout=5)
    passed('no portal on the bus: clear error')
print(f'Wayland: {PASS} groups PASS')
