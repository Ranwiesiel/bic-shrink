use std::cell::RefCell;

use windows::core::{implement, ComObject, Interface, Ref, Result, BOOL, GUID, PWSTR};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray,
    ECF_HASSUBCOMMANDS, ECS_ENABLED,
};

use crate::enumerator::CommandEnum;
use crate::object_created;
use crate::object_destroyed;
use crate::verb::{spec, VerbKey};

/// One COM class parameterized by a verb key. The root owns the child tree;
/// every child is a plain leaf command.
#[implement(IExplorerCommand)]
pub struct ExplorerCommand {
    pub(crate) verb: VerbKey,
    clsid: GUID,
    /// Cached `(IShellItemArray pointer, state)` pair. `GetState` is hot and
    /// must never touch the filesystem or read configuration.
    pub(crate) state: RefCell<Option<(usize, u32)>>,
}

impl ExplorerCommand {
    pub fn new(verb: VerbKey, clsid: GUID) -> Self {
        object_created();
        Self {
            verb,
            clsid,
            state: RefCell::new(None),
        }
    }
}

impl Drop for ExplorerCommand {
    fn drop(&mut self) {
        object_destroyed();
    }
}

impl IExplorerCommand_Impl for ExplorerCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        crate::alloc_pwstr(spec(self.verb).title)
    }

    fn GetIcon(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        let icon = crate::module_dir().join("bic-gui.exe");
        crate::alloc_pwstr(&format!("{},-101", icon.to_string_lossy()))
    }

    fn GetToolTip(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(self.clsid)
    }

    fn GetState(&self, psiitemarray: Ref<IShellItemArray>, _foktobeslow: BOOL) -> Result<u32> {
        let pointer = if psiitemarray.is_null() {
            0
        } else {
            psiitemarray.ok()?.as_raw() as usize
        };
        if let Some((cached_pointer, cached_state)) = *self.state.borrow() {
            if cached_pointer == pointer {
                return Ok(cached_state);
            }
        }

        let state = ECS_ENABLED.0 as u32;
        *self.state.borrow_mut() = Some((pointer, state));
        Ok(state)
    }

    // Placeholder for Task 4's collect/write/spawn flow.
    fn Invoke(&self, _psiitemarray: Ref<IShellItemArray>, _pbc: Ref<IBindCtx>) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(if self.verb == VerbKey::Root {
            ECF_HASSUBCOMMANDS.0 as u32
        } else {
            0
        })
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        if self.verb != VerbKey::Root {
            return Err(E_NOTIMPL.into());
        }
        Ok(ComObject::new(CommandEnum::new(0, self.clsid)).into_interface())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enumerator::CommandEnum;
    use crate::verb::{CHILDREN, DEV_CLSID};
    use crate::{read_and_free, test_serial};
    use windows::core::{ComObject, Interface};
    use windows::Win32::Foundation::E_NOTIMPL;
    use windows::Win32::UI::Shell::{IShellItemArray, ECF_HASSUBCOMMANDS};

    fn child(key: VerbKey) -> IExplorerCommand {
        ComObject::new(ExplorerCommand::new(key, DEV_CLSID)).into_interface()
    }

    #[test]
    fn root_exposes_subcommands_and_title() {
        let _guard = test_serial();
        let root = child(VerbKey::Root);
        let flags = unsafe { root.GetFlags().unwrap() };
        assert_ne!(flags & ECF_HASSUBCOMMANDS.0 as u32, 0);
        let title = unsafe { read_and_free(root.GetTitle(None::<&IShellItemArray>).unwrap()) };
        assert_eq!(title, "Built-in Compress");
        assert!(unsafe { root.EnumSubCommands().is_ok() });
    }

    #[test]
    fn children_have_zero_flags_stable_guid_and_no_subcommands() {
        let _guard = test_serial();
        for key in CHILDREN {
            let command = child(key);
            assert_eq!(unsafe { command.GetFlags().unwrap() }, 0);
            assert_eq!(unsafe { command.GetCanonicalName().unwrap() }, DEV_CLSID);

            let error = unsafe { command.EnumSubCommands().unwrap_err() };
            assert_eq!(error.code(), E_NOTIMPL);

            let tooltip = unsafe { command.GetToolTip(None::<&IShellItemArray>).unwrap_err() };
            assert_eq!(tooltip.code(), E_NOTIMPL);
        }
    }

    #[test]
    fn get_state_caches_on_array_pointer() {
        let _guard = test_serial();
        // A live COM pointer used only as an identity token; GetState never
        // calls methods on it, so no real IShellItemArray is needed here.
        let placeholder: IEnumExplorerCommand =
            ComObject::new(CommandEnum::new(0, DEV_CLSID)).into_interface();
        let pointer = placeholder.as_raw();
        let array: &IShellItemArray = unsafe { &*(pointer as *const IShellItemArray) };

        let object = ComObject::new(ExplorerCommand::new(VerbKey::To500Kb, DEV_CLSID));
        let command: IExplorerCommand = object.to_interface();

        let first = unsafe { command.GetState(Some(array), false).unwrap() };
        let second = unsafe { command.GetState(Some(array), false).unwrap() };
        assert_eq!(first, ECS_ENABLED.0 as u32);
        assert_eq!(second, first);
        assert_eq!(
            *object.get().state.borrow(),
            Some((array.as_raw() as usize, ECS_ENABLED.0 as u32))
        );
    }

    #[test]
    fn get_icon_points_at_gui_resource() {
        let _guard = test_serial();
        let command = child(VerbKey::Custom);
        let icon = unsafe { read_and_free(command.GetIcon(None::<&IShellItemArray>).unwrap()) };
        assert!(
            icon.ends_with("bic-gui.exe,-101"),
            "unexpected icon: {icon}"
        );
    }
}
