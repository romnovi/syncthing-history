//! Access to files below a folder without following symlinks.
//!
//! Syncthing also syncs symlinks, so another device could turn a directory
//! into a link that leads out of the folder. Syncthing never looks behind
//! links itself, so refusing them everywhere hides nothing.

use rustix::{
    fs::{AtFlags, FileType, Mode, OFlags, open, openat, statat},
    io::Errno,
};
use std::{fs::File, io, os::fd::OwnedFd, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub is_file: bool,
    pub mtime: i64,
    pub size: u64,
}

const DIR: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

/// Opens the directory that contains `path`, and returns it with the file name.
fn open_parent<'a>(root: &Path, path: &'a str) -> io::Result<(OwnedFd, &'a str)> {
    if path.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dir = open(root, DIR, Mode::empty())?;
    let mut rest = path;
    while let Some((part, tail)) = rest.split_once('/') {
        dir = openat(&dir, part, DIR | OFlags::NOFOLLOW, Mode::empty()).map_err(link_is_missing)?;
        rest = tail;
    }
    Ok((dir, rest))
}

/// To the caller, a file behind a symlink simply does not exist.
fn link_is_missing(error: Errno) -> io::Error {
    if matches!(error, Errno::LOOP | Errno::NOTDIR) { io::ErrorKind::NotFound.into() } else { error.into() }
}

#[allow(
    clippy::unnecessary_cast,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "the field types differ between platforms, and sizes are never negative"
)]
pub fn stat(root: &Path, path: &str) -> io::Result<Stat> {
    let (dir, name) = open_parent(root, path)?;
    let stat = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(Stat {
        is_file: FileType::from_raw_mode(stat.st_mode).is_file(),
        mtime: stat.st_mtime as i64,
        size: stat.st_size as u64,
    })
}

/// Unix time at which a file was created on this machine, if the system knows.
#[cfg(target_os = "linux")]
pub fn created(path: &Path) -> Option<i64> {
    use rustix::fs::{CWD, StatxFlags, statx};
    // The standard library cannot tell in a musl build, which the image uses.
    let stat = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::BTIME).ok()?;
    StatxFlags::from_bits_retain(stat.stx_mask).contains(StatxFlags::BTIME).then_some(stat.stx_btime.tv_sec)
}

/// Unix time at which a file was created on this machine, if the system knows.
#[cfg(not(target_os = "linux"))]
pub fn created(path: &Path) -> Option<i64> {
    let time = std::fs::symlink_metadata(path).ok()?.created().ok()?;
    Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs().cast_signed())
}

/// Opens a regular file for reading and returns its size.
pub fn open_file(root: &Path, path: &str) -> io::Result<(File, u64)> {
    let (dir, name) = open_parent(root, path)?;
    // NONBLOCK, because opening a named pipe would otherwise wait for a writer.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(openat(&dir, name, flags, Mode::empty()).map_err(link_is_missing)?);
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok((file, meta.len()))
}
