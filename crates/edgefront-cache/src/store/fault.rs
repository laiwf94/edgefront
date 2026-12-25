//! Injected disk faults, for tests and failure drills.
//!
//! The segment store ([`super::segment`]) opens, reads, writes and syncs its
//! files through [`DiskFile`], a thin wrapper over [`File`]. A store whose
//! directory was given to [`inject`] before it opened holds that
//! directory's [`Faults`], and every wrapped operation asks it first: with
//! reads failing, opening a segment to read or scan it and every read
//! return an I/O error; with writes failing, starting a segment, every
//! append, every sync and the index snapshot do. The error is
//! [`std::io::ErrorKind::Other`], as a drive returning EIO would give, so
//! the store reports it as a failing disk and not as a missing or damaged
//! record. Removing files is never failed.
//!
//! A store opened without injected faults holds none and each operation
//! costs one `None` check. The registry is consulted once per store open,
//! and only after the first [`inject`] in the process.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Whether [`inject`] was ever called in this process.
static ARMED: AtomicBool = AtomicBool::new(false);

/// The directories with injected faults, by their path's components.
static REGISTRY: Mutex<Vec<(PathBuf, Arc<Faults>)>> = Mutex::new(Vec::new());

/// The faults injected into one directory's store. Switches take effect at
/// the next operation, on stores already open too.
#[derive(Debug, Default)]
pub struct Faults {
    reads: AtomicBool,
    writes: AtomicBool,
    injected: AtomicU64,
}

/// Which side of the disk an operation uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Read,
    Write,
}

impl Faults {
    /// Fails every read, and opening a segment to read or scan it.
    pub fn fail_reads(&self, on: bool) {
        self.reads.store(on, Ordering::Release);
    }

    /// Fails starting a segment, every append and sync, and the snapshot.
    pub fn fail_writes(&self, on: bool) {
        self.writes.store(on, Ordering::Release);
    }

    /// Fails both reads and writes, as a drive that has gone away.
    pub fn fail_all(&self, on: bool) {
        self.fail_reads(on);
        self.fail_writes(on);
    }

    /// Errors returned so far.
    pub fn injected(&self) -> u64 {
        self.injected.load(Ordering::Relaxed)
    }

    /// The error for an operation on `side`, if that side is failing.
    pub(crate) fn check(&self, side: Side) -> io::Result<()> {
        let failing = match side {
            Side::Read => &self.reads,
            Side::Write => &self.writes,
        };
        if !failing.load(Ordering::Acquire) {
            return Ok(());
        }
        self.injected.fetch_add(1, Ordering::Relaxed);
        Err(io::Error::other(match side {
            Side::Read => "injected I/O error on read",
            Side::Write => "injected I/O error on write",
        }))
    }
}

/// `dir` as written, with `.`, doubled and trailing separators gone, as
/// the disk set names its disks.
fn normal(dir: &Path) -> PathBuf {
    dir.components().collect()
}

/// The faults of the store in `dir`, registered on first use; every store
/// opened in `dir` from then on holds them, until [`release`]. Faults
/// start switched off.
pub fn inject(dir: &Path) -> Arc<Faults> {
    let dir = normal(dir);
    let mut registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    ARMED.store(true, Ordering::Release);
    if let Some((_, faults)) = registry.iter().find(|(d, _)| *d == dir) {
        return faults.clone();
    }
    let faults = Arc::new(Faults::default());
    registry.push((dir, faults.clone()));
    faults
}

/// Forgets `dir`'s faults: stores opened from then on hold none. A store
/// already open keeps the ones it holds.
pub fn release(dir: &Path) {
    let dir = normal(dir);
    REGISTRY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(d, _)| *d != dir);
}

/// The faults registered for `dir`, for a store opening there.
pub(crate) fn lookup(dir: &Path) -> Option<Arc<Faults>> {
    if !ARMED.load(Ordering::Acquire) {
        return None;
    }
    let dir = normal(dir);
    REGISTRY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(d, _)| *d == dir)
        .map(|(_, f)| f.clone())
}

/// Checks `side` against `faults`, if there are any.
pub(crate) fn check(faults: Option<&Arc<Faults>>, side: Side) -> io::Result<()> {
    faults.map_or(Ok(()), |f| f.check(side))
}

/// A file of the segment store, failing as its [`Faults`] say.
#[derive(Debug)]
pub(crate) struct DiskFile {
    file: File,
    faults: Option<Arc<Faults>>,
}

impl DiskFile {
    fn wrap(file: File, faults: Option<&Arc<Faults>>) -> Self {
        DiskFile {
            file,
            faults: faults.cloned(),
        }
    }

    /// Opens `path` to read.
    pub(crate) fn open(path: &Path, faults: Option<&Arc<Faults>>) -> io::Result<Self> {
        check(faults, Side::Read)?;
        Ok(Self::wrap(File::open(path)?, faults))
    }

    /// Opens `path` to read and write, as a scan that may truncate it does.
    pub(crate) fn open_rw(path: &Path, faults: Option<&Arc<Faults>>) -> io::Result<Self> {
        check(faults, Side::Read)?;
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Self::wrap(file, faults))
    }

    /// Creates or truncates `path`.
    pub(crate) fn create(path: &Path, faults: Option<&Arc<Faults>>) -> io::Result<Self> {
        check(faults, Side::Write)?;
        Ok(Self::wrap(File::create(path)?, faults))
    }

    /// Opens `path` to append.
    pub(crate) fn append(path: &Path, faults: Option<&Arc<Faults>>) -> io::Result<Self> {
        check(faults, Side::Write)?;
        let file = OpenOptions::new().append(true).open(path)?;
        Ok(Self::wrap(file, faults))
    }

    pub(crate) fn sync_data(&self) -> io::Result<()> {
        check(self.faults.as_ref(), Side::Write)?;
        self.file.sync_data()
    }

    pub(crate) fn sync_all(&self) -> io::Result<()> {
        check(self.faults.as_ref(), Side::Write)?;
        self.file.sync_all()
    }

    pub(crate) fn len(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    /// Truncates the file, as a scan that found a torn write does.
    pub(crate) fn set_len(&self, len: u64) -> io::Result<()> {
        check(self.faults.as_ref(), Side::Write)?;
        self.file.set_len(len)
    }
}

impl Read for DiskFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        check(self.faults.as_ref(), Side::Read)?;
        self.file.read(buf)
    }
}

impl Write for DiskFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        check(self.faults.as_ref(), Side::Write)?;
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for DiskFile {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::segment::tests::TempDir;

    #[test]
    fn registers_by_path_as_written() {
        let dir = TempDir::new("fault-registry");
        let a = inject(&dir.0);
        let b = inject(&dir.0.join("."));
        assert!(Arc::ptr_eq(&a, &b));
        assert!(Arc::ptr_eq(&lookup(&dir.0).unwrap(), &a));
        assert!(lookup(&dir.0.join("other")).is_none());
        release(&dir.0);
        assert!(lookup(&dir.0).is_none());
        // A new registration is a new, quiet set of faults.
        let c = inject(&dir.0);
        assert!(!Arc::ptr_eq(&a, &c));
        assert!(c.check(Side::Read).is_ok());
        release(&dir.0);
    }

    #[test]
    fn a_wrapped_file_fails_as_switched() {
        let dir = TempDir::new("fault-file");
        std::fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("f");
        let faults = Arc::new(Faults::default());
        let f = Some(&faults);

        let mut w = DiskFile::create(&path, f).unwrap();
        w.write_all(b"hello world").unwrap();
        w.flush().unwrap();
        w.sync_data().unwrap();
        w.sync_all().unwrap();
        assert_eq!(w.len().unwrap(), 11);

        faults.fail_writes(true);
        for e in [
            w.write(b"x").unwrap_err(),
            w.sync_data().unwrap_err(),
            w.sync_all().unwrap_err(),
            w.set_len(5).unwrap_err(),
            DiskFile::create(&path, f).unwrap_err(),
            DiskFile::append(&path, f).unwrap_err(),
        ] {
            assert_eq!(e.kind(), io::ErrorKind::Other);
            assert!(e.to_string().contains("on write"), "{e}");
        }
        // Reads still work.
        let mut r = DiskFile::open(&path, f).unwrap();
        r.seek(SeekFrom::Start(6)).unwrap();
        let mut s = String::new();
        r.read_to_string(&mut s).unwrap();
        assert_eq!(s, "world");
        assert_eq!(faults.injected(), 6);

        faults.fail_all(true);
        let e = r.read(&mut [0u8; 4]).unwrap_err();
        assert!(e.to_string().contains("on read"), "{e}");
        assert!(DiskFile::open(&path, f).is_err());
        assert!(DiskFile::open_rw(&path, f).is_err());
        assert_eq!(faults.injected(), 9);

        faults.fail_all(false);
        let mut a = DiskFile::append(&path, f).unwrap();
        a.write_all(b"!").unwrap();
        let rw = DiskFile::open_rw(&path, f).unwrap();
        rw.set_len(5).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        // Without faults nothing is checked.
        let mut plain = DiskFile::open(&path, None).unwrap();
        let mut s = String::new();
        plain.read_to_string(&mut s).unwrap();
        assert_eq!(s, "hello");
        assert_eq!(faults.injected(), 9);
    }
}
