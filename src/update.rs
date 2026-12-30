//! New versions, from the releases of the project on GitHub.

use crate::WM_UPDATE;
use std::{ffi::c_void, io::Write, path::PathBuf, process::Command, ptr::null_mut, time::Duration};
use windows::{
    Win32::{Foundation::*, Networking::WinHttp::*, UI::WindowsAndMessaging::PostMessageW},
    core::*,
};

/// The address of the project within github.com.
pub const REPOSITORY: &str = "felipecmacedo/glint";
/// An installer is about 2 MB. Anything much larger is not one.
const MAX_SIZE: usize = 100 << 20;

// What WPARAM of WM_UPDATE says when it answers `check`. Otherwise it is 0.
pub const CHECKED: usize = 1;
pub const CHECK_FAILED: usize = 2;

pub type Version = [u16; 3];

pub fn current() -> Version {
    parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

pub fn name([major, minor, patch]: Version) -> String {
    format!("{major}.{minor}.{patch}")
}

/// Takes only plain numbers, because the version becomes part of an address and of a file name.
fn parse(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|part| {
        let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse().ok()).flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// Posts WM_UPDATE to `hwnd` with a version in LPARAM if there is a newer one.
/// With `again`, it keeps looking once a day.
pub fn look(hwnd: HWND, again: bool) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        if again {
            // The network may not be ready yet when Windows starts.
            std::thread::sleep(Duration::from_secs(60));
        }
        loop {
            if let Ok(version) = latest()
                && version > current()
            {
                post(hwnd, 0, Some(version));
            }
            if !again {
                break;
            }
            std::thread::sleep(Duration::from_secs(24 * 60 * 60));
        }
    });
}

/// Looks because the user asked, so it always answers: WM_UPDATE with CHECKED and the newer
/// version, if any, or with CHECK_FAILED.
pub fn check(hwnd: HWND) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || match latest() {
        Ok(version) => post(hwnd, CHECKED, Some(version).filter(|&v| v > current())),
        Err(_) => post(hwnd, CHECK_FAILED, None),
    });
}

/// Downloads a version and starts its installer, which closes the program and opens the new one.
/// Posts WM_UPDATE without a version if it fails.
pub fn install(hwnd: HWND, version: Version) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let started = download(version).and_then(|installer| {
            Command::new(installer)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"])
                .spawn()
                .map_err(|_| Error::from(E_FAIL))
        });
        if started.is_err() {
            post(hwnd, 0, None);
        }
    });
}

fn post(hwnd: isize, reason: usize, version: Option<Version>) {
    let packed = version.map_or(0, |v| v.iter().fold(0, |all, &part| all << 16 | part as isize));
    unsafe { _ = PostMessageW(Some(HWND(hwnd as _)), WM_UPDATE, WPARAM(reason), LPARAM(packed)) };
}

/// The version in a WM_UPDATE.
pub fn unpack(packed: LPARAM) -> Option<Version> {
    (packed.0 != 0).then(|| [32, 16, 0].map(|shift| (packed.0 >> shift) as u16))
}

/// GitHub answers with the address of the latest release, which ends with its tag.
fn latest() -> Result<Version> {
    let request = Request::send(&format!("/{REPOSITORY}/releases/latest"), false)?;
    let mut address = [0u16; 512];
    let mut size = size_of_val(&address) as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.request.0, WINHTTP_QUERY_LOCATION, None, Some(address.as_mut_ptr() as _), &mut size, null_mut(),
        )?;
    }
    let address = String::from_utf16_lossy(&address[..size as usize / 2]);
    address.rsplit_once("/tag/v").and_then(|(_, tag)| parse(tag)).ok_or(Error::from(E_FAIL))
}

fn download(version: Version) -> Result<PathBuf> {
    let file = format!("Glint-Setup-{}.exe", name(version));
    let request = Request::send(&format!("/{REPOSITORY}/releases/download/v{}/{file}", name(version)), true)?;
    let size = request.number(WINHTTP_QUERY_CONTENT_LENGTH)? as usize;
    if request.number(WINHTTP_QUERY_STATUS_CODE)? != 200 || size > MAX_SIZE {
        return Err(E_FAIL.into());
    }
    let bytes = request.read(size)?;
    // Never run half a file.
    if bytes.len() != size || !bytes.starts_with(b"MZ") {
        return Err(E_FAIL.into());
    }
    let path = std::env::temp_dir().join(file);
    std::fs::File::create(&path).and_then(|mut f| f.write_all(&bytes)).map_err(|_| Error::from(E_FAIL))?;
    Ok(path)
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() { Err(Error::from_thread()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { _ = WinHttpCloseHandle(self.0) };
    }
}

/// An answered request to github.com. The fields close in this order.
struct Request {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Request {
    /// Windows checks the certificate, and never follows a redirect from https to http.
    fn send(path: &str, follow: bool) -> Result<Self> {
        unsafe {
            let session =
                Handle::new(WinHttpOpen(w!("Glint"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            let connection =
                Handle::new(WinHttpConnect(session.0, w!("github.com"), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE,
            ))?;
            if !follow {
                let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
                WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never))?;
            }
            WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, null_mut())?;
            Ok(Request { request, _connection: connection, _session: session })
        }
    }

    fn number(&self, header: u32) -> Result<u32> {
        let (mut value, mut size) = (0u32, 4);
        unsafe {
            WinHttpQueryHeaders(
                self.request.0, header | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut value as *mut u32 as _),
                &mut size, null_mut(),
            )?;
        }
        Ok(value)
    }

    /// Reads the content, up to `size` bytes.
    fn read(&self, size: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; size];
        let mut total = 0;
        while total < size {
            let mut count = 0;
            unsafe {
                WinHttpReadData(self.request.0, bytes[total..].as_mut_ptr() as _, (size - total) as u32, &mut count)?;
            }
            if count == 0 {
                break;
            }
            total += count as usize;
        }
        bytes.truncate(total);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_strict_and_ordered() {
        assert_eq!(parse("0.10.2"), Some([0, 10, 2]));
        assert!(parse("0.10.0") > parse("0.9.9"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.+2.3", "1.2.3/../x", "1.2.99999"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(current(), parse(env!("CARGO_PKG_VERSION")).unwrap());
    }

    #[test]
    fn versions_survive_a_message() {
        let packed = [1u16, 2, 65535].iter().fold(0, |all, &part| all << 16 | part as isize);
        assert_eq!(unpack(LPARAM(packed)), Some([1, 2, 65535]));
        assert_eq!(unpack(LPARAM(0)), None);
    }
}
