use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use bic_core::Class;

pub const SCHEMA: u32 = 1;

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
#[serde(rename_all = "snake_case")]
pub enum PolicyChoice {
    Auto,
    Document,
    Photo,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    WinShell,
    Nautilus,
    Direct,
    Cli,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct JobReport {
    pub schema: u32,
    pub started_at: String,
    pub duration_ms: u64,
    pub files: Vec<FileReport>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct FileReport {
    pub input: String,
    pub output: Option<String>,
    pub status: Status,
    pub in_bytes: u64,
    pub out_bytes: Option<u64>,
    pub target_bytes: u64,
    pub reached: bool,
    pub min_achievable_bytes: Option<u64>,
    pub policy: Class,
    pub params: Params,
    pub warnings: Vec<Warning>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Failed,
    Unreachable,
    Skipped,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Warning {
    SignatureInvalidated,
    Encrypted,
    AnimatedRefused,
    UnsupportedFormat,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Params {
    pub tier: Option<u8>,
    pub quality: Option<u8>,
    pub scale: Option<f32>,
    pub dpi: Option<u32>,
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

impl Default for Params {
    fn default() -> Self {
        Self {
            tier: None,
            quality: None,
            scale: None,
            dpi: None,
        }
    }
}
