use screencraft::storage::save;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static N: AtomicU64 = AtomicU64::new(0);
struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        loop {
            let p = std::env::temp_dir().join(format!(
                "screencraft-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const TS: &str = "20261210140132";
#[test]
fn no_overwrite() {
    let d = TestDir::new();
    let p = save(&d.0, TS, |w| w.write_all(b"first")).unwrap();
    let q = save(&d.0, TS, |w| w.write_all(b"second")).unwrap();
    assert_ne!(p, q);
    assert_eq!(fs::read(p).unwrap(), b"first");
    assert_eq!(fs::read(q).unwrap(), b"second");
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
}
#[test]
fn concurrent() {
    let d = TestDir::new();
    let p = d.0.clone();
    let paths = std::thread::scope(|s| {
        let a = s.spawn(|| save(&p, TS, |w| w.write_all(b"a")).unwrap());
        let b = s.spawn(|| save(&p, TS, |w| w.write_all(b"b")).unwrap());
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_ne!(paths[0], paths[1]);
    assert_eq!(fs::read(&paths[0]).unwrap(), b"a");
    assert_eq!(fs::read(&paths[1]).unwrap(), b"b");
}
#[test]
fn failed_write_cleanup() {
    let d = TestDir::new();
    let r = save(&d.0, TS, |w| {
        w.write_all(b"partial")?;
        Err(io::Error::other("injected failure"))
    });
    assert!(r.is_err());
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}
#[test]
fn create_and_bad_destination() {
    let d = TestDir::new();
    let p = d.0.join("a/b/c");
    assert!(
        save(&p, TS, |w| w.write_all(b"complete"))
            .unwrap()
            .is_file()
    );
    let p = d.0.join("file");
    fs::write(&p, b"existing").unwrap();
    assert!(save(&p, TS, |_| Ok(())).is_err());
    assert!(save(&d.0, "../invalid", |_| Ok(())).is_err());
    assert_eq!(fs::read(p).unwrap(), b"existing");
}
