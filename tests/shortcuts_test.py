#!/usr/bin/env python3
"""ScreenCraft 0.4.0 acceptance tests (TDD RED on 0.3.2).
Real X11/XTest input, isolated Xvfb, temporary HOME/config/runtime.
No host shortcut changes, desktop service installation or external Python packages.
Run: python3 tests/shortcuts_test.py [path/to/screencraft] [-v]
"""
import binascii
import ctypes as C
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import zlib
from x11_fixture import xvfb, env_for, bind, Desk, P, U, I, UI

BIN = Path(sys.argv.pop(1) if len(sys.argv) > 1 and not sys.argv[1].startswith('-')
           else 'target/release/screencraft').resolve()
KEY = {'F9': 0xffc6, 'F10': 0xffc7, 'F11': 0xffc8, 'F12': 0xffc9,
       'F8': 0xffc5, 'F7': 0xffc4, 'Print': 0xff61, 'Caps': 0xffe5,
       'Num': 0xff7f, 'a': 0x61, 'Ctrl': 0xffe3, 'Shift': 0xffe1}
CTRL_SHIFT = 4 | 1


def png_size(p):
    data = p.read_bytes()
    assert data[:8] == b'\x89PNG\r\n\x1a\n', p
    off, idat, hdr, end = 8, [], None, False
    while off < len(data):
        n, kind = struct.unpack_from('>I4s', data, off)
        chunk = data[off+8:off+8+n]
        crc, = struct.unpack_from('>I', data, off+8+n)
        assert crc == binascii.crc32(kind + chunk) & 0xffffffff, p
        off += 12+n
        if kind == b'IHDR':
            hdr = struct.unpack('>IIBBBBB', chunk)
        elif kind == b'IDAT':
            idat.append(chunk)
        elif kind == b'IEND':
            assert n == 0 and off == len(data)
            end = True
    assert hdr and end and idat and hdr[2:] == (8, 2, 0, 0, 0), p
    w, h = hdr[:2]
    assert len(zlib.decompress(b''.join(idat))) == (w*3+1)*h, p
    return w, h


class Shortcuts(unittest.TestCase):
    def setUp(self):
        td = self.enterContext(tempfile.TemporaryDirectory(prefix='sc-hotkeys-'))
        self.base = Path(td)
        self.home = self.base/'home'; self.home.mkdir()
        self.runtime = self.base/'runtime'; self.runtime.mkdir(mode=0o700)
        self.cfg = self.base/'config/screencraft/config.ini'
        self.cfg.parent.mkdir(parents=True)
        self.shots = self.base/'shots'
        self.display, self.fixture = self.enterContext(xvfb(640, 480))
        self.x = Desk(self.fixture)
        self.x.background(0x224466)
        self.env = env_for(self.display, self.cfg.parent.parent)
        self.env.update(HOME=str(self.home), XDG_RUNTIME_DIR=str(self.runtime),
                        XDG_DATA_HOME=str(self.base/'data'),
                        DBUS_SESSION_BUS_ADDRESS='unix:path='+str(self.base/'no-bus'))
        self.write_config()
        self.procs = []
        self.addCleanup(self.cleanup_processes)

    def write_config(self, extra=''):
        self.cfg.write_text(f'directory={self.shots}\nsound=false\ncursor=false\ncrop=10,20,80,60\n'+extra)

    def cleanup_processes(self):
        for p in self.procs:
            if p.poll() is None:
                p.terminate()
                try: p.communicate(timeout=3)
                except subprocess.TimeoutExpired:
                    p.kill(); p.communicate(timeout=3)
            else: p.communicate()

    def cli(self, *args, env=None):
        return subprocess.run([str(BIN), *args], env=env or self.env,
                              capture_output=True, timeout=8)

    def start(self, *args):
        log = self.base/f'listener-{len(self.procs)}.stderr'
        with log.open('wb') as err:
            p = subprocess.Popen([str(BIN), '--listen', *args], env=self.env,
                                 stdout=subprocess.PIPE, stderr=err,
                                 start_new_session=True)
        self.procs.append(p)
        # Do not probe by grabbing keys while the listener is still registering.
        # Contract: emit this readiness marker only after all grabs succeeded.
        deadline = time.monotonic()+3
        while time.monotonic() < deadline:
            if p.poll() is not None:
                self.fail(f'listener exited at startup: {log.read_text()!r}')
            if b'screencraft: ready' in log.read_bytes().lower().splitlines():
                return p
            time.sleep(.025)
        self.fail(f'listener readiness timeout: {log.read_text()!r}')

    def keycode(self, name):
        n = self.x.kc(self.x.d, KEY[name]); self.assertNotEqual(n, 0, name)
        return n

    def event(self, name, down):
        self.x.keyev(self.x.d, self.keycode(name), int(down), 0)
        self.fixture.flush()

    def key(self, name, mods=('Ctrl','Shift'), hold=0):
        for m in mods: self.event(m, True)
        try:
            self.event(name, True)
            try:
                if hold: time.sleep(hold)
            finally: self.event(name, False)
        finally:
            for m in reversed(mods): self.event(m, False)
        self.x.sync()

    def grab(self, name, mask=CTRL_SHIFT):
        # XGrabKey errors are asynchronous. Capture them after XSync; restore handler.
        errors = []
        callback = C.CFUNCTYPE(I, P, P)(lambda _d, _e: errors.append(True) or 0)
        setter = bind(self.x.x, 'XSetErrorHandler', P, P)
        old = setter(C.cast(callback, P))
        try:
            bind(self.x.x, 'XGrabKey', I, P, I, UI, U, I, I, I)(
                self.x.d, self.keycode(name), mask, self.fixture.root, 0, 1, 1)
            self.fixture.flush()
        finally: setter(old)
        return not errors

    def ungrab(self, name, mask=CTRL_SHIFT):
        bind(self.x.x, 'XUngrabKey', I, P, I, UI, U)(
            self.x.d, self.keycode(name), mask, self.fixture.root)
        self.fixture.flush()

    def grab_busy(self, name, mask=CTRL_SHIFT):
        if self.grab(name, mask):
            self.ungrab(name, mask)
            return False
        return True

    def files(self): return set(self.shots.glob('*.png'))

    def until(self, pred, message, timeout=5):
        end = time.monotonic()+timeout
        while time.monotonic() < end:
            val = pred()
            if val: return val
            time.sleep(.025)
        self.fail(message)

    def capture(self, name, expected, hold=0):
        before = self.files()
        self.key(name, hold=hold)
        new = self.until(lambda: self.files()-before, 'no PNG from hotkey '+name)
        self.assertEqual(len(new), 1)
        p = next(iter(new)); self.assertEqual(png_size(p), expected)
        return p

    def test_00_fixture_real_key_and_conflict(self):
        # Independent check that XTest really delivers a key to a grabbed client.
        self.assertTrue(self.grab('F9'))
        other = bind(self.x.x, 'XOpenDisplay', P, C.c_char_p)(self.display.encode())
        self.assertTrue(other)
        errors = []
        callback = C.CFUNCTYPE(I,P,P)(lambda _d,_e: errors.append(True) or 0)
        setter = bind(self.x.x,'XSetErrorHandler',P,P)
        old = setter(C.cast(callback,P))
        try:
            bind(self.x.x,'XGrabKey',I,P,I,UI,U,I,I,I)(other,self.keycode('F9'),CTRL_SHIFT,self.fixture.root,0,1,1)
            bind(self.x.x,'XSync',I,P,I)(other,0)
            self.assertTrue(errors, 'second client did not encounter a grab conflict')
        finally:
            setter(old); bind(self.x.x,'XCloseDisplay',I,P)(other)
        self.key('F9')
        self.assertGreaterEqual(bind(self.x.x,'XPending',I,P)(self.x.d),1)
        self.ungrab('F9')
        self.assertFalse(self.files())

    def test_01_existing_one_shot(self):
        p = self.cli('--silent'); self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(png_size(Path(os.fsdecode(p.stdout.strip()))), (80,60))
        self.assertFalse(self.grab_busy('F9'))

    def test_02_help(self):
        p = self.cli('--help'); self.assertEqual(p.returncode, 0)
        for opt in (b'--listen', b'--daemon', b'--stop'):
            self.assertIn(opt, p.stdout)

    def test_03_default_capture_full_and_no_startup_capture(self):
        self.start(); self.assertFalse(self.files())
        p = self.capture('F9', (80,60)); original = p.read_bytes()
        self.capture('F10', (640,480)); self.assertEqual(p.read_bytes(), original)
        self.assertEqual(len(self.files()), 2)

    def test_04_unrelated_keys_and_print_screen(self):
        # Simulate the desktop owning bare Print and Ctrl+Shift+Print before launch.
        self.assertTrue(self.grab('Print', 0)); self.assertTrue(self.grab('Print'))
        self.start(); self.key('a', ()); self.key('F9', ()); self.key('Print', ()); self.key('Print')
        time.sleep(.3); self.assertFalse(self.files())
        # The fixture still owns the original system grabs and receives events.
        pending = bind(self.x.x, 'XPending', I, P)
        self.assertGreaterEqual(pending(self.x.d), 2)
        self.capture('F9', (80,60))

    def test_05_configurable_shortcuts_and_config_preserved(self):
        self.write_config('[shortcuts]\ncapture=Ctrl+Shift+F8\nfull=Ctrl+Shift+F7\n')
        original = self.cfg.read_bytes(); self.start()
        self.key('F9'); time.sleep(.3); self.assertFalse(self.files())
        self.capture('F8', (80,60)); self.capture('F7', (640,480))
        self.assertEqual(self.cfg.read_bytes(), original)

    def test_06_repeat_and_lock_modifiers(self):
        self.start()
        self.capture('F9', (80,60), hold=1.5)
        time.sleep(.3); self.assertEqual(len(self.files()), 1, 'held key repeated capture')
        for lock in ('Caps','Num'):
            self.key(lock, ())
            try: self.capture('F9', (80,60))
            finally: self.key(lock, ())
        self.assertEqual(len(self.files()), 3)

    def test_07_crop_and_window_actions(self):
        self.x.window('Fixture', 50,40,200,150,0x112233)
        self.start(); before = self.x.children()
        self.key('F11')
        self.until(lambda: self.x.children()!=before, 'crop overlay missing')
        self.x.drag(100,100,199,179); self.x.key('ret')
        self.until(lambda: 'crop=100,100,100,80' in self.cfg.read_text(), 'crop not saved')
        self.until(lambda: self.x.children()==before, 'crop overlay not closed')
        self.assertFalse(self.files()); self.capture('F9', (100,80))
        self.key('F12'); self.until(lambda: self.x.children()!=before, 'window overlay missing')
        self.x.click(75,75)
        self.until(lambda: len(self.files())==2, 'window shot missing')
        self.assertIn((200,150), [png_size(p) for p in self.files()])
        self.until(lambda: self.x.children()==before, 'window overlay not closed')
        self.key('F11'); self.until(lambda: self.x.children()!=before, 'second crop overlay missing')
        self.x.key('esc'); self.until(lambda: self.x.children()==before, 'cancel did not close overlay')
        self.assertIn('crop=100,100,100,80', self.cfg.read_text()); self.assertEqual(len(self.files()),2)
        self.capture('F9', (100,80))

    def test_08_collision_no_steal_no_partial_grabs(self):
        self.assertTrue(self.grab('F10'))
        p = self.cli('--listen'); self.assertNotEqual(p.returncode, 0)
        self.assertRegex(p.stderr.decode().lower(), r'collision|already|grab|in use|conflict|badaccess')
        self.assertFalse(self.grab_busy('F9')); self.assertFalse(self.grab_busy('F11'))
        self.assertFalse(self.files()); self.ungrab('F10'); self.start()

    def test_09_sigint_sigterm_release_grabs_and_restart(self):
        for sig in (signal.SIGINT, signal.SIGTERM):
            p = self.start(); p.send_signal(sig); p.communicate(timeout=5)
            self.assertEqual(p.returncode, 0, f'not a clean shutdown for {sig}')
            self.assertFalse(self.grab_busy('F9'))
            self.key('F9'); time.sleep(.2); self.assertFalse(self.files())
        self.start(); self.capture('F9', (80,60))

    def test_10_single_listener_and_no_implicit_capture(self):
        p = self.start(); second = self.cli('--listen')
        self.assertNotEqual(second.returncode,0)
        self.assertRegex(second.stderr.decode().lower(), r'already|instance|running|lock|grab|conflict')
        self.assertIsNone(p.poll()); self.assertFalse(self.files()); self.capture('F9',(80,60))
        shot = self.cli('--silent'); self.assertEqual(shot.returncode,0,shot.stderr)
        self.assertEqual(len(self.files()),2)

    def test_11_daemon_start_stop(self):
        try:
            p = self.cli('--daemon'); self.assertEqual(p.returncode,0,p.stderr)
            self.assertTrue(self.grab_busy('F9'), 'daemon returned before registering')
            self.assertFalse(self.files()); self.capture('F9',(80,60))
            p = self.cli('--stop'); self.assertEqual(p.returncode,0,p.stderr)
            self.until(lambda: not self.grab_busy('F9'), 'daemon did not release keys')
            self.key('F9'); time.sleep(.3); self.assertEqual(len(self.files()),1)
        finally:
            self.cli('--stop')

    def test_12_unsupported_wayland_no_xwayland_fallback(self):
        e = dict(self.env, XDG_SESSION_TYPE='wayland', WAYLAND_DISPLAY='sc-no-compositor')
        p = self.cli('--listen', env=e); self.assertNotEqual(p.returncode,0)
        self.assertRegex(p.stderr.decode().lower(), r'wayland|portal|global shortcut')
        self.assertFalse(self.grab_busy('F9')); self.assertFalse(self.files())

    def test_13_invalid_shortcut_config_and_conflicting_actions(self):
        for extra in ('[shortcuts]\ncapture=Ctrl+Shift+F9\nfull=Ctrl+Shift+F9\n',
                      '[shortcuts]\ncapture=Ctrl+Shift+NotARealKey\n'):
            with self.subTest(extra=extra):
                self.write_config(extra); p = self.cli('--listen')
                self.assertNotEqual(p.returncode,0)
                self.assertRegex(p.stderr.decode().lower(),r'shortcut|hotkey|key|config|duplicate')
                self.assertFalse(self.grab_busy('F9')); self.assertFalse(self.files())
        self.write_config()
        for args in (('--listen','--daemon'),('--listen','--window'),('--stop','--full')):
            with self.subTest(args=args):
                p=self.cli(*args); self.assertNotEqual(p.returncode,0)
                self.assertNotIn(b'unknown argument',p.stderr.lower())
                self.assertFalse(self.files())

    def test_14_one_shot_with_new_config(self):
        self.write_config('[shortcuts]\ncapture=Ctrl+Shift+F8\n')
        original=self.cfg.read_bytes(); p=self.cli('--silent')
        self.assertEqual(p.returncode,0,p.stderr)
        self.assertEqual(png_size(Path(os.fsdecode(p.stdout.strip()))),(80,60))
        self.assertEqual(self.cfg.read_bytes(),original)
        self.assertFalse(self.grab_busy('F8'))

    def test_15_idle_cpu_no_busy_loop(self):
        p=self.start()
        def cpu_seconds():
            # /proc stat after final ')' — robust against spaces in process name.
            f=Path(f'/proc/{p.pid}/stat').read_text().rsplit(')',1)[1].split()
            return (int(f[11])+int(f[12]))/os.sysconf('SC_CLK_TCK')
        time.sleep(.2)
        t=time.monotonic(); initial=cpu_seconds(); time.sleep(2)
        cpu=cpu_seconds()-initial; elapsed=time.monotonic()-t
        self.assertLess(cpu/elapsed,.05,f'idle CPU: {cpu/elapsed:.2%}')
        self.assertFalse(self.files())


if __name__ == '__main__':
    unittest.main(verbosity=2)
