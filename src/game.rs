//! Finds out whether the user is in a game.

use windows::{
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

/// Where Windows keeps the games that it recognized.
const KNOWN: PCWSTR = w!("System\\GameConfigStore\\Children");
/// Parts of the paths where stores and people put games, in lowercase.
const FOLDERS: [&str; 4] = ["\\steamapps\\common\\", "\\xboxgames\\", "\\games\\", " games\\"];

/// Whether the window in front belongs to a game.
/// shortcut: a windowed game that Windows does not know, in an unusual folder, goes unnoticed;
/// let the user add programs if that shows up in practice.
pub fn running() -> bool {
    unsafe {
        if SHQueryUserNotificationState().is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN) {
            return true;
        }
    }
    program_in_front().is_ok_and(|path| in_game_folder(&path) || known(&path))
}

/// Its path in lowercase.
fn program_in_front() -> Result<String> {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)?;
        let mut path = [0; 1024];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        _ = CloseHandle(process);
        result?;
        Ok(String::from_utf16_lossy(&path[..length as usize]).to_lowercase())
    }
}

fn in_game_folder(path: &str) -> bool {
    FOLDERS.iter().any(|folder| path.contains(folder)) && !path.contains("\\launcher\\")
}

fn known(path: &str) -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, KNOWN, None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return false;
        }
        let found = (0..).map_while(|index| {
            let (mut name, mut length) = ([0; 256], 256);
            let status = RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None);
            (status == ERROR_SUCCESS).then(|| {
                let (mut value, mut size) = ([0u16; 1024], 2048);
                let status = RegGetValueW(
                    key, PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None,
                    Some(value.as_mut_ptr() as _), Some(&mut size),
                );
                let end = value.iter().position(|&c| c == 0).unwrap_or(0);
                status == ERROR_SUCCESS && String::from_utf16_lossy(&value[..end]).to_lowercase() == path
            })
        });
        let found = found.into_iter().any(|same| same);
        _ = RegCloseKey(key);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_game_folders_but_not_launchers() {
        for path in [
            r"d:\steamlibrary\steamapps\common\dota 2 beta\game\bin\win64\dota2.exe",
            r"c:\games\khazan\bbq.exe",
            r"c:\riot games\valorant\live\valorant.exe",
            r"c:\xboxgames\forza\content\forza.exe",
        ] {
            assert!(in_game_folder(path), "{path}");
        }
        for path in [
            r"c:\program files\google\chrome\application\chrome.exe",
            r"c:\program files (x86)\steam\steam.exe",
            r"c:\program files (x86)\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe",
        ] {
            assert!(!in_game_folder(path), "{path}");
        }
    }
}
