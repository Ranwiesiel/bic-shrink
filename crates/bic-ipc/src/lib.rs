use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use bic_core::report::{FileReport, JobReport, Params, PolicyChoice, Status, Warning, SCHEMA};

pub use bic_core::Class;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Request {
    pub schema: u32,
    pub action: Action,
    pub target_bytes: u64,
    pub policy: PolicyChoice,
    pub paths: Vec<PathBuf>,
    pub origin: Origin,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Preset,
    Custom,
    MergePdf,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
// Spec §8.1 pins the wire values as `win-shell | nautilus | direct | cli`.
// `snake_case` emitted `win_shell`, so the spec's own request literal failed to
// deserialize — the same frozen-schema defect as `PolicyChoice`.
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    WinShell,
    Nautilus,
    Direct,
    Cli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaError(pub u32);

impl Request {
    pub fn check_schema(found: u32) -> Result<(), SchemaError> {
        if found == SCHEMA {
            Ok(())
        } else {
            Err(SchemaError(found))
        }
    }
}
