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

    fn Invoke(&self, psiitemarray: Ref<IShellItemArray>, _pbc: Ref<IBindCtx>) -> Result<()> {
        // The root is a container with sentinel action/target; never render a
        // request for VerbKey::Root.
        if self.verb == VerbKey::Root {
            return Err(E_NOTIMPL.into());
        }

        let paths = crate::paths::collect_paths(psiitemarray.ok()?)?;
        if paths.is_empty() {
            // Nothing usable in the selection: no GUI launch, still S_OK.
            return Ok(());
        }

        let verb = spec(self.verb);
        let request = crate::request::RequestSpec {
            action: verb.action,
            target_bytes: verb.target_bytes,
            paths,
            show_custom_ui: verb.show_custom_ui,
        };
        let exe = crate::module_dir().join("bic-gui.exe");

        // Request writing and a real CreateProcessW dominate Invoke latency.
        // Neither needs the shell apartment, so queue both on a worker and let
        // the shell callback return as soon as the paths are collected. The
        // worker holds a server lock until the GUI has been launched.
        crate::spawn::spawn_request_deferred(exe, request);
        Ok(())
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
    fn invoke_with_500_paths_writes_one_request() {
        let _guard = test_serial();
        let _com = crate::paths::test_support::ComApartment::new();
        let before = crate::paths::test_support::request_files();

        let mut paths = Vec::with_capacity(500);
        for index in 0..500 {
            paths.push(crate::paths::test_support::unique_temp_file(&format!(
                "sel{index:03}"
            )));
        }
        for path in &paths {
            std::fs::write(path, b"x").expect("source file");
        }
        let array = crate::paths::test_support::shell_item_array(&paths)
            .expect("real IShellItemArray with 500 items");

        let command: IExplorerCommand =
            ComObject::new(ExplorerCommand::new(VerbKey::To1Mb, DEV_CLSID)).into_interface();
        let _ = unsafe { command.Invoke(&array, None::<&IBindCtx>) };
        // The GUI launch is deferred; wait for the worker before inspecting
        // the command line or removing the request file.
        crate::spawn::wait_for_pending_spawns();

        let after = crate::paths::test_support::request_files();
        let created: Vec<_> = after.difference(&before).collect();
        assert_eq!(
            created.len(),
            1,
            "one Invoke must write exactly one request"
        );

        let text = std::fs::read_to_string(created[0]).expect("request must be readable");
        let value: serde_json::Value = serde_json::from_str(&text).expect("valid request JSON");
        assert_eq!(value["schema"], 1);
        assert_eq!(value["action"], "preset");
        assert_eq!(value["target_bytes"], 1_048_576);
        assert_eq!(value["policy"], "auto");
        assert_eq!(value["origin"], "win-shell");
        assert_eq!(value["paths"].as_array().expect("paths array").len(), 500);

        let command_line = crate::spawn::take_test_command_line().expect("spawn was attempted");
        assert!(command_line.contains("--request"));
        for path in &paths {
            assert!(
                !command_line.contains(&path.to_string_lossy().to_string()),
                "raw selected path reached argv: {path:?}"
            );
        }

        let _ = std::fs::remove_file(created[0]);
        for path in &paths {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn root_invoke_is_non_invokable() {
        let _guard = test_serial();
        let _com = crate::paths::test_support::ComApartment::new();
        let before = crate::paths::test_support::request_files();

        let command: IExplorerCommand =
            ComObject::new(ExplorerCommand::new(VerbKey::Root, DEV_CLSID)).into_interface();
        let error = unsafe { command.Invoke(None::<&IShellItemArray>, None::<&IBindCtx>) }
            .expect_err("root must refuse Invoke");
        assert_eq!(error.code(), E_NOTIMPL);
        assert_eq!(crate::paths::test_support::request_files(), before);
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
