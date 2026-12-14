use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{implement, ComObject, Interface, Ref, BOOL, GUID, HRESULT};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOINTERFACE, E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::IExplorerCommand;

use crate::command::ExplorerCommand;
use crate::verb::{VerbKey, DEV_CLSID, RELEASE_CLSID};
use crate::{object_created, object_destroyed, server_lock, server_unlock, SERVER_LOCKS};

/// Standard DLL export: hands out a class factory for the stamped CLSID only.
///
/// # Safety
/// Caller must provide valid pointers per the COM `DllGetClassObject` contract.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || rclsid.is_null() || riid.is_null() {
        return E_POINTER;
    }
    // SAFETY: pointers validated non-null above; COM caller owns the out-parameter contract.
    unsafe {
        *ppv = null_mut();

        let clsid = *rclsid;
        if clsid != DEV_CLSID && clsid != RELEASE_CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        if *riid != <IClassFactory as Interface>::IID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }

        let factory: IClassFactory = ComObject::new(ClassFactory::new(clsid)).into_interface();
        *ppv = factory.into_raw();
        S_OK
    }
}

/// Standard DLL export: the surrogate may unload only when no object and no
/// server lock remains.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if crate::LIVE_OBJECTS.load(std::sync::atomic::Ordering::Acquire) == 0
        && SERVER_LOCKS.load(std::sync::atomic::Ordering::Acquire) == 0
    {
        S_OK
    } else {
        S_FALSE
    }
}

#[implement(IClassFactory)]
pub struct ClassFactory {
    clsid: GUID,
}

impl ClassFactory {
    pub fn new(clsid: GUID) -> Self {
        object_created();
        Self { clsid }
    }
}

impl Drop for ClassFactory {
    fn drop(&mut self) {
        object_destroyed();
    }
}

impl IClassFactory_Impl for ClassFactory_Impl {
    #[expect(
        clippy::not_unsafe_ptr_arg_deref,
        reason = "COM trait signature is fixed by windows-rs; raw pointers are dereferenced only inside an unsafe block"
    )]
    fn CreateInstance(
        &self,
        punkouter: Ref<windows::core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        unsafe {
            if ppvobject.is_null() || riid.is_null() {
                return Err(E_POINTER.into());
            }
            *ppvobject = null_mut();

            if !punkouter.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            if *riid != <IExplorerCommand as Interface>::IID {
                return Err(E_NOINTERFACE.into());
            }

            let command: IExplorerCommand =
                ComObject::new(ExplorerCommand::new(VerbKey::Root, self.clsid)).into_interface();
            *ppvobject = command.into_raw();
            Ok(())
        }
    }

    fn LockServer(&self, flock: BOOL) -> windows::core::Result<()> {
        if flock.as_bool() {
            server_lock();
        } else {
            server_unlock();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_and_free, test_serial};
    use windows::core::{IUnknown, Interface, GUID};
    use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, S_FALSE, S_OK};
    use windows::Win32::UI::Shell::{IShellItemArray, ECF_HASSUBCOMMANDS};

    unsafe fn factory_for(clsid: &GUID) -> IClassFactory {
        let mut raw = null_mut();
        let hr = DllGetClassObject(clsid, &<IClassFactory as Interface>::IID, &mut raw);
        assert_eq!(hr, S_OK);
        assert!(!raw.is_null());
        unsafe { IClassFactory::from_raw(raw) }
    }

    #[test]
    fn dll_get_class_object_accepts_stamped_clsids() {
        let _guard = test_serial();
        let dev = unsafe { factory_for(&DEV_CLSID) };
        drop(dev);
        assert_eq!(DllCanUnloadNow(), S_OK);

        let release = unsafe { factory_for(&RELEASE_CLSID) };
        drop(release);
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    #[test]
    fn dll_get_class_object_rejects_unknown_clsid() {
        let _guard = test_serial();
        let unknown = GUID::from_u128(0x11111111_2222_3333_4444_555555555555);
        let mut raw = null_mut();
        let hr =
            unsafe { DllGetClassObject(&unknown, &<IClassFactory as Interface>::IID, &mut raw) };
        assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE);
        assert!(raw.is_null());
    }

    #[test]
    fn dll_get_class_object_rejects_unknown_iid() {
        let _guard = test_serial();
        let unknown_iid = GUID::from_u128(0x22222222_3333_4444_5555_666666666666);
        let mut raw = null_mut();
        let hr = unsafe { DllGetClassObject(&DEV_CLSID, &unknown_iid, &mut raw) };
        assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE);
        assert!(raw.is_null());
    }

    #[test]
    fn can_unload_now_tracks_objects_and_locks() {
        let _guard = test_serial();
        assert_eq!(DllCanUnloadNow(), S_OK);

        let factory = unsafe { factory_for(&DEV_CLSID) };
        assert_eq!(DllCanUnloadNow(), S_FALSE);

        unsafe { factory.LockServer(true).unwrap() };
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_FALSE);

        let factory = unsafe { factory_for(&DEV_CLSID) };
        unsafe { factory.LockServer(false).unwrap() };
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    #[test]
    fn unmatched_unlock_does_not_pin_server_locked() {
        let _guard = test_serial();
        assert_eq!(DllCanUnloadNow(), S_OK);

        // Two unmatched unlock attempts must clamp at zero, not wrap negative.
        let factory = unsafe { factory_for(&DEV_CLSID) };
        unsafe { factory.LockServer(false).unwrap() };
        unsafe { factory.LockServer(false).unwrap() };
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_OK);

        // A real lock after the unmatched unlocks is still tracked correctly.
        let factory = unsafe { factory_for(&DEV_CLSID) };
        unsafe { factory.LockServer(true).unwrap() };
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let factory = unsafe { factory_for(&DEV_CLSID) };
        unsafe { factory.LockServer(false).unwrap() };
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    #[test]
    fn create_instance_yields_root_command() {
        let _guard = test_serial();
        let factory = unsafe { factory_for(&DEV_CLSID) };

        let root: IExplorerCommand = unsafe { factory.CreateInstance(None::<&IUnknown>).unwrap() };
        let flags = unsafe { root.GetFlags().unwrap() };
        assert_ne!(flags & ECF_HASSUBCOMMANDS.0 as u32, 0);

        let title = unsafe { read_and_free(root.GetTitle(None::<&IShellItemArray>).unwrap()) };
        assert_eq!(title, "Built-in Compress");
        assert!(unsafe { root.EnumSubCommands().is_ok() });
    }
}
