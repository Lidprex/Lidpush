//! "LidPush — Scan this project" in the main Windows 11 right-click menu.
#![cfg(windows)]
#![allow(non_snake_case)]

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Mutex;

use windows::core::{implement, Interface, Result, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl, IServiceProvider};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::UI::Shell::*;

const CLSID_COMMAND: GUID = GUID::from_u128(0x7d3a1f52_9c4e_4b8a_a1d6_2e5f8c0b9a41);

#[implement(IExplorerCommand, IObjectWithSite)]
#[derive(Default)]
struct ScanCommand {
    site: Mutex<Option<windows::core::IUnknown>>,
}

fn install_dir() -> Result<PathBuf> {
    let mut module = HMODULE::default();
    let mut buffer = [0u16; 1024];
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            windows::core::PCWSTR(install_dir as *const () as *const u16),
            &mut module,
        )?;
        let length = GetModuleFileNameW(module, &mut buffer) as usize;
        let mut path = PathBuf::from(OsString::from_wide(&buffer[..length]));
        path.pop();
        Ok(path)
    }
}

fn shell_string(text: &str) -> Result<PWSTR> {
    unsafe { SHStrDupW(&windows::core::HSTRING::from(text)) }
}

fn item_path(item: &IShellItem) -> Result<OsString> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0 as *const c_void));
        Ok(path)
    }
}

impl ScanCommand_Impl {
    /// The clicked item, or the open folder when the empty background was clicked.
    fn target(&self, items: Option<&IShellItemArray>) -> Result<OsString> {
        if let Some(items) = items {
            if unsafe { items.GetCount() }.unwrap_or(0) > 0 {
                return item_path(&unsafe { items.GetItemAt(0) }?);
            }
        }
        let site = self.site.lock().ok().and_then(|site| site.clone());
        let provider: IServiceProvider = site.ok_or(E_FAIL)?.cast()?;
        let view: IFolderView = unsafe { provider.QueryService(&IFolderView::IID) }?;
        item_path(&unsafe { view.GetFolder::<IShellItem>() }?)
    }
}

impl IExplorerCommand_Impl for ScanCommand_Impl {
    fn GetTitle(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        shell_string("LidPush — Scan this project")
    }
    fn GetIcon(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        shell_string(&format!("{},0", install_dir()?.join("lidpush.exe").display()))
    }
    fn GetToolTip(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_COMMAND)
    }
    fn GetState(&self, _: Option<&IShellItemArray>, _: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }
    fn Invoke(&self, items: Option<&IShellItemArray>, _: Option<&IBindCtx>) -> Result<()> {
        std::process::Command::new(install_dir()?.join("lidpush.exe"))
            .arg("--scan-path")
            .arg(self.target(items)?)
            .spawn()
            .map_err(|_| E_FAIL)?;
        Ok(())
    }
    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

impl IObjectWithSite_Impl for ScanCommand_Impl {
    fn SetSite(&self, site: Option<&windows::core::IUnknown>) -> Result<()> {
        *self.site.lock().map_err(|_| E_FAIL)? = site.cloned();
        Ok(())
    }
    fn GetSite(&self, riid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        let site = self.site.lock().map_err(|_| E_FAIL)?.clone().ok_or(E_FAIL)?;
        unsafe { site.query(riid, out).ok() }
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&windows::core::IUnknown>,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExplorerCommand = ScanCommand::default().into();
        unsafe { command.query(riid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    riid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || *clsid != CLSID_COMMAND {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    factory.query(riid, out)
}

#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Stay loaded; the surrogate process exits on its own.
    S_FALSE
}
