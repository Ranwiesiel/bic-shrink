use std::path::PathBuf;

use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};

pub use bic_core::report::{FileReport, JobReport, Params, PolicyChoice, Status, Warning, SCHEMA};

pub use bic_core::Class;

pub mod instance;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Request {
    pub schema: u32,
    pub action: Action,
    pub target_bytes: u64,
    pub policy: PolicyChoice,
    pub paths: Vec<PathBuf>,
    pub origin: Origin,
    /// R5: additive, optional opt-in for the full GUI. Old callers omit it and
    /// keep their unattended behaviour; `SCHEMA` stays 1.
    #[serde(default)]
    pub show_custom_ui: bool,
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

/// `k`/`kb` and `m`/`mb` are binary multiples (1024 and 1_048_576); a bare
/// number is a byte count. Spacing is insignificant and `,` == `.`.
pub fn parse_target(s: &str) -> anyhow::Result<u64> {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    let (number, multiplier) = if let Some(rest) = lower.strip_suffix("kb") {
        (&compact[..rest.len()], 1024)
    } else if let Some(rest) = lower.strip_suffix("mb") {
        (&compact[..rest.len()], 1024 * 1024)
    } else if let Some(rest) = lower.strip_suffix('k') {
        (&compact[..rest.len()], 1024)
    } else if let Some(rest) = lower.strip_suffix('m') {
        (&compact[..rest.len()], 1024 * 1024)
    } else {
        (compact.as_str(), 1)
    };

    let decimal = number.replace(',', ".");
    let bytes =
        decimal_value(&decimal, multiplier).ok_or_else(|| anyhow!("invalid target: {s:?}"))?;
    if bytes < 10_000 {
        bail!("target must be at least 10 KB (got {bytes} bytes)");
    }
    Ok(bytes)
}

/// Exact decimal conversion with round-to-nearest; avoids float drift on
/// fractional sizes such as `1,5 MB`.
fn decimal_value(decimal: &str, multiplier: u64) -> Option<u64> {
    if decimal.is_empty() {
        return None;
    }
    let (whole, frac) = match decimal.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (decimal, None),
    };
    if !whole.is_empty() && !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let base = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().ok()?
    };
    let mut value = base.checked_mul(multiplier)?;
    if let Some(frac) = frac {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        // Beyond 18 digits the discarded contribution is far below one byte.
        let keep = frac.len().min(18);
        let digits = frac[..keep].parse::<u128>().ok()?;
        let scale = 10u128.pow(keep as u32);
        let extra = (digits * multiplier as u128 + scale / 2) / scale;
        value = value.checked_add(extra as u64)?;
    }
    Some(value)
}
