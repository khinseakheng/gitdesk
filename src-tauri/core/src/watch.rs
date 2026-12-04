//! Bounded native Linux notifications, with an explicit cross-platform refresh fallback.
use crate::Result;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::{ErrorKind, GitError};
    use std::{
        ffi::CString,
        fs::File,
        io::{ErrorKind as IoKind, Read},
        os::fd::{AsRawFd, FromRawFd},
    };
    unsafe extern "C" {
        fn inotify_init1(flags: i32) -> i32;
        fn inotify_add_watch(fd: i32, path: *const std::ffi::c_char, mask: u32) -> i32;
    }
    pub struct Notifications {
        file: File,
        pub limited: bool,
    }
    impl Notifications {
        pub fn new(roots: &[PathBuf]) -> Result<Self> {
            // SAFETY: no pointers are passed; a successful descriptor is immediately owned by File.
            let fd = unsafe { inotify_init1(0x800 | 0x80000) };
            if fd < 0 {
                return Err(GitError::new(ErrorKind::Unavailable,"Native filesystem notifications are unavailable; periodic refresh remains active."));
            }
            // SAFETY: fd is a newly created, valid descriptor with exactly one owner.
            let file = unsafe { File::from_raw_fd(fd) };
            let mut folders = std::collections::VecDeque::from(roots.to_vec());
            let mut seen = std::collections::HashSet::new();
            let mut limited = false;
            while let Some(path) = folders.pop_front() {
                if seen.len() >= 2048 {
                    limited = true;
                    break;
                }
                let Ok(path) = path.canonicalize() else {
                    limited = true;
                    continue;
                };
                if !seen.insert(path.clone()) {
                    continue;
                }
                use std::os::unix::ffi::OsStrExt;
                let Ok(name) = CString::new(path.as_os_str().as_bytes()) else {
                    continue;
                };
                // SAFETY: name is a NUL-terminated live CString and file owns a valid inotify descriptor.
                if unsafe {
                    inotify_add_watch(
                        file.as_raw_fd(),
                        name.as_ptr(),
                        0x2 | 0x4 | 0x8 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x800,
                    )
                } < 0
                {
                    limited = true;
                }
                if let Ok(entries) = std::fs::read_dir(&path) {
                    for entry in entries.flatten() {
                        if let Ok(kind) = entry.file_type() {
                            if kind.is_dir()
                                && !kind.is_symlink()
                                && !roots
                                    .iter()
                                    .skip(1)
                                    .any(|git_root| entry.path() == git_root.join("objects"))
                            {
                                folders.push_back(entry.path());
                            }
                        }
                    }
                }
            }
            Ok(Self { file, limited })
        }
        pub fn changed(&mut self) -> Result<bool> {
            let mut changed = false;
            let mut buffer = [0u8; 32768];
            loop {
                match self.file.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        changed = true;
                        let mut offset = 0;
                        while offset + 16 <= count {
                            let mask = u32::from_ne_bytes(
                                buffer[offset + 4..offset + 8].try_into().unwrap(),
                            );
                            let size = u32::from_ne_bytes(
                                buffer[offset + 12..offset + 16].try_into().unwrap(),
                            ) as usize;
                            if mask & (0x4000 | 0x8000 | 0x400 | 0x800) != 0 {
                                self.limited = true;
                            }
                            offset += 16 + size;
                        }
                    }
                    Err(error) if error.kind() == IoKind::WouldBlock => break,
                    Err(_) => {
                        return Err(GitError::new(
                            ErrorKind::Io,
                            "Filesystem notification stream failed. Refresh repository state.",
                        ))
                    }
                }
            }
            Ok(changed)
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstChangeNotificationW(path: *const u16, subtree: i32, filter: u32) -> Handle;
        fn FindNextChangeNotification(handle: Handle) -> i32;
        fn FindCloseChangeNotification(handle: Handle) -> i32;
        fn WaitForSingleObject(handle: Handle, millis: u32) -> u32;
    }
    pub struct Notifications {
        handles: Vec<Handle>,
        pub limited: bool,
    }
    // Handles are uniquely owned, used by one monitor thread and never shared.
    unsafe impl Send for Notifications {}
    impl Notifications {
        pub fn new(roots: &[PathBuf]) -> Result<Self> {
            let mut result = Self {
                handles: Vec::new(),
                limited: false,
            };
            for root in roots.iter().collect::<std::collections::HashSet<_>>() {
                let name: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
                // SAFETY: name is live and NUL-terminated; returned handle is uniquely owned.
                let handle = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 1, 0x1f) };
                if handle as isize == -1 {
                    result.limited = true;
                } else {
                    result.handles.push(handle);
                }
            }
            if result.handles.is_empty() {
                return Err(crate::GitError::new(
                    crate::ErrorKind::Unavailable,
                    "Native file watching is unavailable.",
                ));
            }
            Ok(result)
        }
        pub fn changed(&mut self) -> Result<bool> {
            let mut dirty = false;
            for &handle in &self.handles {
                // SAFETY: handles remain owned until Drop; nonblocking wait.
                match unsafe { WaitForSingleObject(handle, 0) } {
                    0 => {
                        dirty = true;
                        if unsafe { FindNextChangeNotification(handle) } == 0 {
                            return Err(crate::GitError::new(
                                crate::ErrorKind::Io,
                                "Native file watching failed.",
                            ));
                        }
                    }
                    258 => {}
                    _ => {
                        return Err(crate::GitError::new(
                            crate::ErrorKind::Io,
                            "Native file watching failed.",
                        ))
                    }
                }
            }
            Ok(dirty)
        }
    }
    impl Drop for Notifications {
        fn drop(&mut self) {
            for &handle in &self.handles {
                unsafe {
                    FindCloseChangeNotification(handle);
                }
            }
        }
    }
}
#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::{
        ffi::CString,
        fs::File,
        os::fd::{AsRawFd, FromRawFd},
        os::unix::ffi::OsStrExt,
    };
    #[repr(C)]
    struct Event {
        ident: usize,
        filter: i16,
        flags: u16,
        fflags: u32,
        data: isize,
        udata: *mut std::ffi::c_void,
    }
    #[repr(C)]
    struct Timespec {
        seconds: isize,
        nanos: isize,
    }
    unsafe extern "C" {
        fn kqueue() -> i32;
        fn fcntl(fd: i32, command: i32, ...) -> i32;
        fn open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
        fn kevent(
            fd: i32,
            changes: *const Event,
            count: i32,
            events: *mut Event,
            capacity: i32,
            timeout: *const Timespec,
        ) -> i32;
    }
    pub struct Notifications {
        queue: File,
        folders: Vec<File>,
        pub limited: bool,
    }
    impl Notifications {
        pub fn new(roots: &[PathBuf]) -> Result<Self> {
            let fd = unsafe { kqueue() };
            if fd < 0 {
                return Err(crate::io_error(std::io::Error::last_os_error()));
            }
            let mut result = Self {
                queue: unsafe { File::from_raw_fd(fd) },
                folders: Vec::new(),
                limited: false,
            };
            // Prevent notification descriptors from leaking into spawned Git processes.
            if unsafe { fcntl(result.queue.as_raw_fd(), 2, 1) } < 0 {
                return Err(crate::io_error(std::io::Error::last_os_error()));
            }
            let mut pending = std::collections::VecDeque::from(roots.to_vec());
            let mut seen = std::collections::HashSet::new();
            while let Some(path) = pending.pop_front() {
                if seen.len() >= 2048 {
                    result.limited = true;
                    break;
                }
                let Ok(path) = path.canonicalize() else {
                    result.limited = true;
                    continue;
                };
                if !seen.insert(path.clone()) {
                    continue;
                }
                let Ok(name) = CString::new(path.as_os_str().as_bytes()) else {
                    result.limited = true;
                    continue;
                };
                // O_EVTONLY avoids reading repository files or executing external tools.
                let fd = unsafe { open(name.as_ptr(), 0x8000) };
                if fd < 0 {
                    result.limited = true;
                    continue;
                }
                let folder = unsafe { File::from_raw_fd(fd) };
                if unsafe { fcntl(fd, 2, 1) } < 0 {
                    result.limited = true;
                    continue;
                }
                let event = Event {
                    ident: fd as usize,
                    filter: -4,
                    flags: 0x21,
                    // NOTE_ATTRIB includes access-time updates caused by our own reads.
                    // Content, rename and deletion events remain immediate; periodic
                    // status inspection picks up metadata-only changes such as chmod.
                    fflags: 0x77,
                    data: 0,
                    udata: std::ptr::null_mut(),
                };
                if unsafe {
                    kevent(
                        result.queue.as_raw_fd(),
                        &event,
                        1,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null(),
                    )
                } < 0
                {
                    result.limited = true;
                    continue;
                }
                result.folders.push(folder);
                if let Ok(entries) = std::fs::read_dir(&path) {
                    for entry in entries.flatten() {
                        if entry.file_type().is_ok_and(|kind| !kind.is_symlink())
                            && !roots
                                .iter()
                                .skip(1)
                                .any(|root| entry.path() == root.join("objects"))
                        {
                            pending.push_back(entry.path());
                        }
                    }
                }
            }
            Ok(result)
        }
        pub fn changed(&mut self) -> Result<bool> {
            let mut event = Event {
                ident: 0,
                filter: 0,
                flags: 0,
                fflags: 0,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            let timeout = Timespec {
                seconds: 0,
                nanos: 0,
            };
            let count = unsafe {
                kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut event,
                    1,
                    &timeout,
                )
            };
            if count < 0 {
                return Err(crate::io_error(std::io::Error::last_os_error()));
            }
            if count > 0 && event.flags & 0x4000 != 0 {
                return Err(crate::GitError::new(
                    crate::ErrorKind::Io,
                    "Native file watching failed.",
                ));
            }
            Ok(count > 0)
        }
    }
}
pub struct RepositoryWatch {
    roots: Vec<PathBuf>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    native: Option<platform::Notifications>,
}
impl RepositoryWatch {
    pub fn new(root: &Path, git_dir: &Path, common_dir: &Path) -> Self {
        let roots = vec![
            root.to_path_buf(),
            git_dir.to_path_buf(),
            common_dir.to_path_buf(),
        ];
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        let native = platform::Notifications::new(&roots).ok();
        Self {
            roots,
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native,
        }
    }
    pub fn backend(&self) -> &'static str {
        #[cfg(target_os = "linux")]
        if self.native.is_some() {
            return "inotify";
        }
        #[cfg(target_os = "windows")]
        if self.native.is_some() {
            return "windows";
        }
        #[cfg(target_os = "macos")]
        if self.native.is_some() {
            return "kqueue";
        }
        "periodic"
    }
    pub fn limited(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        if let Some(native) = &self.native {
            return native.limited;
        }
        true
    }
    pub fn changed(&mut self) -> Result<bool> {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        if let Some(native) = &mut self.native {
            match native.changed() {
                Ok(dirty) => return Ok(dirty),
                Err(error) => {
                    self.native = None;
                    return Err(error);
                }
            }
        }
        Ok(false)
    }
    pub fn rebuild(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            self.native = platform::Notifications::new(&self.roots).ok();
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            let _ = &self.roots;
        }
    }
}
