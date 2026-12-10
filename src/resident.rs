//! X11 passive hotkeys. Linux-only, no keyboard monitoring or desktop changes.
//! The idle process owns no image buffers; each action uses the existing one-shot CLI.
use crate::{
    capture::{self, xlib::*},
    config,
};
use std::{
    env,
    ffi::{CString, c_char, c_int, c_uint, c_ulong, c_void},
    io::{self, BufRead, Read, Write},
    net::Shutdown,
    os::{
        fd::AsRawFd,
        linux::net::SocketAddrExt,
        unix::{
            net::{SocketAddr, UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    process::{Child, Command, Stdio},
    ptr,
    sync::atomic::{AtomicI32, Ordering},
    time::Duration,
};

#[repr(C)]
struct ModifierMap {
    max_keypermod: c_int,
    modifiermap: *mut u8,
}
#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}
#[repr(C)]
struct Credentials {
    pid: c_int,
    uid: c_uint,
    gid: c_uint,
}
#[link(name = "X11")]
unsafe extern "C" {
    fn XDefaultRootWindow(d: Dpy) -> XID;
    fn XConnectionNumber(d: Dpy) -> c_int;
    fn XStringToKeysym(s: *const c_char) -> c_ulong;
    fn XKeysymToKeycode(d: Dpy, sym: c_ulong) -> u8;
    fn XGrabKey(
        d: Dpy,
        key: c_int,
        mods: c_uint,
        w: XID,
        owner: c_int,
        pointer: c_int,
        keyboard: c_int,
    ) -> c_int;
    fn XGetModifierMapping(d: Dpy) -> *mut ModifierMap;
    fn XFreeModifiermap(map: *mut ModifierMap) -> c_int;
    fn XkbSetDetectableAutoRepeat(d: Dpy, detectable: c_int, supported: *mut c_int) -> c_int;
}
unsafe extern "C" {
    fn poll(fds: *mut PollFd, count: c_ulong, timeout: c_int) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn write(fd: c_int, data: *const c_void, len: usize) -> isize;
    fn geteuid() -> c_uint;
    fn getsockopt(fd: c_int, level: c_int, opt: c_int, val: *mut c_void, len: *mut c_uint)
    -> c_int;
    fn setsid() -> c_int;
    fn getpid() -> c_int;
    fn getppid() -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
    fn dup2(old: c_int, new: c_int) -> c_int;
}
const POLLIN: i16 = 1;
const STOP: &[u8] = b"ScreenCraft/1 STOP\n";
const STOPPED: &[u8] = b"ScreenCraft/1 STOPPED\n";
static X_ERROR: AtomicI32 = AtomicI32::new(0);
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);
static TERMINATING: AtomicI32 = AtomicI32::new(0);
unsafe extern "C" fn x_error(_: Dpy, e: *mut XErrorEvent) -> c_int {
    if !e.is_null() {
        X_ERROR.store(unsafe { (*e).error_code }.into(), Ordering::Relaxed);
    }
    0
}
extern "C" fn wake(sig: c_int) {
    if sig != 17 {
        TERMINATING.store(1, Ordering::Relaxed);
    }
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        unsafe {
            write(fd, b"w".as_ptr().cast(), 1);
        }
    }
}
struct Signals {
    read: UnixStream,
    _write: UnixStream,
    old: [usize; 3],
}
impl Signals {
    fn new() -> io::Result<Self> {
        let (read, tx) = UnixStream::pair()?;
        read.set_nonblocking(true)?;
        tx.set_nonblocking(true)?;
        SIGNAL_FD.store(tx.as_raw_fd(), Ordering::Relaxed);
        TERMINATING.store(0, Ordering::Relaxed);
        let mut this = Self {
            read,
            _write: tx,
            old: [usize::MAX; 3],
        };
        for (i, sig) in [2, 15, 17].into_iter().enumerate() {
            this.old[i] = unsafe { signal(sig, wake as *const () as usize) };
            if this.old[i] == usize::MAX {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(this)
    }
}
impl Drop for Signals {
    fn drop(&mut self) {
        SIGNAL_FD.store(-1, Ordering::Relaxed);
        for (i, sig) in [2, 15, 17].into_iter().enumerate() {
            if self.old[i] != usize::MAX {
                unsafe {
                    signal(sig, self.old[i]);
                }
            }
        }
    }
}
fn display() -> io::Result<String> {
    if capture::is_wayland(
        env::var_os("XDG_SESSION_TYPE").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
    ) {
        return Err(io::Error::other(
            "Wayland global shortcuts are not supported; one-shot capture remains available",
        ));
    }
    let d = env::var("DISPLAY").map_err(|_| io::Error::other("DISPLAY is not set"))?;
    if !capture::local_display(&d) {
        return Err(io::Error::other("remote or invalid X11 DISPLAY"));
    }
    Ok(d)
}
fn address() -> io::Result<SocketAddr> {
    let d = display()?;
    // All screen numbers of one X server share a single resident. Linux abstract
    // sockets disappear on exit, even after SIGKILL. No stale PID files/signals.
    let server = d
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default();
    let server: u32 = server
        .parse()
        .map_err(|_| io::Error::other("invalid display number"))?;
    SocketAddr::from_abstract_name(format!(
        "screencraft-v1-{}-{}",
        unsafe { geteuid() },
        server
    ))
}
fn authenticate(s: &UnixStream) -> io::Result<()> {
    let mut c = Credentials {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<Credentials>() as c_uint;
    if unsafe {
        getsockopt(
            s.as_raw_fd(),
            1,
            17,
            (&mut c as *mut Credentials).cast(),
            &mut len,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if len as usize != std::mem::size_of::<Credentials>() || c.uid != unsafe { geteuid() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "resident peer UID mismatch",
        ));
    }
    Ok(())
}
pub fn stop() -> io::Result<()> {
    let mut s = UnixStream::connect_addr(&address()?)
        .map_err(|e| io::Error::other(format!("no reachable resident: {e}")))?;
    authenticate(&s)?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(1)))?;
    s.write_all(STOP)?;
    s.shutdown(Shutdown::Write)?;
    let mut answer = [0; STOPPED.len()];
    s.read_exact(&mut answer)?;
    if answer != STOPPED {
        return Err(io::Error::other("invalid resident acknowledgement"));
    }
    Ok(())
}
struct XDisplay {
    d: Dpy,
    old: Handler,
}
impl Drop for XDisplay {
    fn drop(&mut self) {
        unsafe {
            XCloseDisplay(self.d);
            XSetErrorHandler(self.old);
        }
    }
}
impl XDisplay {
    fn open() -> io::Result<Self> {
        display()?;
        let d = unsafe { XOpenDisplay(ptr::null()) };
        if d.is_null() {
            return Err(io::Error::other("cannot open X11 DISPLAY"));
        }
        let old = unsafe { XSetErrorHandler(Some(x_error)) };
        Ok(Self { d, old })
    }
    fn key(&self, name: &str) -> io::Result<u8> {
        let name = CString::new(name).map_err(|_| io::Error::other("invalid shortcut key"))?;
        let sym = unsafe { XStringToKeysym(name.as_ptr()) };
        let key = if sym == 0 {
            0
        } else {
            unsafe { XKeysymToKeycode(self.d, sym) }
        };
        if key == 0 {
            Err(io::Error::other(format!(
                "unknown/unmapped shortcut key {name:?}"
            )))
        } else {
            Ok(key)
        }
    }
    fn modifier(&self, names: &[&str]) -> io::Result<u32> {
        let keys: Vec<u8> = names.iter().filter_map(|s| self.key(s).ok()).collect();
        let map = unsafe { XGetModifierMapping(self.d) };
        if map.is_null() {
            return Err(io::Error::other("cannot read X11 modifier map"));
        }
        let mut mask = 0;
        unsafe {
            let n = (*map).max_keypermod.max(0) as usize;
            if n > 0 && !(*map).modifiermap.is_null() {
                let m = std::slice::from_raw_parts((*map).modifiermap, 8 * n);
                for (i, row) in m.chunks(n).enumerate() {
                    if row.iter().any(|k| keys.contains(k)) {
                        mask |= 1 << i;
                    }
                }
            }
            XFreeModifiermap(map);
        }
        Ok(mask)
    }
    fn bindings(&self, values: &[String; 4]) -> io::Result<(Vec<Binding>, u32)> {
        let locks = 2 | self.modifier(&["Num_Lock", "Scroll_Lock"])?;
        let mut bindings = Vec::<Binding>::new();
        for (action, expr) in values.iter().enumerate() {
            let parts: Vec<_> = expr.split('+').map(str::trim).collect();
            let (&key, mods) = parts
                .split_last()
                .ok_or_else(|| io::Error::other("empty shortcut"))?;
            let mut mask = 0;
            for m in mods {
                let bit = match *m {
                    "Ctrl" | "Control" => 4,
                    "Shift" => 1,
                    "Alt" => self.modifier(&["Alt_L", "Alt_R"])?,
                    "Super" | "Meta" => self.modifier(&["Super_L", "Super_R"])?,
                    _ => return Err(io::Error::other(format!("unknown shortcut modifier: {m}"))),
                };
                if bit.count_ones() != 1 || mask & bit != 0 || locks & bit != 0 {
                    return Err(io::Error::other("ambiguous shortcut modifier"));
                }
                mask |= bit;
            }
            if mask == 0
                || key.eq_ignore_ascii_case("Print")
                || key.eq_ignore_ascii_case("PrintScreen")
                || key == "Sys_Req"
            {
                return Err(io::Error::other(
                    "shortcut requires a modifier and cannot use Print Screen",
                ));
            }
            // Avoid binding modifier keys themselves and normal typing without Ctrl/Alt/Super.
            if mask & !1 == 0 {
                return Err(io::Error::other("shortcut requires Ctrl, Alt or Super"));
            }
            let code = self.key(key)?;
            if [
                "Print",
                "Sys_Req",
                "Shift_L",
                "Shift_R",
                "Control_L",
                "Control_R",
                "Alt_L",
                "Alt_R",
                "Super_L",
                "Super_R",
                "Caps_Lock",
                "Num_Lock",
            ]
            .iter()
            .any(|k| self.key(k).ok() == Some(code))
            {
                return Err(io::Error::other("reserved shortcut key"));
            }
            if bindings.iter().any(|b| b.code == code && b.mask == mask) {
                return Err(io::Error::other("duplicate shortcut"));
            }
            bindings.push(Binding { code, mask, action });
        }
        Ok((bindings, locks))
    }
    fn grab(&self, bindings: &[Binding], locks: u32) -> io::Result<()> {
        let mut supported = 0;
        unsafe {
            XkbSetDetectableAutoRepeat(self.d, 1, &mut supported);
        }
        if supported == 0 {
            return Err(io::Error::other("X11 detectable autorepeat unavailable"));
        }
        X_ERROR.store(0, Ordering::Relaxed);
        let root = unsafe { XDefaultRootWindow(self.d) };
        for b in bindings {
            let mut subset = locks;
            loop {
                unsafe {
                    XGrabKey(self.d, b.code.into(), b.mask | subset, root, 0, 1, 1);
                }
                if subset == 0 {
                    break;
                }
                subset = (subset - 1) & locks;
            }
        }
        unsafe {
            XSync(self.d, 0);
        }
        if X_ERROR.load(Ordering::Relaxed) != 0 {
            return Err(io::Error::other(
                "shortcut grab collision or X11 grab failure",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Binding {
    code: u8,
    mask: u32,
    action: usize,
}
struct CaptureChild(Option<Child>);
impl Drop for CaptureChild {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
impl CaptureChild {
    fn reap(&mut self) -> io::Result<()> {
        let status = match &mut self.0 {
            Some(c) => c.try_wait()?,
            None => None,
        };
        if let Some(status) = status {
            if !status.success() {
                eprintln!("screencraft: capture action ended: {status}");
            }
            self.0 = None;
        }
        Ok(())
    }
    fn launch(&mut self, action: usize) -> io::Result<()> {
        self.reap()?;
        if self.0.is_none() {
            let args: &[&str] = match action {
                0 => &[],
                1 => &["--full"],
                2 => &["--set-crop"],
                _ => &["--window"],
            };
            let parent = unsafe { getpid() };
            let mut cmd = Command::new(env::current_exe()?);
            cmd.args(args)
                .env_remove("SCREENCRAFT_DAEMON_CHILD")
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            // Do not leave an interactive overlay alive after a resident crash.
            unsafe {
                cmd.pre_exec(move || {
                    if prctl(1, 9 as c_ulong, 0 as c_ulong, 0 as c_ulong, 0 as c_ulong) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if getppid() != parent {
                        return Err(io::Error::other("resident exited"));
                    }
                    Ok(())
                });
            }
            self.0 = Some(cmd.spawn()?);
        }
        Ok(())
    }
}
pub fn listen() -> io::Result<()> {
    let addr = address()?;
    let listener = UnixListener::bind_addr(&addr).map_err(|e| {
        io::Error::other(format!(
            "resident already running or socket unavailable: {e}"
        ))
    })?;
    listener.set_nonblocking(true)?;
    let mut signals = Signals::new()?;
    let x = XDisplay::open()?;
    let (bindings, locks) = x.bindings(&config::load()?.shortcuts)?;
    x.grab(&bindings, locks)?;
    let null = if env::var_os("SCREENCRAFT_DAEMON_CHILD").is_some() {
        Some(std::fs::OpenOptions::new().write(true).open("/dev/null")?)
    } else {
        None
    };
    eprintln!("screencraft: ready");
    if let Some(null) = null {
        if unsafe { dup2(null.as_raw_fd(), 2) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let mut child = CaptureChild(None);
    let mut pressed = [false; 4];
    let mut stop_peer = None;
    let mut fds = [
        PollFd {
            fd: unsafe { XConnectionNumber(x.d) },
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: signals.read.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: listener.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        },
    ];
    'run: loop {
        if TERMINATING.load(Ordering::Relaxed) != 0 {
            break;
        }
        child.reap()?;
        while unsafe { XPending(x.d) } > 0 {
            if TERMINATING.load(Ordering::Relaxed) != 0 {
                break 'run;
            }
            let mut e = XEvent::zeroed();
            unsafe {
                XNextEvent(x.d, &mut e);
            }
            if e.kind() == 2 || e.kind() == 3 {
                let event = unsafe { &*((&e as *const XEvent).cast::<XInputEvent>()) };
                for b in &bindings {
                    if e.kind() == 2
                        && event.detail == u32::from(b.code)
                        && event.state & !locks & 0xff == b.mask
                        && event.send_event == 0
                    {
                        pressed[b.action] = true;
                    }
                    if e.kind() == 3
                        && event.detail == u32::from(b.code)
                        && pressed[b.action]
                        && event.send_event == 0
                    {
                        pressed[b.action] = false;
                        // Release the passive grab before starting an interactive overlay.
                        if let Err(e) = child.launch(b.action) {
                            eprintln!("screencraft: capture launch: {e}");
                        }
                    }
                }
            }
        }
        let n = unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, -1) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if fds[0].revents & !POLLIN != 0 {
            return Err(io::Error::other("X11 connection lost"));
        }
        if fds[1].revents & POLLIN != 0 {
            let mut b = [0; 256];
            while signals.read.read(&mut b).is_ok_and(|n| n > 0) {}
        }
        let accepted = if fds[2].revents & POLLIN != 0 {
            listener.accept().ok()
        } else {
            None
        };
        if let Some((mut peer, _)) = accepted.filter(|(peer, _)| authenticate(peer).is_ok()) {
            peer.set_read_timeout(Some(Duration::from_millis(250)))?;
            peer.set_write_timeout(Some(Duration::from_millis(250)))?;
            let mut req = [0; STOP.len()];
            if peer.read_exact(&mut req).is_ok() && req == STOP {
                stop_peer = Some(peer);
                break;
            }
        }
    }
    drop(child);
    drop(x);
    drop(listener);
    if let Some(mut peer) = stop_peer {
        peer.write_all(STOPPED)?;
    }
    Ok(())
}
pub fn daemon() -> io::Result<()> {
    display()?;
    let mut cmd = Command::new(env::current_exe()?);
    cmd.arg("--listen")
        .env("SCREENCRAFT_DAEMON_CHILD", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    unsafe {
        cmd.pre_exec(|| {
            if setsid() < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let mut child = cmd.spawn()?;
    let mut reader = io::BufReader::new(
        child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("missing readiness pipe"))?,
    );
    let mut line = String::new();
    let result = (|| {
        let mut fd = PollFd {
            fd: reader.get_ref().as_raw_fd(),
            events: POLLIN,
            revents: 0,
        };
        let n = unsafe { poll(&mut fd, 1, 5000) };
        if n <= 0 {
            return Err(io::Error::other("resident startup timeout or interruption"));
        }
        if reader.read_line(&mut line)? == 0 || line.trim() != "screencraft: ready" {
            return Err(io::Error::other(format!(
                "resident startup failed: {}",
                line.trim()
            )));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
