use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};

use crate::{quick_play::ARG, shortcut::Entry};
#[cfg(test)]
use ::windows::Win32::System::Com::STGM_READ;
use ::windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
            FILE_SHARE_READ, FileDispositionInfo, SetFileInformationByHandle,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, IPersistStream,
        },
        UI::{
            Shell::{
                IShellLinkDataList, IShellLinkW, SHCreateMemStream, SLDF_RUNAS_USER, ShellLink,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface},
};
use anyhow::{Context, Result, ensure};

pub(crate) const NAME: &str = "Indica.lnk";
pub(crate) const ALTERNATE: Option<&str> = Some("Indica (quick play).lnk");
const ICON: &str = "Indica.ico";
/// The older quick-play links created by previous Indica launchers.
const LEGACY_DESCRIPTION: &str = "Play Indica";
pub(crate) const DESCRIPTION: &str = "Indica - Purple Haze - Poetic Insanity";

fn expected_icon(exe: &Path) -> std::path::PathBuf {
    let ico = exe.with_file_name(ICON);
    if ico.is_file() { ico } else { exe.to_path_buf() }
}

fn with_link<T>(action: impl FnOnce(&IShellLinkW, &IPersistFile) -> Result<T>) -> Result<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: every successful CoInitializeEx, including S_FALSE, needs a matching call.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: all interfaces stay on this thread and drop before the apartment.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let file = link.cast()?;
    action(&link, &file)
}

fn string(buf: &[u16]) -> OsString {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len])
}

pub(crate) fn inspect(path: &Path, exe: &Path) -> Result<Option<Entry>> {
    inspect_file(&File::open(path)?, exe)
}

fn inspect_file(file: &File, exe: &Path) -> Result<Option<Entry>> {
    // Parse the exact handle we will mark for deletion. Never reopen the
    // desktop name through COM, and bound reads of unrelated desktop files.
    const LIMIT: u64 = 1024 * 1024;
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() as u64 > LIMIT {
        return Ok(None);
    }
    with_link(|link, _| {
        let mut target = [0; 32768];
        let mut args = [0; 256];
        let mut description = [0; 256];
        // SAFETY: the buffers live through each call. Do not resolve or execute the target.
        unsafe {
            let stream = SHCreateMemStream(Some(&data)).context("Reading the desktop shortcut")?;
            if link.cast::<IPersistStream>()?.Load(&stream).is_err() {
                return Ok(None);
            }
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            link.GetArguments(&mut args)?;
            link.GetDescription(&mut description)?;
        }
        if Path::new(&string(&target)) != exe {
            return Ok(None);
        }
        let args = string(&args);
        let description = string(&description);
        let mut folder = [0; 32768];
        let mut icon = [0; 32768];
        let mut index = -1;
        // SAFETY: read only the loaded link, with live output buffers.
        let (folder, icon, hotkey, show, plain) = unsafe {
            link.GetWorkingDirectory(&mut folder)?;
            link.GetIconLocation(&mut icon, &mut index)?;
            let flags = link.cast::<IShellLinkDataList>()?.GetFlags()?;
            (
                Path::new(&string(&folder)).to_path_buf(),
                Path::new(&string(&icon)).to_path_buf(),
                link.GetHotkey()?,
                link.GetShowCmd()?,
                flags & SLDF_RUNAS_USER.0 as u32 == 0,
            )
        };
        let stock_layout = Some(folder.as_path()) == exe.parent()
            && hotkey == 0
            && show == SW_SHOWNORMAL
            && plain
            && index == 0;
        if args.is_empty() {
            if !stock_layout {
                return Ok(Some(Entry::Launcher));
            }
            let ico = exe.with_file_name(ICON);
            let stock_icon = icon == ico || icon == exe;
            let stock_description = description.is_empty()
                || description == DESCRIPTION
                || description == LEGACY_DESCRIPTION;
            return Ok(Some(if stock_icon && stock_description {
                Entry::StockLauncher
            } else {
                Entry::Launcher
            }));
        }
        if args != ARG || !stock_layout {
            return Ok(None);
        }
        if description == DESCRIPTION && icon == expected_icon(exe) {
            return Ok(Some(Entry::QuickPlay));
        }
        if description == LEGACY_DESCRIPTION && icon == exe {
            return Ok(Some(Entry::LegacyQuickPlay));
        }
        Ok(None)
    })
}

pub(crate) fn remove(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    // Pin the actual entry against writes and renames. A replacement never
    // needs moving back, even when it has read-only attributes or hard links.
    let file = File::options()
        .access_mode((DELETE | FILE_GENERIC_READ).0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .context("Opening the desktop shortcut for removal")?;
    let pinned = same_file::Handle::from_file(file)?;
    ensure!(
        &pinned == original
            && pinned.as_file().metadata()?.is_file()
            && inspect_file(pinned.as_file(), exe)? == Some(Entry::QuickPlay),
        "The desktop shortcut changed. The file was kept."
    );
    before_delete();
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the handle and disposition remain valid through this call.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(pinned.as_file().as_raw_handle()),
            FileDispositionInfo,
            std::ptr::from_ref(&disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    }
    .context("Removing the desktop shortcut")
}

pub(crate) fn write(path: &Path, exe: &Path, entry: Entry) -> Result<()> {
    let dir = HSTRING::from(exe.parent().unwrap());
    let target = HSTRING::from(exe);
    let icon = expected_icon(exe);
    let icon = HSTRING::from(icon.as_os_str());
    with_link(|link, file| {
        // SAFETY: all inputs are owned, NUL-terminated UTF-16 strings.
        unsafe {
            link.SetPath(&target)?;
            link.SetWorkingDirectory(&dir)?;
            link.SetIconLocation(&icon, 0)?;
            if entry != Entry::Launcher {
                link.SetArguments(&HSTRING::from(ARG))?;
                let description = if entry == Entry::LegacyQuickPlay { LEGACY_DESCRIPTION } else { DESCRIPTION };
                link.SetDescription(&HSTRING::from(description))?;
            }
            file.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

#[cfg(test)]
pub(crate) fn customize(path: &Path) -> Result<()> {
    with_link(|link, file| {
        // SAFETY: only the test fixture is loaded and saved.
        unsafe {
            file.Load(&HSTRING::from(path), STGM_READ)?;
            link.SetHotkey(0x0241)?;
            link.SetWorkingDirectory(&HSTRING::from(path.parent().unwrap()))?;
            link.SetIconLocation(&HSTRING::from(path), 2)?;
            let data = link.cast::<IShellLinkDataList>()?;
            data.SetFlags(data.GetFlags()? | SLDF_RUNAS_USER.0 as u32)?;
            file.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

#[test]
fn shell_link_has_the_launcher_icon_and_working_directory() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("vodka-launcher.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let path = dir.path().join(NAME);
    write(&path, &exe, Entry::QuickPlay).unwrap();
    with_link(|link, file| {
        let mut folder = [0; 1024];
        let mut icon = [0; 1024];
        let mut description = [0; 1024];
        let mut args = [0; 256];
        let mut index = -1;
        // SAFETY: the output buffers and index remain valid for each call.
        unsafe {
            file.Load(&HSTRING::from(path.as_path()), STGM_READ)?;
            link.GetWorkingDirectory(&mut folder)?;
            link.GetIconLocation(&mut icon, &mut index)?;
            link.GetDescription(&mut description)?;
            link.GetArguments(&mut args)?;
        }
        assert_eq!(Path::new(&string(&folder)), dir.path());
        assert_eq!(Path::new(&string(&icon)), exe);
        assert_eq!(index, 0);
        assert_eq!(string(&description), DESCRIPTION);
        assert_eq!(string(&args), ARG);
        Ok(())
    })
    .unwrap();
}

#[test]
fn quick_play_prefers_indica_ico_and_describes_the_game() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("Indica Launcher.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let ico = dir.path().join(ICON);
    std::fs::write(&ico, b"icon").unwrap();
    let path = dir.path().join(NAME);
    write(&path, &exe, Entry::QuickPlay).unwrap();
    with_link(|link, file| {
        let mut icon = [0; 1024];
        let mut description = [0; 1024];
        let mut args = [0; 256];
        let mut index = -1;
        // SAFETY: the output buffers and index remain valid for each call.
        unsafe {
            file.Load(&HSTRING::from(path.as_path()), STGM_READ)?;
            link.GetIconLocation(&mut icon, &mut index)?;
            link.GetDescription(&mut description)?;
            link.GetArguments(&mut args)?;
        }
        assert_eq!(Path::new(&string(&icon)), ico);
        assert_eq!(index, 0);
        assert_eq!(string(&description), DESCRIPTION);
        assert_eq!(string(&args), ARG);
        Ok(())
    })
    .unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::QuickPlay));
    // Without Indica.ico the launcher's own embedded icon is used and still recognised.
    std::fs::remove_file(&ico).unwrap();
    write(&path, &exe, Entry::QuickPlay).unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::QuickPlay));
}

#[test]
fn stock_installer_links_are_recognised_but_customized_links_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("Indica Launcher.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let ico = dir.path().join(ICON);
    std::fs::write(&ico, b"icon").unwrap();
    let path = dir.path().join(NAME);
    write(&path, &exe, Entry::Launcher).unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::StockLauncher));
    customize(&path).unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::Launcher));
}

#[test]
fn legacy_quick_play_links_are_recognised_for_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("Indica Launcher.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let path = dir.path().join(NAME);
    with_link(|link, file| {
        // SAFETY: all inputs are owned strings and the path lives in the temp dir.
        unsafe {
            link.SetPath(&HSTRING::from(exe.as_path()))?;
            link.SetWorkingDirectory(&HSTRING::from(dir.path()))?;
            link.SetIconLocation(&HSTRING::from(exe.as_path()), 0)?;
            link.SetArguments(&HSTRING::from(ARG))?;
            link.SetDescription(&HSTRING::from(LEGACY_DESCRIPTION))?;
            file.Save(&HSTRING::from(path.as_path()), true)?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::LegacyQuickPlay));
    write(&path, &exe, Entry::QuickPlay).unwrap();
    assert_eq!(inspect(&path, &exe).unwrap(), Some(Entry::QuickPlay));
}
