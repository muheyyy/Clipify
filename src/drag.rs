use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoTaskMemFree, IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{OleInitialize, CF_HDROP, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{SHCreateDataObject, SHDoDragDrop, SHParseDisplayName, DROPFILES};

unsafe fn add_file_paths(data: &IDataObject, paths: &[PathBuf]) -> windows::core::Result<()> {
    let names: Vec<u16> = paths
        .iter()
        .flat_map(|p| p.as_os_str().encode_wide().chain(std::iter::once(0)))
        .chain(std::iter::once(0))
        .collect();
    let header_size = std::mem::size_of::<DROPFILES>();
    let bytes = header_size + names.len() * 2;
    let handle = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
    let ptr = GlobalLock(handle);
    if ptr.is_null() {
        return Err(windows::core::Error::from_win32());
    }
    let header = DROPFILES {
        pFiles: header_size as u32,
        fWide: true.into(),
        ..Default::default()
    };
    std::ptr::write_unaligned(ptr.cast::<DROPFILES>(), header);
    std::ptr::copy_nonoverlapping(
        names.as_ptr(),
        ptr.cast::<u8>().add(header_size).cast::<u16>(),
        names.len(),
    );
    let _ = GlobalUnlock(handle);
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0 as u32,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: handle },
        pUnkForRelease: std::mem::ManuallyDrop::new(None),
    };
    data.SetData(&format, &medium, true)?;
    data.QueryGetData(&format).ok()?;
    Ok(())
}

pub unsafe fn drag(hwnd: isize, paths: &[PathBuf]) -> windows::core::Result<()> {
    // WebView2 already initialised OLE on this thread; this is a no-op
    // (S_FALSE) then, and makes the call safe either way.
    OleInitialize(None)?;

    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        let w: Vec<u16> = p
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_ok()
            && !pidl.is_null()
        {
            pidls.push(pidl);
        }
    }
    let result = (|| {
        let items: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
        let data: IDataObject = SHCreateDataObject(None, Some(&items), None)?;
        add_file_paths(&data, paths)?;
        SHDoDragDrop(HWND(hwnd as *mut _), &data, None, DROPEFFECT_COPY)?;
        Ok(())
    })();
    for p in pidls {
        CoTaskMemFree(Some(p as *const _));
    }
    windows::Win32::System::Ole::OleUninitialize();
    result
}
