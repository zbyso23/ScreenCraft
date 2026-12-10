//! Minimal D-Bus client over libdbus-1 (session bus): method calls, signals, generic decoding.
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    io, ptr,
    time::{Duration, Instant},
};

#[repr(C)]
struct DBusError {
    name: *const c_char,
    message: *const c_char,
    dummy: c_uint,
    padding: *mut c_void,
}
/// DBusMessageIter is 64–72 bytes on LP64; keep generous, aligned storage.
#[repr(C, align(8))]
struct Iter([u8; 128]);
impl Iter {
    fn new() -> Self {
        Iter([0; 128])
    }
}
type Conn = c_void;
type Msg = c_void;

#[link(name = "libdbus-1.so.3", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn dbus_error_init(e: *mut DBusError);
    fn dbus_error_is_set(e: *const DBusError) -> c_uint;
    fn dbus_error_free(e: *mut DBusError);
    fn dbus_bus_get_private(kind: c_int, e: *mut DBusError) -> *mut Conn;
    fn dbus_connection_set_exit_on_disconnect(c: *mut Conn, exit: c_uint);
    fn dbus_connection_close(c: *mut Conn);
    fn dbus_connection_unref(c: *mut Conn);
    fn dbus_bus_get_unique_name(c: *mut Conn) -> *const c_char;
    fn dbus_bus_add_match(c: *mut Conn, rule: *const c_char, e: *mut DBusError);
    fn dbus_message_new_method_call(
        dest: *const c_char,
        path: *const c_char,
        iface: *const c_char,
        method: *const c_char,
    ) -> *mut Msg;
    fn dbus_message_unref(m: *mut Msg);
    fn dbus_connection_send_with_reply_and_block(
        c: *mut Conn,
        m: *mut Msg,
        timeout_ms: c_int,
        e: *mut DBusError,
    ) -> *mut Msg;
    fn dbus_connection_read_write(c: *mut Conn, timeout_ms: c_int) -> c_uint;
    fn dbus_connection_pop_message(c: *mut Conn) -> *mut Msg;
    fn dbus_message_is_signal(m: *mut Msg, iface: *const c_char, name: *const c_char) -> c_uint;
    fn dbus_message_get_path(m: *mut Msg) -> *const c_char;
    fn dbus_message_iter_init(m: *mut Msg, it: *mut Iter) -> c_uint;
    fn dbus_message_iter_init_append(m: *mut Msg, it: *mut Iter);
    fn dbus_message_iter_append_basic(it: *mut Iter, kind: c_int, value: *const c_void) -> c_uint;
    fn dbus_message_iter_open_container(
        it: *mut Iter,
        kind: c_int,
        sig: *const c_char,
        sub: *mut Iter,
    ) -> c_uint;
    fn dbus_message_iter_close_container(it: *mut Iter, sub: *mut Iter) -> c_uint;
    fn dbus_message_iter_get_arg_type(it: *mut Iter) -> c_int;
    fn dbus_message_iter_get_basic(it: *mut Iter, value: *mut c_void);
    fn dbus_message_iter_recurse(it: *mut Iter, sub: *mut Iter);
    fn dbus_message_iter_next(it: *mut Iter) -> c_uint;
}

/// A decoded D-Bus value.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Double(f64),
    /// s, o and g.
    Str(String),
    Array(Vec<Val>),
    Struct(Vec<Val>),
    Entry(Box<Val>, Box<Val>),
    Variant(Box<Val>),
}
impl Val {
    fn plain(&self) -> &Val {
        match self {
            Val::Variant(v) => v.plain(),
            v => v,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self.plain() {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn bool(&self) -> Option<bool> {
        match self.plain() {
            Val::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self.plain() {
            Val::Int(i) => Some(*i),
            Val::UInt(u) => i64::try_from(*u).ok(),
            _ => None,
        }
    }
    pub fn f64(&self) -> Option<f64> {
        match self.plain() {
            Val::Double(d) => Some(*d),
            _ => None,
        }
    }
    pub fn items(&self) -> &[Val] {
        match self.plain() {
            Val::Array(a) | Val::Struct(a) => a,
            _ => &[],
        }
    }
    pub fn at(&self, i: usize) -> Option<&Val> {
        self.items().get(i)
    }
    /// Lookup in an a{sv} / a{s*} dictionary.
    pub fn key(&self, k: &str) -> Option<&Val> {
        self.items().iter().find_map(|e| match e {
            Val::Entry(a, b) if a.str() == Some(k) => Some(b.plain()),
            _ => None,
        })
    }
}
/// Argument values we send (enough for portals: strings and a{sv} of bool/string).
pub enum Arg<'a> {
    Str(&'a str),
    Dict(&'a [(&'a str, Arg<'a>)]),
    Bool(bool),
}

const T_BOOL: c_int = b'b' as c_int;
const T_STR: c_int = b's' as c_int;
const T_ARRAY: c_int = b'a' as c_int;
const T_VARIANT: c_int = b'v' as c_int;
const T_ENTRY: c_int = b'e' as c_int;

struct Error(DBusError);
impl Error {
    fn new() -> Self {
        let mut e = DBusError {
            name: ptr::null(),
            message: ptr::null(),
            dummy: 0,
            padding: ptr::null_mut(),
        };
        unsafe { dbus_error_init(&mut e) };
        Error(e)
    }
    fn take(&mut self, what: &str) -> io::Result<()> {
        if unsafe { dbus_error_is_set(&self.0) } == 0 {
            return Ok(());
        }
        let s = |p: *const c_char| {
            if p.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            }
        };
        let msg = format!("{what}: {} {}", s(self.0.name), s(self.0.message));
        unsafe { dbus_error_free(&mut self.0) };
        Err(io::Error::other(msg))
    }
}
impl Drop for Error {
    fn drop(&mut self) {
        unsafe { dbus_error_free(&mut self.0) }
    }
}
struct Message(*mut Msg);
impl Drop for Message {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { dbus_message_unref(self.0) }
        }
    }
}
fn cs(s: &str) -> io::Result<CString> {
    CString::new(s).map_err(io::Error::other)
}
unsafe fn append(it: *mut Iter, a: &Arg) -> bool {
    unsafe {
        match a {
            Arg::Str(s) => {
                let Ok(c) = CString::new(*s) else {
                    return false;
                };
                let p = c.as_ptr();
                dbus_message_iter_append_basic(it, T_STR, (&p as *const *const c_char).cast()) != 0
            }
            Arg::Bool(b) => {
                let v: c_uint = (*b).into();
                dbus_message_iter_append_basic(it, T_BOOL, (&v as *const c_uint).cast()) != 0
            }
            Arg::Dict(items) => {
                let mut arr = Iter::new();
                let sig = c"{sv}";
                if dbus_message_iter_open_container(it, T_ARRAY, sig.as_ptr(), &mut arr) == 0 {
                    return false;
                }
                for (k, v) in items.iter() {
                    let mut e = Iter::new();
                    let mut var = Iter::new();
                    let vs = match v {
                        Arg::Bool(_) => c"b",
                        Arg::Str(_) => c"s",
                        Arg::Dict(_) => c"a{sv}",
                    };
                    if dbus_message_iter_open_container(&mut arr, T_ENTRY, ptr::null(), &mut e) == 0
                        || !append(&mut e, &Arg::Str(k))
                        || dbus_message_iter_open_container(
                            &mut e,
                            T_VARIANT,
                            vs.as_ptr(),
                            &mut var,
                        ) == 0
                        || !append(&mut var, v)
                        || dbus_message_iter_close_container(&mut e, &mut var) == 0
                        || dbus_message_iter_close_container(&mut arr, &mut e) == 0
                    {
                        return false;
                    }
                }
                dbus_message_iter_close_container(it, &mut arr) != 0
            }
        }
    }
}
unsafe fn read(it: *mut Iter, depth: u32) -> Option<Val> {
    if depth > 32 {
        return None;
    }
    unsafe {
        let kind = dbus_message_iter_get_arg_type(it);
        let mut raw = [0u64; 1];
        let p = raw.as_mut_ptr().cast::<c_void>();
        Some(match kind as u8 {
            b'y' => {
                dbus_message_iter_get_basic(it, p);
                Val::UInt(u64::from(*p.cast::<u8>()))
            }
            b'b' => {
                dbus_message_iter_get_basic(it, p);
                Val::Bool(*p.cast::<c_uint>() != 0)
            }
            b'n' => {
                dbus_message_iter_get_basic(it, p);
                Val::Int((*p.cast::<i16>()).into())
            }
            b'q' => {
                dbus_message_iter_get_basic(it, p);
                Val::UInt((*p.cast::<u16>()).into())
            }
            b'i' | b'h' => {
                dbus_message_iter_get_basic(it, p);
                Val::Int((*p.cast::<i32>()).into())
            }
            b'u' => {
                dbus_message_iter_get_basic(it, p);
                Val::UInt((*p.cast::<u32>()).into())
            }
            b'x' => {
                dbus_message_iter_get_basic(it, p);
                Val::Int(*p.cast::<i64>())
            }
            b't' => {
                dbus_message_iter_get_basic(it, p);
                Val::UInt(*p.cast::<u64>())
            }
            b'd' => {
                dbus_message_iter_get_basic(it, p);
                Val::Double(*p.cast::<f64>())
            }
            b's' | b'o' | b'g' => {
                dbus_message_iter_get_basic(it, p);
                let s = *p.cast::<*const c_char>();
                if s.is_null() {
                    return None;
                }
                Val::Str(CStr::from_ptr(s).to_string_lossy().into_owned())
            }
            b'a' | b'r' | b'e' | b'v' => {
                let mut sub = Iter::new();
                dbus_message_iter_recurse(it, &mut sub);
                let mut items = Vec::new();
                while dbus_message_iter_get_arg_type(&mut sub) != 0 {
                    items.push(read(&mut sub, depth + 1)?);
                    if dbus_message_iter_next(&mut sub) == 0 {
                        break;
                    }
                }
                match kind as u8 {
                    b'a' => Val::Array(items),
                    b'r' => Val::Struct(items),
                    b'v' => Val::Variant(Box::new(items.into_iter().next()?)),
                    _ => {
                        let mut i = items.into_iter();
                        Val::Entry(Box::new(i.next()?), Box::new(i.next()?))
                    }
                }
            }
            _ => return None,
        })
    }
}
fn args(m: *mut Msg) -> Vec<Val> {
    let mut out = Vec::new();
    let mut it = Iter::new();
    unsafe {
        if dbus_message_iter_init(m, &mut it) == 0 {
            return out;
        }
        while let Some(v) = read(&mut it, 0) {
            out.push(v);
            if dbus_message_iter_next(&mut it) == 0 {
                break;
            }
        }
    }
    out
}
/// Private session-bus connection, closed on drop.
pub struct Bus(*mut Conn);
impl Drop for Bus {
    fn drop(&mut self) {
        unsafe {
            dbus_connection_close(self.0);
            dbus_connection_unref(self.0);
        }
    }
}
impl Bus {
    pub fn session() -> io::Result<Bus> {
        let mut e = Error::new();
        let c = unsafe { dbus_bus_get_private(0, &mut e.0) };
        e.take("D-Bus session bus")?;
        if c.is_null() {
            return Err(io::Error::other("D-Bus session bus unavailable"));
        }
        unsafe { dbus_connection_set_exit_on_disconnect(c, 0) };
        Ok(Bus(c))
    }
    pub fn unique_name(&self) -> String {
        let p = unsafe { dbus_bus_get_unique_name(self.0) };
        if p.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
    pub fn add_match(&self, rule: &str) -> io::Result<()> {
        let r = cs(rule)?;
        let mut e = Error::new();
        unsafe { dbus_bus_add_match(self.0, r.as_ptr(), &mut e.0) };
        e.take("D-Bus match")
    }
    pub fn call(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        a: &[Arg],
        timeout: Duration,
    ) -> io::Result<Vec<Val>> {
        let (d, p, i, m) = (cs(dest)?, cs(path)?, cs(iface)?, cs(method)?);
        let msg = Message(unsafe {
            dbus_message_new_method_call(d.as_ptr(), p.as_ptr(), i.as_ptr(), m.as_ptr())
        });
        if msg.0.is_null() {
            return Err(io::Error::other("D-Bus: out of memory"));
        }
        let mut it = Iter::new();
        unsafe { dbus_message_iter_init_append(msg.0, &mut it) };
        for x in a {
            if !unsafe { append(&mut it, x) } {
                return Err(io::Error::other("D-Bus: cannot encode arguments"));
            }
        }
        let mut e = Error::new();
        let ms = timeout.as_millis().min(i32::MAX as u128) as c_int;
        let reply = Message(unsafe {
            dbus_connection_send_with_reply_and_block(self.0, msg.0, ms, &mut e.0)
        });
        e.take(&format!("{iface}.{method}"))?;
        if reply.0.is_null() {
            return Err(io::Error::other(format!("{iface}.{method}: no reply")));
        }
        Ok(args(reply.0))
    }
    /// Waits for one signal on an object path (subscribe with `add_match` first).
    pub fn wait_signal(
        &self,
        iface: &str,
        member: &str,
        path: &str,
        timeout: Duration,
    ) -> io::Result<Vec<Val>> {
        let (i, m) = (cs(iface)?, cs(member)?);
        let end = Instant::now() + timeout;
        loop {
            loop {
                let msg = Message(unsafe { dbus_connection_pop_message(self.0) });
                if msg.0.is_null() {
                    break;
                }
                let is = unsafe { dbus_message_is_signal(msg.0, i.as_ptr(), m.as_ptr()) } != 0;
                let p = unsafe { dbus_message_get_path(msg.0) };
                if is && !p.is_null() && unsafe { CStr::from_ptr(p) }.to_bytes() == path.as_bytes()
                {
                    return Ok(args(msg.0));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("timed out waiting for {iface}.{member}"),
                ));
            }
            let ms = left.as_millis().clamp(1, 250) as c_int;
            if unsafe { dbus_connection_read_write(self.0, ms) } == 0 {
                return Err(io::Error::other("D-Bus connection closed"));
            }
        }
    }
}
