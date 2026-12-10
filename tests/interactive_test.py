#!/usr/bin/env python3
"""--set-crop / --window overlays driven by real XTest input, and the MCP server over stdio.
Isolated Xvfb, real windows, independent PNG decoder. Python stdlib only."""
import base64
import ctypes as C
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from x11_fixture import xvfb, env_for, bind

ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release').resolve()
BIN, MCP = ROOT / 'screencraft', ROOT / 'screencraft-mcp'
P, U, I, UI = C.c_void_p, C.c_ulong, C.c_int, C.c_uint
PASS = 0
KEYS = {'esc': 0xff1b, 'ret': 0xff0d, 'left': 0xff51, 'up': 0xff52, 'right': 0xff53,
        'down': 0xff54, 'shift': 0xffe1, 'ctrl': 0xffe3}

def passed(name):
    global PASS
    PASS += 1
    print('PASS', name, flush=True)

def png(file):
    b = Path(file).read_bytes(); assert b[:8] == b'\x89PNG\r\n\x1a\n'
    off, idat, hdr = 8, [], None
    while off < len(b):
        n, = struct.unpack_from('>I', b, off); name = b[off+4:off+8]; data = b[off+8:off+8+n]; off += 12 + n
        if name == b'IHDR': hdr = struct.unpack('>IIBBBBB', data)
        elif name == b'IDAT': idat.append(data)
    w, h = hdr[:2]; raw = zlib.decompress(b''.join(idat)); stride = w*3 + 1; rows = []
    for y in range(h):
        r = bytearray(raw[y*stride+1:(y+1)*stride])
        if raw[y*stride] == 1:
            for i in range(3, len(r)): r[i] = (r[i] + r[i-3]) & 255
        rows.append(r)
    return w, h, rows

def px(im, x, y): return tuple(im[2][y][x*3:x*3+3])

class Desk:
    """Windows and XTest input on the fixture display (a separate client from ScreenCraft)."""
    def __init__(self, desk):
        self.f = desk; x = self.x = desk.x; self.d = desk.d; self.t = C.CDLL('libXtst.so.6')
        self.create = bind(x, 'XCreateSimpleWindow', U, P, U, I, I, UI, UI, UI, U, U)
        self.map = bind(x, 'XMapWindow', I, P, U); self.name = bind(x, 'XStoreName', I, P, U, C.c_char_p)
        self.kc = bind(x, 'XKeysymToKeycode', C.c_ubyte, P, U)
        self.motion = bind(self.t, 'XTestFakeMotionEvent', I, P, I, I, I, U)
        self.button = bind(self.t, 'XTestFakeButtonEvent', I, P, UI, I, U)
        self.keyev = bind(self.t, 'XTestFakeKeyEvent', I, P, UI, I, U)
        self.tree = bind(x, 'XQueryTree', I, P, U, C.POINTER(U), C.POINTER(U), C.POINTER(C.POINTER(U)), C.POINTER(UI))
        self.free = bind(x, 'XFree', I, P)
    def background(self, color):
        bind(self.x, 'XSetWindowBackground', I, P, U, U)(self.d, self.f.root, color)
        bind(self.x, 'XClearWindow', I, P, U)(self.d, self.f.root); self.sync()
    def sync(self, pause=0.04): self.f.flush(); time.sleep(pause)
    def window(self, title, x, y, w, h, color):
        win = self.create(self.d, self.f.root, x, y, w, h, 0, 0, color)
        self.name(self.d, win, title.encode()); self.map(self.d, win); self.sync(0.1); return win
    def children(self):
        r, p, kids, n = U(), U(), C.POINTER(U)(), UI()
        self.tree(self.d, self.f.root, C.byref(r), C.byref(p), C.byref(kids), C.byref(n))
        out = [kids[i] for i in range(n.value)]
        if kids: self.free(C.cast(kids, P))
        return out
    def move(self, x, y): self.motion(self.d, -1, int(x), int(y), 0); self.sync()
    def press(self, b=1): self.button(self.d, b, 1, 0); self.sync()
    def release(self, b=1): self.button(self.d, b, 0, 0); self.sync()
    def drag(self, x0, y0, x1, y1):
        self.move(x0, y0); self.press()
        for i in range(1, 6): self.move(x0 + (x1-x0)*i/5, y0 + (y1-y0)*i/5)
        self.release()
    def click(self, x, y, b=1): self.move(x, y); self.press(b); self.release(b)
    def key(self, name, *mods):
        for m in mods: self.keyev(self.d, self.kc(self.d, KEYS[m]), 1, 0)
        k = self.kc(self.d, KEYS[name]); self.keyev(self.d, k, 1, 0); self.keyev(self.d, k, 0, 0)
        for m in reversed(mods): self.keyev(self.d, self.kc(self.d, KEYS[m]), 0, 0)
        self.sync()

def start(env, *args):
    p = subprocess.Popen([str(BIN), *map(str, args)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    time.sleep(0.8)  # overlay mapped and input grabbed
    assert p.poll() is None, p.communicate()
    return p

def finish(p, ok=True):
    out, err = p.communicate(timeout=10)
    assert (p.returncode == 0) == ok, (p.returncode, out, err)
    return out.decode().strip(), err.decode()

def run(env, *args, ok=True):
    p = subprocess.run([str(BIN), *map(str, args)], env=env, capture_output=True, timeout=10)
    assert (p.returncode == 0) == ok, (args, p.returncode, p.stdout, p.stderr)
    return p.stdout.decode().strip()

def config(cfg): return (cfg / 'screencraft/config.ini').read_text()

class Mcp:
    def __init__(self, env):
        self.p = subprocess.Popen([str(MCP)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True); self.n = 0
    def send(self, method, params=None, notify=False):
        m = {'jsonrpc': '2.0', 'method': method}
        if params is not None: m['params'] = params
        if not notify: self.n += 1; m['id'] = self.n
        self.p.stdin.write(json.dumps(m) + '\n'); self.p.stdin.flush()
        if notify: return None
        r = json.loads(self.p.stdout.readline()); assert r['id'] == self.n, r; return r
    def tool(self, name, ok=True, **a):
        r = self.send('tools/call', {'name': name, 'arguments': a})['result']
        assert r['isError'] == (not ok), (name, a, r['content'][0]['text']); return r
    def close(self):
        self.p.stdin.close(); assert self.p.wait(timeout=5) == 0

with tempfile.TemporaryDirectory(prefix='screencraft-interactive-') as td:
    d = Path(td); cfg = d / 'config'; home = d / 'home'; home.mkdir(); shots = d / 'shots'
    with xvfb(1600, 900) as (display, fixture):
        env = env_for(display, cfg); env['HOME'] = str(home)
        x = Desk(fixture)
        x.background(0x204060)  # persistent: the overlay's unmap re-exposes the root
        editor = x.window('Editor', 80, 60, 520, 380, 0xe8e8e8)
        term = x.window('Terminal', 420, 300, 560, 340, 0x202020)
        x.window('Browser', 1000, 120, 500, 600, 0xffd24a)
        before = x.children()

        # --set-crop: drag a new area, move it, nudge with keys, confirm with Enter.
        p = start(env, '--set-crop')
        x.drag(300, 200, 900, 600)          # 601x401 at 300,200
        x.drag(600, 400, 700, 450)          # move +100,+50
        x.key('right', 'shift'); x.key('down', 'ctrl')  # +10 x, +1 height
        x.key('ret')
        out, _ = finish(p)
        assert out == 'crop=410,250,601,402', out
        assert 'crop=410,250,601,402' in config(cfg)
        assert x.children() == before, 'overlay window left behind'
        passed('--set-crop: drag new area, move, keyboard nudge/resize, Enter saves')

        im = png(run(env, '--silent', '--dir', shots))
        assert im[:2] == (601, 402)
        assert px(im, 5, 5) == (0xe8, 0xe8, 0xe8)          # editor at 415,255
        assert px(im, 240, 10) == (0x20, 0x40, 0x60), px(im, 240, 10)  # desktop at 650,260
        assert px(im, 100, 100) == (0x20, 0x20, 0x20)      # terminal at 510,350
        assert px(im, 590, 10) == (0xff, 0xd2, 0x4a)       # browser at 1000,260 (overlay is not dimmed)
        im = png(run(env, '--silent', '--dir', shots, '--full')); assert im[:2] == (1600, 900)
        im = png(run(env, '--silent', '--dir', shots, '--crop', '1550,850,200,200')); assert im[:2] == (50, 50)
        passed('saved crop used by default; --full and one-off --crop (clipped to screen)')

        # Corner resize from the preselected crop, then cancel paths keep the config.
        p = start(env, '--set-crop')
        x.drag(1010, 651, 1110, 701)        # bottom-right handle of 410,250,601,402
        x.key('ret'); out, _ = finish(p)
        assert out == 'crop=410,250,701,452', out
        for cancel in (lambda: x.key('esc'), lambda: x.click(5, 5, 3)):
            p = start(env, '--set-crop'); x.drag(10, 10, 50, 50); cancel()
            _, err = finish(p, ok=False); assert 'cancelled' in err
            assert 'crop=410,250,701,452' in config(cfg)
        assert x.children() == before
        passed('--set-crop: preselected crop, corner resize; Esc and right click cancel without changes')

        # Double-click inside confirms.
        p = start(env, '--set-crop'); x.drag(100, 100, 300, 200)
        x.click(150, 150); x.click(150, 150); out, _ = finish(p)
        assert out == 'crop=100,100,201,101', out
        assert run(env, '--clear-crop') == 'crop=none' and 'crop' not in config(cfg)
        passed('--set-crop: double-click confirms; --clear-crop')

        # --window: hover + click picks the topmost window under the pointer.
        wdir = d / 'win'
        p = start(env, '--window', '--silent', '--dir', wdir)
        x.click(500, 400)                   # Terminal overlaps Editor here
        out, _ = finish(p); im = png(out)
        assert im[:2] == (560, 340) and px(im, 10, 10) == (0x20, 0x20, 0x20), im[:2]
        p = start(env, '--window', '--silent', '--dir', wdir); x.move(1200, 300); x.key('ret')
        im = png(finish(p)[0]); assert im[:2] == (500, 600) and px(im, 1, 1) == (0xff, 0xd2, 0x4a)
        p = start(env, '--window', '--silent', '--dir', wdir); x.key('esc'); finish(p, ok=False)
        assert len(list(wdir.iterdir())) == 2 and x.children() == before
        passed('--window: click/Enter captures the topmost window under the pointer; Esc cancels')

        # --set-dir creates the directory and becomes the default output.
        target = d / 'chosen' / 'deep'
        assert run(env, '--set-dir', target) == str(target) and target.is_dir()
        assert Path(run(env, '--silent')).parent == target
        run(env, '--set-dir', ok=False)
        passed('--set-dir creates the directory and saves it as the default')

        # MCP server (second binary) over stdio.
        m = Mcp(env)
        r = m.send('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 't', 'version': '1'}})
        assert r['result']['protocolVersion'] == '2025-06-18' and r['result']['capabilities']['tools'] is not None
        m.send('notifications/initialized', notify=True)
        names = {t['name'] for t in m.send('tools/list')['result']['tools']}
        assert names == {'take_screenshot', 'list_windows', 'screenshot_window', 'get_screen_info',
                         'set_crop', 'clear_crop', 'set_directory'}, names
        assert m.send('nope')['error']['code'] == -32601
        info = m.tool('get_screen_info')['structuredContent']
        assert info['backend'] == 'x11' and info['screen'] == {'x': 0, 'y': 0, 'width': 1600, 'height': 900} and info['crop'] is None
        wins = m.tool('list_windows')['structuredContent']['windows']
        assert [w['title'] for w in wins] == ['Browser', 'Terminal', 'Editor'], wins
        assert wins[1]['id'] == term and (wins[1]['x'], wins[1]['width']) == (420, 560)
        mdir = str(d / 'mcp')
        s = m.tool('take_screenshot', directory=mdir, sound=False)['structuredContent']
        assert s['source'] == 'primary_monitor' and png(s['path'])[:2] == (1600, 900)
        m.tool('set_crop', x=100, y=50, width=640, height=480)
        assert 'crop=100,50,640,480' in config(cfg)
        s = m.tool('take_screenshot', directory=mdir, sound=False)['structuredContent']
        assert s['source'] == 'saved_crop' and png(s['path'])[:2] == (640, 480)
        r = m.tool('take_screenshot', directory=mdir, sound=False, region={'x': 1500, 'y': 800, 'width': 400, 'height': 400}, return_image=True)
        img = [c for c in r['content'] if c['type'] == 'image'][0]
        assert img['mimeType'] == 'image/png'
        f = d / 'returned.png'; f.write_bytes(base64.b64decode(img['data'])); assert png(f)[:2] == (100, 100)
        # Editor is covered by Terminal: activation (XMapRaised without a WM) brings it on top first.
        s = m.tool('screenshot_window', title='editor', directory=mdir, sound=False)['structuredContent']
        im = png(s['path']); assert im[:2] == (520, 380) and px(im, 450, 300) == (0xe8, 0xe8, 0xe8)
        s = m.tool('screenshot_window', id=hex(term), activate=False, directory=mdir, sound=False)['structuredContent']
        assert png(s['path'])[:2] == (560, 340)
        m.tool('screenshot_window', ok=False, title='no-such-window')
        m.tool('set_crop', ok=False, x=0, y=0, width=0, height=10)
        m.tool('set_directory', ok=False, path='relative')
        m.tool('clear_crop'); assert 'crop' not in config(cfg)
        m.close()
        passed('MCP: initialize, tools/list, screen info, list/screenshot windows, crop, region, image content, errors')

        e = env.copy(); e['XDG_SESSION_TYPE'] = 'wayland'
        _, err = finish(subprocess.Popen([str(BIN), '--set-crop'], env=e, stdout=subprocess.PIPE, stderr=subprocess.PIPE), ok=False)
        assert 'Wayland' in err
        e['DBUS_SESSION_BUS_ADDRESS'] = 'unix:path=/nonexistent'
        m = Mcp(e); m.send('initialize', {'protocolVersion': '2025-06-18'})
        assert 'Wayland' in m.tool('list_windows', ok=False)['content'][0]['text']
        assert 'D-Bus' in m.tool('take_screenshot', ok=False)['content'][0]['text']; m.close()
        passed('Wayland session: overlays and window tools refused, capture goes to the portal (never X11)')
print(f'Interactive + MCP: {PASS} groups PASS')
