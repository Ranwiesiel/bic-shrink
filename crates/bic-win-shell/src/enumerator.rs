use std::cell::Cell;

use windows::core::HRESULT;
use windows::core::{implement, ComObject, Error, GUID};
use windows::Win32::Foundation::{E_POINTER, S_FALSE, S_OK};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand,
};

use crate::command::ExplorerCommand;
use crate::object_created;
use crate::object_destroyed;
use crate::verb::{VerbKey, CHILDREN};

/// Enumerates the four leaf commands in the fixed Task 2 order.
#[implement(IEnumExplorerCommand)]
pub struct CommandEnum {
    index: Cell<usize>,
    clsid: GUID,
}

impl CommandEnum {
    pub fn new(index: usize, clsid: GUID) -> Self {
        object_created();
        Self {
            index: Cell::new(index),
            clsid,
        }
    }
}

impl Drop for CommandEnum {
    fn drop(&mut self) {
        object_destroyed();
    }
}

impl IEnumExplorerCommand_Impl for CommandEnum_Impl {
    #[expect(
        clippy::not_unsafe_ptr_arg_deref,
        reason = "COM trait signature is fixed by windows-rs; raw pointers are dereferenced only inside an unsafe block"
    )]
    fn Next(
        &self,
        celt: u32,
        puicommand: *mut Option<IExplorerCommand>,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        unsafe {
            if puicommand.is_null() || (celt > 1 && pceltfetched.is_null()) {
                return E_POINTER;
            }

            let mut fetched = 0u32;
            while fetched < celt && self.index.get() < CHILDREN.len() {
                let key: VerbKey = CHILDREN[self.index.get()];
                self.index.set(self.index.get() + 1);
                let command: IExplorerCommand =
                    ComObject::new(ExplorerCommand::new(key, self.clsid)).into_interface();
                std::ptr::write(puicommand.add(fetched as usize), Some(command));
                fetched += 1;
            }
            if !pceltfetched.is_null() {
                *pceltfetched = fetched;
            }
            if fetched == celt {
                S_OK
            } else {
                S_FALSE
            }
        }
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        let target = self.index.get().saturating_add(celt as usize);
        if target > CHILDREN.len() {
            self.index.set(CHILDREN.len());
            return Err(Error::from_hresult(S_FALSE));
        }
        self.index.set(target);
        Ok(())
    }

    fn Reset(&self) -> windows::core::Result<()> {
        self.index.set(0);
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Ok(ComObject::new(CommandEnum::new(self.index.get(), self.clsid)).into_interface())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verb::DEV_CLSID;
    use crate::{read_and_free, test_serial};
    use windows::core::ComObject;
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::UI::Shell::IShellItemArray;

    #[test]
    fn enumerates_four_children_in_order() {
        let _guard = test_serial();
        let enumerator: IEnumExplorerCommand =
            ComObject::new(CommandEnum::new(0, DEV_CLSID)).into_interface();

        let mut items = [None, None, None, None];
        let mut fetched = 0u32;
        let hr = unsafe { enumerator.Next(&mut items, Some(&mut fetched)) };
        assert_eq!(hr, S_OK);
        assert_eq!(fetched, 4);

        let mut titles = Vec::new();
        for item in items.iter() {
            let command = item.as_ref().expect("child command must be present");
            let title =
                unsafe { read_and_free(command.GetTitle(None::<&IShellItemArray>).unwrap()) };
            titles.push(title);
        }
        assert_eq!(
            titles,
            ["To 500 KB", "To 1 MB", "To 2 MB", "Custom\u{2026}"]
        );

        let mut tail = [None];
        let mut fetched = 0u32;
        let hr = unsafe { enumerator.Next(&mut tail, Some(&mut fetched)) };
        assert_eq!(hr, S_FALSE);
        assert_eq!(fetched, 0);
    }

    #[test]
    fn skip_reset_and_clone_preserve_position() {
        let _guard = test_serial();
        let enumerator: IEnumExplorerCommand =
            ComObject::new(CommandEnum::new(0, DEV_CLSID)).into_interface();

        unsafe { enumerator.Skip(2).unwrap() };
        let clone = unsafe { enumerator.Clone().unwrap() };

        let mut items = [None];
        let mut fetched = 0u32;
        assert_eq!(unsafe { clone.Next(&mut items, Some(&mut fetched)) }, S_OK);
        assert_eq!(fetched, 1);
        let title = unsafe {
            read_and_free(
                items[0]
                    .as_ref()
                    .unwrap()
                    .GetTitle(None::<&IShellItemArray>)
                    .unwrap(),
            )
        };
        assert_eq!(title, "To 2 MB");

        unsafe { enumerator.Reset().unwrap() };
        items = [None]; // Next writes into the slots; clear the previous result.
        fetched = 0;
        assert_eq!(
            unsafe { enumerator.Next(&mut items, Some(&mut fetched)) },
            S_OK
        );
        let title = unsafe {
            read_and_free(
                items[0]
                    .as_ref()
                    .unwrap()
                    .GetTitle(None::<&IShellItemArray>)
                    .unwrap(),
            )
        };
        assert_eq!(title, "To 500 KB");
    }
}
