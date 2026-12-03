//! Files a run under `sudo` creates in the user's data folder go back to the user.
//!
//! macOS needs root to take a mass-storage camera from the disk driver, so the
//! service-mode operations run through `sudo` or the window's elevated helper.
//! Without this, a key, a rollback record or the data folder itself would end
//! up owned by root, and the next run as the user could not write there.
//!
//! Handing a file over is itself done as root, in folders the user can write
//! to, so it must not become a way to take over a system file. Only what root
//! owns is handed over, only regular files and folders, never a file with a
//! second hard link, and only beneath the user's home or in a folder the user
//! owns. Every check and the change itself go through one open file
//! descriptor, so nothing can be swapped in between, and a symbolic link is
//! never followed unless root owns it, as with `/tmp` or `/var`.

use std::path::PathBuf;

/// Gives the user's data folder back on creation and again when dropped.
///
/// Hold one for the length of a run. It does nothing unless `SUDO_UID` and
/// `SUDO_GID` say whose files they are, as `sudo` and the elevated helper set.
#[must_use = "the files are only handed back when the guard is dropped"]
pub struct OwnershipGuard(());

impl OwnershipGuard {
    /// Hand back what an earlier run left and arm the guard for this one.
    pub fn new() -> Self {
        return_user_data();
        Self(())
    }
}

impl Default for OwnershipGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for OwnershipGuard {
    fn drop(&mut self) {
        return_user_data();
    }
}

/// Make what a root run left under the user's data folder, and under a
/// library folder chosen elsewhere, belong to the invoking user.
pub fn return_user_data() {
    #[cfg(unix)]
    if let Some(user) = unix::Invoker::from_env() {
        if let Some(dir) = pmca_i18n::catalog::user_data_dir() {
            user.give_tree(&dir);
        }
        // Safety copies taken before a write go into the library.
        if let Some(dir) = crate::library::chosen_dir() {
            user.give_tree(&dir);
        }
    }
}

/// Give single files a root run wrote outside the data folder to the invoking user.
pub fn return_paths(paths: &[PathBuf]) {
    #[cfg(unix)]
    if let Some(user) = unix::Invoker::from_env() {
        for path in paths {
            user.give_one(path);
        }
    }
    #[cfg(not(unix))]
    let _ = paths;
}

/// The paths a command may write, noted before it runs, so that only those it
/// creates go back to the user: a file that was there before, a system file
/// named on a command line included, keeps its owner.
#[derive(Debug)]
pub struct NewPaths(Vec<PathBuf>);

impl NewPaths {
    /// Note which of `paths` do not exist yet.
    pub fn note(paths: Vec<PathBuf>) -> Self {
        let cwd = std::env::current_dir().ok();
        Self(
            paths
                .into_iter()
                .map(|p| match &cwd {
                    Some(cwd) if p.is_relative() => cwd.join(p),
                    _ => p,
                })
                .filter(|p| std::fs::symlink_metadata(p).is_err())
                .collect(),
        )
    }

    /// Hand those the command created to the invoking user.
    pub fn hand_back(self) {
        return_paths(&self.0);
    }
}

#[cfg(unix)]
mod unix {
    use std::collections::VecDeque;
    use std::ffi::{OsStr, OsString};
    use std::os::fd::OwnedFd;
    use std::path::{Component, Path, PathBuf};

    use nix::dir::Dir;
    use nix::fcntl::{AT_FDCWD, AtFlags, OFlag, openat, readlinkat};
    use nix::sys::stat::{FileStat, Mode, SFlag, fstat, fstatat};
    use nix::unistd::{Gid, Uid, User, fchown};

    /// How deep a tree is walked; the data folder is a few levels deep.
    const MAX_DEPTH: usize = 32;
    /// Links followed while opening one path, as the kernel's own limit.
    const MAX_LINKS: usize = 32;

    fn dir_flags() -> OFlag {
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC
    }

    /// Opens anything but a link without blocking, a FIFO included.
    fn entry_flags() -> OFlag {
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC
    }

    fn kind(stat: &FileStat) -> SFlag {
        SFlag::from_bits_truncate(stat.st_mode) & SFlag::S_IFMT
    }

    /// The user `sudo` was run by.
    pub(super) struct Invoker {
        uid: u32,
        gid: u32,
        home: Option<PathBuf>,
    }

    impl Invoker {
        /// `SUDO_UID` and `SUDO_GID`, as `sudo` and the macOS broker set them,
        /// and that user's home from the user database rather than `HOME`.
        pub(super) fn from_env() -> Option<Self> {
            let id = |name| std::env::var(name).ok()?.parse::<u32>().ok();
            let (uid, gid) = (id("SUDO_UID")?, id("SUDO_GID")?);
            let home = User::from_uid(Uid::from_raw(uid))
                .ok()
                .flatten()
                .map(|u| u.dir)
                .filter(|d| d.is_absolute() && d != Path::new("/"));
            Some(Self { uid, gid, home })
        }

        /// Whether `path` names a place beneath the user's home. Holds once the
        /// path has been opened by [`open_path`], which follows no link the user
        /// could have placed.
        fn beneath_home(&self, path: &Path) -> bool {
            let plain = path.components().all(|c| !matches!(c, Component::ParentDir));
            plain && self.home.as_deref().is_some_and(|home| path.starts_with(home))
        }

        /// Whether handing over inside `parent` is allowed at all.
        fn may_work_in(&self, parent: &OwnedFd, path: &Path) -> bool {
            self.beneath_home(path) || fstat(parent).is_ok_and(|s| s.st_uid == self.uid)
        }

        /// Hand `fd` over if root made it: a regular file with no second
        /// link, or a folder. Returns whether it is a folder worth walking.
        fn hand_over(&self, fd: &OwnedFd) -> bool {
            let Ok(stat) = fstat(fd) else { return false };
            let kind = kind(&stat);
            let folder = kind == SFlag::S_IFDIR;
            if !folder && (kind != SFlag::S_IFREG || stat.st_nlink != 1) {
                return false;
            }
            if stat.st_uid == 0 {
                // Fails without root, which is the case this is not needed for.
                let _ = fchown(fd, Some(Uid::from_raw(self.uid)), Some(Gid::from_raw(self.gid)));
            }
            folder && (stat.st_uid == 0 || stat.st_uid == self.uid)
        }

        pub(super) fn give_one(&self, path: &Path) {
            let Some((parent, entry)) = open_path(path) else { return };
            if self.may_work_in(&parent, path) {
                self.hand_over(&entry);
            }
        }

        pub(super) fn give_tree(&self, path: &Path) {
            let Some((parent, entry)) = open_path(path) else { return };
            let own = fstat(&entry).is_ok_and(|s| s.st_uid == self.uid);
            if (own || self.may_work_in(&parent, path)) && self.hand_over(&entry) {
                self.walk(&entry, 0);
            }
        }

        fn walk(&self, dir: &OwnedFd, depth: usize) {
            if depth >= MAX_DEPTH {
                return;
            }
            for name in names(dir) {
                // `O_NOFOLLOW` refuses a link here, so a swapped-in link is skipped.
                if let Ok(child) = openat(dir, name.as_os_str(), entry_flags(), Mode::empty())
                    && self.hand_over(&child)
                {
                    self.walk(&child, depth + 1);
                }
            }
        }
    }

    /// The names in an open folder, without `.` and `..`.
    fn names(dir: &OwnedFd) -> Vec<OsString> {
        use std::os::unix::ffi::OsStrExt;

        let Ok(mut listing) = Dir::openat(dir, ".", dir_flags(), Mode::empty()) else {
            return Vec::new();
        };
        listing
            .iter()
            .filter_map(Result::ok)
            .map(|e| OsStr::from_bytes(e.file_name().to_bytes()).to_os_string())
            .filter(|n| n != "." && n != "..")
            .collect()
    }

    fn components(path: &Path) -> VecDeque<OsString> {
        path.components()
            .filter_map(|c| match c {
                Component::Normal(name) => Some(name.to_os_string()),
                Component::ParentDir => Some(OsString::from("..")),
                Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
            })
            .collect()
    }

    /// Open the folder holding `path` and `path` itself, one component at a
    /// time from `/`. A link on the way is followed only if root owns it; a
    /// link at the end is not followed at all.
    pub(super) fn open_path(path: &Path) -> Option<(OwnedFd, OwnedFd)> {
        if !path.is_absolute() {
            return None;
        }
        let root = || openat(AT_FDCWD, "/", dir_flags(), Mode::empty()).ok();
        let mut pending = components(path);
        let mut dir = root()?;
        let mut links = 0;
        while let Some(name) = pending.pop_front() {
            let last = pending.is_empty();
            if last && name == ".." {
                return None;
            }
            let stat = fstatat(&dir, name.as_os_str(), AtFlags::AT_SYMLINK_NOFOLLOW).ok()?;
            if kind(&stat) == SFlag::S_IFLNK {
                links += 1;
                if last || stat.st_uid != 0 || links > MAX_LINKS {
                    return None;
                }
                let target = PathBuf::from(readlinkat(&dir, name.as_os_str()).ok()?);
                if target.is_absolute() {
                    dir = root()?;
                }
                let mut ahead = components(&target);
                ahead.append(&mut pending);
                pending = ahead;
                continue;
            }
            if last {
                let entry = openat(&dir, name.as_os_str(), entry_flags(), Mode::empty()).ok()?;
                return Some((dir, entry));
            }
            dir = openat(&dir, name.as_os_str(), dir_flags(), Mode::empty()).ok()?;
        }
        None
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn invoker(home: &Path) -> Invoker {
            let me = nix::unistd::getuid().as_raw();
            Invoker { uid: me, gid: nix::unistd::getgid().as_raw(), home: Some(home.into()) }
        }

        #[test]
        fn a_link_the_user_placed_is_never_followed() {
            let dir = std::env::temp_dir().join(format!("pmca-own-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("real")).unwrap();
            std::fs::write(dir.join("real/file"), b"x").unwrap();
            std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
            std::os::unix::fs::symlink(dir.join("real/file"), dir.join("file-link")).unwrap();

            assert!(open_path(&dir.join("real/file")).is_some());
            assert!(open_path(&dir.join("link/file")).is_none());
            assert!(open_path(&dir.join("file-link")).is_none());
            assert!(open_path(Path::new("relative/file")).is_none());
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn home_means_beneath_it_without_climbing_out() {
            let user = invoker(Path::new("/Users/ann"));
            assert!(user.beneath_home(Path::new("/Users/ann/Library/x")));
            assert!(!user.beneath_home(Path::new("/Users/ann/../../etc/sudoers")));
            assert!(!user.beneath_home(Path::new("/Users/annie/x")));
            assert!(!user.beneath_home(Path::new("/etc/sudoers")));
        }

        /// A file with a second link is never handed over: that is how a
        /// system file would be smuggled into a folder the user can write to.
        #[test]
        fn a_file_with_a_second_link_is_not_handed_over() {
            let dir = std::env::temp_dir().join(format!("pmca-own-links-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("one"), b"x").unwrap();
            std::fs::hard_link(dir.join("one"), dir.join("two")).unwrap();
            std::fs::create_dir(dir.join("sub")).unwrap();
            let user = invoker(&dir);
            let (_, linked) = open_path(&dir.join("one")).unwrap();
            let (_, folder) = open_path(&dir.join("sub")).unwrap();
            assert!(!user.hand_over(&linked));
            assert!(user.hand_over(&folder));
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_that_do_not_exist_yet_are_noted() {
        let here = std::env::temp_dir();
        let noted = NewPaths::note(vec![here.clone(), here.join("pmca-surely-not-there")]);
        assert_eq!(noted.0, [here.join("pmca-surely-not-there")]);
    }
}
