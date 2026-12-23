//! Secrets on the disk (DESIGN.md 5): a sign-in, a client secret. Windows encrypts them for the Windows account that is
//! logged in (DPAPI, `CryptProtectData`), so a file copied to another PC or read by another user says nothing. It does not
//! protect against programs that run as the same user: Windows opens it for them too.
//!
//! In a file a protected text looks like `dpapi:AQAAANCM…`. A text without that beginning is from before 2026-12-23 and is
//! read as it stands; it is protected at the next save.

use std::io;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

use crate::update::{base64_decode, base64_encode};

const MARK: &str = "dpapi:";

/// Is this a protected text?
pub fn is_protected(text: &str) -> bool {
    text.starts_with(MARK)
}

/// The text as it may stand in a file. "" stays "".
pub fn protect(text: &str) -> io::Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    Ok(format!("{MARK}{}", base64_encode(&crypt(text.as_bytes(), true)?)))
}

/// What `protect` was given. A text that was never protected comes back as it is. An error: another Windows account or PC
/// wrote it, or it is damaged.
pub fn unprotect(text: &str) -> io::Result<String> {
    let Some(coded) = text.strip_prefix(MARK) else { return Ok(text.to_string()) };
    let data = base64_decode(coded).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a protected text is damaged"))?;
    String::from_utf8(crypt(&data, false)?).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "a protected text is damaged"))
}

fn crypt(data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let none = std::ptr::null();
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, none, none.cast(), none.cast(), none.cast(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), none.cast(), none.cast(), none.cast(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let secret = "s3cret – Schlüssel";
        let kept = protect(secret).unwrap();
        assert!(is_protected(&kept) && !kept.contains("s3cret"), "{kept}");
        assert_eq!(unprotect(&kept).unwrap(), secret);
        // From before: read as it stands. Nothing stays nothing.
        assert_eq!(unprotect("plain").unwrap(), "plain");
        assert_eq!((protect("").unwrap(), unprotect("").unwrap()), (String::new(), String::new()));
    }

    #[test]
    fn what_cannot_be_opened_is_an_error() {
        let kept = protect("s3cret").unwrap();
        assert!(unprotect(&kept[..kept.len() - 8]).is_err(), "cut off");
        assert!(unprotect("dpapi:???").is_err() && unprotect("dpapi:").is_err());
    }
}
