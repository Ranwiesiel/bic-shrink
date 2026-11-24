//! Frozen JSON contract types shared by the CLI, GUI and shell integrations.
//!
//! These live in `bic-core` so the job runner can build reports without
//! depending on `bic-ipc` (which already depends on `bic-core`). `bic-ipc`
//! re-exports every type here, so `bic_ipc::JobReport` and friends remain
//! source-compatible for contract consumers.

use serde::{Deserialize, Serialize};

use crate::policy::Class;

pub const SCHEMA: u32 = 1;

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
#[serde(rename_all = "snake_case")]
pub enum PolicyChoice {
    Auto,
    Document,
    Photo,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Params {
    pub tier: Option<u8>,
    pub quality: Option<u8>,
    pub scale: Option<f32>,
    pub dpi: Option<u32>,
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
