use std::path::Path;

/// Query the volume UUID through getattrlist, without spawning diskutil per refresh.
pub fn volume_uuid(path: &Path) -> Option<[u8; 16]> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        #[repr(C)]
        struct Attributes {
            count: u16,
            reserved: u16,
            common: u32,
            volume: u32,
            dir: u32,
            file: u32,
            fork: u32,
        }
        #[repr(C)]
        struct Buffer {
            length: u32,
            uuid: [u8; 16],
        }
        extern "C" {
            fn getattrlist(
                path: *const libc::c_char,
                attributes: *mut Attributes,
                buffer: *mut libc::c_void,
                size: usize,
                options: u64,
            ) -> libc::c_int;
        }
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut attributes = Attributes {
            count: 5,
            reserved: 0,
            common: 0,
            volume: 0x8000_0000 | 0x0004_0000,
            dir: 0,
            file: 0,
            fork: 0,
        };
        let mut buffer = Buffer {
            length: 0,
            uuid: [0; 16],
        };
        let result = unsafe {
            getattrlist(
                path.as_ptr(),
                &mut attributes,
                (&mut buffer as *mut Buffer).cast(),
                std::mem::size_of::<Buffer>(),
                1,
            )
        };
        (result == 0 && buffer.length as usize >= std::mem::size_of::<Buffer>())
            .then_some(buffer.uuid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}
