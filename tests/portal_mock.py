#!/usr/bin/env python3
"""Mock xdg-desktop-portal (Screenshot + host Registry) and GNOME Mutter DisplayConfig on a
private session bus. Python stdlib + libdbus via ctypes. Behaviour is read per request from
$MOCK_DIR/control.json; calls are logged to $MOCK_DIR/calls.jsonl.

control.json: {"response": 0|1|2, "mutter": true|false, "layout": "hidpi"|"single"}
"""
import ctypes as C
import json
import os
from pathlib import Path
import struct
import sys
import zlib

D = Path(os.environ['MOCK_DIR'])
lib = C.CDLL('libdbus-1.so.3')
P, I, UI = C.c_void_p, C.c_int, C.c_uint
Iter = C.c_uint64 * 16  # DBusMessageIter, 8-byte aligned, oversized

class Err(C.Structure):
    _fields_ = [('name', C.c_char_p), ('message', C.c_char_p), ('dummy', UI), ('pad', P)]

def f(name, ret, *args):
    fn = getattr(lib, name); fn.restype = ret; fn.argtypes = list(args); return fn

error_init = f('dbus_error_init', None, C.POINTER(Err))
bus_get = f('dbus_bus_get', P, I, C.POINTER(Err))
request_name = f('dbus_bus_request_name', I, P, C.c_char_p, UI, C.POINTER(Err))
read_write = f('dbus_connection_read_write', UI, P, I)
pop = f('dbus_connection_pop_message', P, P)
send = f('dbus_connection_send', UI, P, P, P)
flush = f('dbus_connection_flush', None, P)
unref = f('dbus_message_unref', None, P)
mtype = f('dbus_message_get_type', I, P)
get = {k: f(f'dbus_message_get_{k}', C.c_char_p, P) for k in ('interface', 'member', 'path', 'sender')}
new_return = f('dbus_message_new_method_return', P, P)
new_error = f('dbus_message_new_error', P, P, C.c_char_p, C.c_char_p)
new_signal = f('dbus_message_new_signal', P, C.c_char_p, C.c_char_p, C.c_char_p)
it_init = f('dbus_message_iter_init', UI, P, P)
it_init_append = f('dbus_message_iter_init_append', None, P, P)
it_append = f('dbus_message_iter_append_basic', UI, P, I, P)
it_open = f('dbus_message_iter_open_container', UI, P, I, C.c_char_p, P)
it_close = f('dbus_message_iter_close_container', UI, P, P)
it_type = f('dbus_message_iter_get_arg_type', I, P)
it_basic = f('dbus_message_iter_get_basic', None, P, P)
it_recurse = f('dbus_message_iter_recurse', None, P, P)
it_next = f('dbus_message_iter_next', UI, P)

def read(it):
    t = chr(it_type(it))
    if t in 'sog':
        v = C.c_char_p(); it_basic(it, C.byref(v)); return v.value.decode()
    if t in 'ub':
        v = C.c_uint32(); it_basic(it, C.byref(v)); return bool(v.value) if t == 'b' else v.value
    if t == 'i':
        v = C.c_int32(); it_basic(it, C.byref(v)); return v.value
    if t in 'aerv':
        sub = Iter(); it_recurse(it, sub); items = []
        while it_type(sub):
            items.append(read(sub))
            if not it_next(sub): break
        if t == 'a' and all(isinstance(x, tuple) and len(x) == 2 and x[0] == 'E' for x in items):
            return {x[1][0]: x[1][1] for x in items} if items else []
        return {'e': lambda: ('E', items), 'v': lambda: items[0]}.get(t, lambda: items)()
    raise ValueError(t)

def args(msg):
    it = Iter(); out = []
    if it_init(msg, it):
        while True:
            out.append(read(it))
            if not it_next(it): break
    return out

# Typed writer: values are (sig, value) for basics, or containers built with the helpers below.
def put(it, v):
    kind, val = v
    if kind == 's': p = C.c_char_p(val.encode()); it_append(it, ord('s'), C.byref(p))
    elif kind == 'o': p = C.c_char_p(val.encode()); it_append(it, ord('o'), C.byref(p))
    elif kind == 'u': x = C.c_uint32(val); it_append(it, ord('u'), C.byref(x))
    elif kind == 'i': x = C.c_int32(val); it_append(it, ord('i'), C.byref(x))
    elif kind == 'b': x = C.c_uint32(1 if val else 0); it_append(it, ord('b'), C.byref(x))
    elif kind == 'd': x = C.c_double(val); it_append(it, ord('d'), C.byref(x))
    elif kind in ('array', 'struct', 'entry', 'variant'):
        sig, items = val
        code = {'array': 'a', 'struct': 'r', 'entry': 'e', 'variant': 'v'}[kind]
        sub = Iter(); it_open(it, ord(code), sig.encode() if sig else None, sub)
        for x in items: put(sub, x)
        it_close(it, sub)
    else: raise ValueError(kind)

def A(sig, items): return ('array', (sig, items))
def S(*items): return ('struct', (None, list(items)))
def V(sig, v): return ('variant', (sig, [v]))
def DICT(d): return A('{sv}', [('entry', (None, [('s', k), V(sig, (sig, v))])) for k, (sig, v) in d.items()])

LAYOUTS = {
    # Left 1024x768 @1 at (0,0); primary eDP 2560x1440 @2 at logical (1024,0) = 1280x720.
    'hidpi': dict(mode=1, mons=[('DP-1', [(1024, 768, True)]), ('eDP-1', [(1920, 1080, False), (2560, 1440, True)])],
                  logical=[(0, 0, 1.0, False, 'DP-1'), (1024, 0, 2.0, True, 'eDP-1')], image=(4608, 1536)),
    'single': dict(mode=1, mons=[('HDMI-1', [(1600, 900, True)])], logical=[(0, 0, 1.0, False, 'HDMI-1')], image=(1600, 900)),
}

def mutter_state(name):
    L = LAYOUTS[name]
    mons = A('((ssss)a(siiddada{sv})a{sv})', [
        S(S(('s', c), ('s', 'V'), ('s', 'P'), ('s', 'S')),
          A('(siiddada{sv})', [S(('s', f'{w}x{h}'), ('i', w), ('i', h), ('d', 60.0), ('d', 1.0), A('d', []),
                                  DICT({'is-current': ('b', cur)})) for w, h, cur in modes]),
          DICT({'display-name': ('s', c)}))
        for c, modes in L['mons']])
    logical = A('(iiduba(ssss)a{sv})', [
        S(('i', x), ('i', y), ('d', sc), ('u', 0), ('b', prim), A('(ssss)', [S(('s', c), ('s', 'V'), ('s', 'P'), ('s', 'S'))]), DICT({}))
        for x, y, sc, prim, c in L['logical']])
    return [('u', 7), mons, logical, DICT({'layout-mode': ('u', L['mode'])})]

def png_rgba(name, path):
    """Whole-desktop screenshot as GNOME renders it (largest scale), RGBA, filter 0.
    'window': what the compositor's interactive picker returns for one window."""
    w, h = LAYOUTS[name]['image'] if name in LAYOUTS else (300, 200)
    px = lambda r, g, b: bytes((r, g, b, 255))
    if name == 'window':
        raw = (b'\0' + px(90, 60, 200) * w) * h
    elif name == 'hidpi':
        red, green, black, blue = px(200, 30, 30), px(30, 200, 60), px(0, 0, 0), px(0, 0, 255)
        top = b'\0' + red * 2048 + blue * 20 + green * (w - 2068)       # marker at primary's top-left
        mid = b'\0' + red * 2048 + green * (w - 2048)
        low = b'\0' + red * 2048 + black * (w - 2048)                  # below the 1280x720 primary
        raw = top * 20 + mid * 1420 + low * 96
    else:
        raw = (b'\0' + px(10, 20, 30) * 100 + px(250, 250, 0) * (w - 100)) * h
    def chunk(t, d): return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    data = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + \
        chunk(b'IDAT', zlib.compress(raw, 1)) + chunk(b'IEND', b'')
    path.write_bytes(data)

def log(**kw):
    with open(D / 'calls.jsonl', 'a') as fh: fh.write(json.dumps(kw) + '\n')

def reply(conn, msg, values):
    r = new_return(msg); it = Iter(); it_init_append(r, it)
    for v in values: put(it, v)
    send(conn, r, None); unref(r)

def main():
    e = Err(); error_init(C.byref(e))
    conn = bus_get(0, C.byref(e))
    assert conn, e.message
    for name in (b'org.freedesktop.portal.Desktop', b'org.gnome.Mutter.DisplayConfig'):
        assert request_name(conn, name, 4, C.byref(e)) == 1, name
    flush(conn)
    print('mock ready', flush=True)
    n = 0
    while read_write(conn, 200):
        while True:
            msg = pop(conn)
            if not msg: break
            try:
                if mtype(msg) != 1: continue
                ctl = json.loads((D / 'control.json').read_text())
                iface, member = get['interface'](msg).decode(), get['member'](msg).decode()
                if (iface, member) == ('org.freedesktop.host.portal.Registry', 'Register'):
                    a = args(msg); log(call='Register', app_id=a[0]); reply(conn, msg, [])
                elif (iface, member) == ('org.gnome.Mutter.DisplayConfig', 'GetCurrentState'):
                    if not ctl.get('mutter', True):
                        er = new_error(msg, b'org.freedesktop.DBus.Error.ServiceUnknown', b'no mutter here')
                        send(conn, er, None); unref(er); continue
                    log(call='GetCurrentState'); reply(conn, msg, mutter_state(ctl.get('layout', 'hidpi')))
                elif (iface, member) == ('org.freedesktop.portal.Screenshot', 'Screenshot'):
                    parent, opts = args(msg)
                    sender = get['sender'](msg).decode().lstrip(':').replace('.', '_')
                    handle = f"/org/freedesktop/portal/desktop/request/{sender}/{opts['handle_token']}"
                    reply(conn, msg, [('o', handle)]); flush(conn)
                    n += 1
                    out = Path(ctl.get('dir') or os.environ['XDG_RUNTIME_DIR']); out.mkdir(parents=True, exist_ok=True)
                    file = out / f'portal shot {n}.png'
                    code = ctl.get('response', 0)
                    results = {}
                    if code == 0:
                        png_rgba('window' if opts.get('interactive') else ctl.get('layout', 'hidpi'), file)
                        results['uri'] = ('s', 'file://' + str(file).replace(' ', '%20'))
                    log(call='Screenshot', parent=parent, interactive=opts.get('interactive'),
                        modal=opts.get('modal'), handle=handle, file=str(file) if code == 0 else None)
                    sig = new_signal(handle.encode(), b'org.freedesktop.portal.Request', b'Response')
                    it = Iter(); it_init_append(sig, it); put(it, ('u', code)); put(it, DICT(results))
                    send(conn, sig, None); unref(sig)
                else:
                    er = new_error(msg, b'org.freedesktop.DBus.Error.UnknownMethod', f'{iface}.{member}'.encode())
                    send(conn, er, None); unref(er)
                flush(conn)
            finally:
                unref(msg)

if __name__ == '__main__':
    main()
