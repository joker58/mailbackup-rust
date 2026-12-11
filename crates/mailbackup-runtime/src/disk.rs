use std::path::Path;

#[derive(Debug, Clone, Copy, Default)]
pub struct DiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub available_bytes: u64,
}

/// Free and total space of the filesystem that contains `path`.
pub fn disk_space(path: &Path) -> std::io::Result<DiskSpace> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                directory_name: *const u16,
                free_bytes_available: *mut u64,
                total_number_of_bytes: *mut u64,
                total_number_of_free_bytes: *mut u64,
            ) -> i32;
        }

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut available = 0_u64;
        let mut total = 0_u64;
        let mut free = 0_u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                &mut total,
                &mut free,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(DiskSpace {
            total_bytes: total,
            free_bytes: free,
            available_bytes: available,
        })
    }

    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::statvfs(path.as_ptr(), &mut stat) };
        if result != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let fragment = stat.f_frsize.max(1) as u64;
        Ok(DiskSpace {
            total_bytes: (stat.f_blocks as u64).saturating_mul(fragment),
            free_bytes: (stat.f_bfree as u64).saturating_mul(fragment),
            available_bytes: (stat.f_bavail as u64).saturating_mul(fragment),
        })
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        Ok(DiskSpace::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_space_for_current_directory() {
        let space = disk_space(&std::env::current_dir().expect("cwd")).expect("disk space");
        assert!(space.total_bytes > 0);
        assert!(space.available_bytes <= space.total_bytes);
    }
}
