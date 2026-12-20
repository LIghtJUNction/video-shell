//! Private, leased workspaces. Only this version's marked workspaces are swept.
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use tempfile::TempDir;

const MARKER: &str = "lease-v1";
pub const CACHE_PREFIX: &str = "video-shell-cache-v1-";
pub const EXPORT_PREFIX: &str = ".video-shell-export-v1-";

pub struct Workspace {
    // Remove the directory before releasing the lease on normal exit.
    dir: TempDir,
    _lease: File,
}

fn lease(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    // SAFETY: file owns a valid open directory descriptor.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

fn private_dir(meta: &fs::Metadata) -> bool {
    // SAFETY: geteuid takes no arguments and has no memory effects.
    meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0
}

fn managed_name(prefix: &str, name: &str) -> bool {
    name == MARKER
        || match prefix {
            CACHE_PREFIX => !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()),
            EXPORT_PREFIX => name
                .strip_prefix("output-")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())),
            _ => false,
        }
}

pub fn sweep(parent: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|s| s.starts_with(prefix)) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !private_dir(&meta) {
            continue;
        }
        // The marker is published only after the creator has acquired its lease.
        if !fs::symlink_metadata(path.join(MARKER)).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(lock) = lease(&path) else { continue }; // Active or inaccessible.
        if !lock
            .metadata()
            .is_ok_and(|m| m.ino() == meta.ino() && m.dev() == meta.dev())
        {
            continue;
        }
        // Never recursively delete unknown files, symlinks, or nested directories.
        let Ok(children) = fs::read_dir(&path) else {
            continue;
        };
        if !children.into_iter().all(|entry| {
            entry.is_ok_and(|entry| {
                entry.file_type().is_ok_and(|ty| ty.is_file())
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| managed_name(prefix, name))
            })
        }) {
            continue;
        }
        if let Err(err) = fs::remove_dir_all(&path) {
            eprintln!("video-shell: could not reclaim {}: {err}", path.display());
        }
    }
}

impl Workspace {
    pub fn new(parent: &Path, prefix: &str) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix(prefix)
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)?;
        let lease = lease(dir.path())?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.path().join(MARKER))?;
        Ok(Self { dir, _lease: lease })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_only_dead_marked_private_workspaces() {
        let parent = TempDir::new().unwrap();
        let live = Workspace::new(parent.path(), EXPORT_PREFIX).unwrap();
        let dead = Workspace::new(parent.path(), EXPORT_PREFIX).unwrap();
        fs::write(dead.path().join("output-abc123"), b"unfinished").unwrap();
        let Workspace { dir, _lease } = dead;
        let dead = dir.keep();
        drop(_lease);

        let unknown = Workspace::new(parent.path(), EXPORT_PREFIX).unwrap();
        fs::write(unknown.path().join("user-video.mp4"), b"keep").unwrap();
        let Workspace { dir, _lease } = unknown;
        let unknown = dir.keep();
        drop(_lease);

        let legacy = parent.path().join(".video-shell-legacy");
        fs::write(&legacy, b"keep").unwrap();
        let symlink = parent.path().join(format!("{EXPORT_PREFIX}symlink"));
        std::os::unix::fs::symlink(&unknown, &symlink).unwrap();

        sweep(parent.path(), EXPORT_PREFIX);
        assert!(!dead.exists());
        assert!(live.path().exists());
        assert!(unknown.join("user-video.mp4").is_file());
        assert!(legacy.is_file());
        assert!(symlink.is_symlink());
    }
}
