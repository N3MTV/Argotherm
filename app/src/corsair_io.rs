//! Accès USB aux AIO Corsair via SiUSBXp.dll (lecture seule, poignée refermée après chaque lecture).
use argotherm_core::corsair::Reading;

#[cfg(windows)]
pub fn read(dir: &std::path::Path) -> Option<Reading> {
    use argotherm_core::corsair;
    use libloading::{Library, Symbol};
    use std::ffi::c_void;

    type GetNum = unsafe extern "system" fn(*mut u32) -> i32;
    type GetString = unsafe extern "system" fn(u32, *mut u8, u32) -> i32;
    type Open = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
    type Close = unsafe extern "system" fn(*mut c_void) -> i32;
    type Transfer = unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32;
    type Timeouts = unsafe extern "system" fn(u32, u32) -> i32;

    // iCUE au premier plan : ne pas se disputer le périphérique.
    if let Some((_, name)) = crate::win::foreground() {
        let n = name.to_ascii_lowercase();
        if n.contains("icue") || n.contains("corsair") {
            return None;
        }
    }
    unsafe {
        // Chemin complet : évite de charger une DLL trouvée ailleurs.
        let lib = Library::new(dir.join("SiUSBXp.dll")).ok()?;
        let get_num: Symbol<GetNum> = lib.get(b"SI_GetNumDevices\0").ok()?;
        let get_string: Symbol<GetString> = lib.get(b"SI_GetProductString\0").ok()?;
        let open: Symbol<Open> = lib.get(b"SI_Open\0").ok()?;
        let close: Symbol<Close> = lib.get(b"SI_Close\0").ok()?;
        let write: Symbol<Transfer> = lib.get(b"SI_Write\0").ok()?;
        let receive: Symbol<Transfer> = lib.get(b"SI_Read\0").ok()?;
        let timeouts: Symbol<Timeouts> = lib.get(b"SI_SetTimeouts\0").ok()?;

        let mut count = 0;
        if get_num(&mut count) != 0 {
            return None;
        }
        for index in 0..count.min(16) {
            let hex = |flag| {
                let mut buf = [0u8; 256];
                if get_string(index, buf.as_mut_ptr(), flag) != 0 {
                    return None;
                }
                let n = buf.iter().position(|b| *b == 0).unwrap_or(0);
                u16::from_str_radix(std::str::from_utf8(&buf[..n]).ok()?.trim(), 16).ok()
            };
            // SI_RETURN_VID = 3, SI_RETURN_PID = 4
            let Some(model) = hex(3).zip(hex(4)).and_then(|(v, p)| corsair::model(v, p)) else { continue };
            timeouts(50, 50);
            let mut handle = std::ptr::null_mut();
            if open(index, &mut handle) != 0 {
                continue;
            }
            let reading = corsair::read(model, |request| {
                let mut out = request.to_vec();
                let mut done = 0;
                let rc = write(handle, out.as_mut_ptr(), out.len() as u32, &mut done, std::ptr::null_mut());
                if rc != 0 || done as usize != out.len() {
                    return Err(format!("SI_Write={rc}"));
                }
                let mut buf = vec![0u8; 32];
                let mut got = 0;
                let rc = receive(handle, buf.as_mut_ptr(), 32, &mut got, std::ptr::null_mut());
                if rc != 0 {
                    return Err(format!("SI_Read={rc}"));
                }
                buf.truncate(got as usize);
                Ok(buf)
            });
            close(handle);
            return Some(reading);
        }
        None
    }
}

#[cfg(not(windows))]
pub fn read(_: &std::path::Path) -> Option<Reading> {
    None
}
