"""Local, isolated Xvfb fixture. Python stdlib only; no application dependency."""
import ctypes as C
import os
import select
import subprocess
import time
from contextlib import contextmanager

P, U, I, UI = C.c_void_p, C.c_ulong, C.c_int, C.c_uint

def bind(lib, name, ret, *args):
    f = getattr(lib, name)
    f.restype, f.argtypes = ret, args
    return f

class Monitor(C.Structure):
    _fields_ = [('name', U), ('primary', I), ('automatic', I), ('noutput', I),
                ('x', I), ('y', I), ('width', I), ('height', I), ('mwidth', I),
                ('mheight', I), ('outputs', C.POINTER(U))]

class Color(C.Structure):
    _fields_ = [('pixel', U), ('red', C.c_ushort), ('green', C.c_ushort),
                ('blue', C.c_ushort), ('flags', C.c_char), ('pad', C.c_char)]

class Desktop:
    def __init__(self, display):
        x = self.x = C.CDLL('libX11.so.6')
        self.r = C.CDLL('libXrandr.so.2')
        self.d = bind(x, 'XOpenDisplay', P, C.c_char_p)(display.encode())
        if not self.d:
            raise RuntimeError('cannot open fixture display')
        self.root = bind(x, 'XDefaultRootWindow', U, P)(self.d)
        self.gc = bind(x, 'XCreateGC', P, P, U, U, P)(self.d, self.root, 0, None)
        self.foreground = bind(x, 'XSetForeground', I, P, P, U)
        self.fill = bind(x, 'XFillRectangle', I, P, U, P, I, I, UI, UI)
        self.sync = bind(x, 'XSync', I, P, I)
        self.atom = bind(x, 'XInternAtom', U, P, C.c_char_p, I)
        self.set_monitor = bind(self.r, 'XRRSetMonitor', None, P, U, C.POINTER(Monitor))
        self.get_monitor = bind(self.r, 'XRRGetMonitors', C.POINTER(Monitor), P, U, I, C.POINTER(I))
        self.free_monitors = bind(self.r, 'XRRFreeMonitors', None, C.POINTER(Monitor))
        self.cursor = None
        self.pixmaps = []

    def rect(self, x, y, w, h, color):
        self.foreground(self.d, self.gc, color)
        self.fill(self.d, self.root, self.gc, x, y, w, h)

    def flush(self):
        self.sync(self.d, 0)

    def set_primary(self, x, y, w, h):
        for name, primary, xx, yy, ww, hh in [(b'fixture-left', 0, 0, 0, x, h),
                                               (b'fixture-primary', 1, x, y, w, h)]:
            m = Monitor(self.atom(self.d, name, 0), primary, 0, 0, xx, yy, ww, hh, 200, 150, None)
            self.set_monitor(self.d, self.root, C.byref(m))
        self.flush()
        n = I()
        ptr = self.get_monitor(self.d, self.root, 1, C.byref(n))
        try:
            mons = [(m.primary, m.x, m.y, m.width, m.height) for m in ptr[:n.value]]
        finally:
            self.free_monitors(ptr)
        assert (1, x, y, w, h) in mons and len(mons) >= 2, mons
        return mons

    def red_cursor(self, x, y):
        # 8x8 opaque red cursor, hotspot (3,3). Known clipping geometry.
        create = bind(self.x, 'XCreateBitmapFromData', U, P, U, C.c_char_p, UI, UI)
        self.pixmaps = [create(self.d, self.root, b'\xff'*8, 8, 8) for _ in range(2)]
        fg = Color(0, 65535, 0, 0, b'\x07', b'\0')
        bg = Color(0, 0, 0, 0, b'\x07', b'\0')
        create_cursor = bind(self.x, 'XCreatePixmapCursor', U, P, U, U, C.POINTER(Color), C.POINTER(Color), UI, UI)
        self.cursor = create_cursor(self.d, *self.pixmaps, C.byref(fg), C.byref(bg), 3, 3)
        bind(self.x, 'XDefineCursor', I, P, U, U)(self.d, self.root, self.cursor)
        bind(self.x, 'XWarpPointer', I, P, U, U, I, I, UI, UI, I, I)(self.d, 0, self.root, 0, 0, 0, 0, x, y)
        self.flush()

    def close(self):
        if self.cursor:
            bind(self.x, 'XFreeCursor', I, P, U)(self.d, self.cursor)
        for p in self.pixmaps:
            bind(self.x, 'XFreePixmap', I, P, U)(self.d, p)
        bind(self.x, 'XFreeGC', I, P, P)(self.d, self.gc)
        bind(self.x, 'XCloseDisplay', I, P)(self.d)

@contextmanager
def xvfb(width, height, depth=24):
    # Xvfb allocates unused display number; no access to the user's real desktop.
    read, write = os.pipe()
    p = subprocess.Popen(['Xvfb', '-displayfd', str(write), '-screen', '0',
                          f'{width}x{height}x{depth}', '-nolisten', 'tcp', '-ac'],
                         pass_fds=(write,), stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    os.close(write)
    desktop = None
    try:
        if not select.select([read], [], [], 10)[0]:
            raise RuntimeError('Xvfb startup timeout')
        number = os.read(read, 64).decode().strip()
        if not number.isdigit():
            raise RuntimeError('Xvfb startup failed')
        display = ':' + number
        desktop = Desktop(display)
        yield display, desktop
    finally:
        os.close(read)
        if desktop:
            desktop.close()
        p.terminate()
        try:
            p.communicate(timeout=3)
        except subprocess.TimeoutExpired:
            p.kill()
            p.communicate()

def env_for(display, config):
    env = os.environ.copy()
    env.pop('WAYLAND_DISPLAY', None)
    env.pop('SCREENCRAFT_BENCH', None)
    env.update(DISPLAY=display, XDG_SESSION_TYPE='x11', XDG_CONFIG_HOME=str(config))
    return env
