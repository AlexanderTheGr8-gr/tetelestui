//! Windows Shell recycling, without a permanent-delete fallback.
//!
//! IFileOperation is used instead of SHFileOperation because only the former
//! accepts FOFX_RECYCLEONDELETE. Keep the COM objects on their creating thread.
use super::*;
use std::{
    ffi::c_void,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    ptr::{NonNull, null_mut},
};

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_FILE_OPERATION: Guid = Guid {
    data1: 0x3ad05575,
    data2: 0x8857,
    data3: 0x4850,
    data4: [0x92, 0x77, 0x11, 0xb8, 0x5b, 0xdb, 0x8e, 0x09],
};
const IID_FILE_OPERATION: Guid = Guid {
    data1: 0x947aab5f,
    data2: 0x0a5c,
    data3: 0x4c13,
    data4: [0xb4, 0xd6, 0x4b, 0xf7, 0x83, 0x6f, 0xc9, 0xf8],
};
const IID_SHELL_ITEM: Guid = Guid {
    data1: 0x43826d1e,
    data2: 0xe718,
    data3: 0x42ee,
    data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
};

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        clsid: *const Guid,
        outer: *mut c_void,
        context: u32,
        iid: *const Guid,
        result: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        binding: *mut c_void,
        iid: *const Guid,
        result: *mut *mut c_void,
    ) -> i32;
}

// Layout follows IUnknown and IFileOperation in shobjidl_core.h. Unused
// methods occupy their original pointer-sized slots; they are never called.
#[repr(C)]
struct UnknownVtable {
    query_interface: *const c_void,
    add_ref: *const c_void,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct FileOperationVtable {
    unknown: UnknownVtable,
    advise_unadvise: [*const c_void; 2],
    set_flags: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    before_delete: [*const c_void; 12],
    delete_item: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
    delete_items_new_item: [*const c_void; 2],
    perform: unsafe extern "system" fn(*mut c_void) -> i32,
    aborted: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
}

fn check_hr(result: i32, context: &str) -> Result<()> {
    if result < 0 {
        bail!("{context}: HRESULT 0x{:08X}", result as u32);
    }
    Ok(())
}

struct Apartment;
impl Apartment {
    fn initialize() -> Result<Self> {
        // SAFETY: initializes this thread's COM apartment, balanced in Drop.
        check_hr(
            unsafe { CoInitializeEx(null_mut(), 2) },
            "COM initialization",
        )?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: exactly balances a successful initialization on this thread.
        unsafe { CoUninitialize() };
    }
}

struct ComPtr(NonNull<c_void>);
impl ComPtr {
    fn from_result(result: i32, pointer: *mut c_void, context: &str) -> Result<Self> {
        check_hr(result, context)?;
        Ok(Self(
            NonNull::new(pointer).context("COM returned a null interface")?,
        ))
    }
    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }
    /// SAFETY: T must be the vtable for the actual interface, or its IUnknown prefix.
    unsafe fn vtable<T>(&self) -> &T {
        unsafe { &**self.raw().cast::<*const T>() }
    }
}
impl Drop for ComPtr {
    fn drop(&mut self) {
        // SAFETY: every COM interface starts with IUnknown; this owns one reference.
        unsafe { (self.vtable::<UnknownVtable>().release)(self.raw()) };
    }
}

fn shell_item(path: &Path) -> Result<ComPtr> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        bail!("path contains NUL");
    }
    wide.push(0);
    let mut result = null_mut();
    // SAFETY: NUL-terminated path, valid IID and writable output interface pointer.
    let hr = unsafe {
        SHCreateItemFromParsingName(wide.as_ptr(), null_mut(), &IID_SHELL_ITEM, &mut result)
    };
    ComPtr::from_result(hr, result, "open Shell item")
}

pub(super) fn trash(path: &Path) -> Result<()> {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const FOF_SILENT: u32 = 0x0004;
    const FOF_ALLOWUNDO: u32 = 0x0040;
    const FOF_NOERRORUI: u32 = 0x0400;
    const FOF_NO_CONNECTED_ELEMENTS: u32 = 0x2000;
    const FOF_WANTNUKEWARNING: u32 = 0x4000;
    const FOFX_RECYCLEONDELETE: u32 = 0x0008_0000;
    const FOFX_EARLYFAILURE: u32 = 0x0010_0000;
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        bail!("recycling reparse points is not supported");
    }
    let resolved = fs::canonicalize(path)?;
    if !matches!(resolved.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        bail!("recycling requires a local drive path");
    }
    if resolved.parent().is_none() {
        bail!("refusing to recycle a filesystem root");
    }
    let _apartment = Apartment::initialize()?;
    let item = shell_item(path)?;
    let mut result = null_mut();
    // SAFETY: the FileOperation CLSID/IID describe the interface used below.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_FILE_OPERATION,
            null_mut(),
            1,
            &IID_FILE_OPERATION,
            &mut result,
        )
    };
    let operation = ComPtr::from_result(hr, result, "create Shell file operation")?;
    // SAFETY: operation was obtained using IID_IFileOperation, item using
    // IID_IShellItem. Both remain alive through all synchronous calls.
    unsafe {
        let table = operation.vtable::<FileOperationVtable>();
        let flags = FOF_SILENT
            | FOF_ALLOWUNDO
            | FOF_NOERRORUI
            | FOF_NO_CONNECTED_ELEMENTS
            | FOF_WANTNUKEWARNING
            | FOFX_RECYCLEONDELETE
            | FOFX_EARLYFAILURE;
        // Never set FOF_NOCONFIRMATION: the Shell must not automatically
        // accept a permanent-deletion warning on an unsupported volume.
        check_hr(
            (table.set_flags)(operation.raw(), flags),
            "set recycle flags",
        )?;
        check_hr(
            (table.delete_item)(operation.raw(), item.raw(), null_mut()),
            "queue recycle",
        )?;
        check_hr((table.perform)(operation.raw()), "recycle item")?;
        let mut aborted = 0;
        check_hr(
            (table.aborted)(operation.raw(), &mut aborted),
            "check recycle result",
        )?;
        if aborted != 0 {
            bail!("Windows cancelled the recycle operation");
        }
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => bail!("recycle operation did not remove the original path"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_operation_vtable_has_the_windows_sdk_slots() {
        let slot = std::mem::size_of::<*const c_void>();
        assert_eq!(
            std::mem::offset_of!(FileOperationVtable, set_flags),
            5 * slot
        );
        assert_eq!(
            std::mem::offset_of!(FileOperationVtable, delete_item),
            18 * slot
        );
        assert_eq!(
            std::mem::offset_of!(FileOperationVtable, perform),
            21 * slot
        );
        assert_eq!(
            std::mem::offset_of!(FileOperationVtable, aborted),
            22 * slot
        );
    }
}
