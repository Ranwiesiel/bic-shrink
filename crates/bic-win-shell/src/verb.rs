use windows::core::GUID;

/// Internal verb keys. The same values are the manifest `Verb Id` strings
/// (`bic.root`, `bic.to500kb`, `bic.to1mb`, `bic.to2mb`, `bic.custom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbKey {
    Root,
    To500Kb,
    To1Mb,
    To2Mb,
    Custom,
}

/// Static description of one verb. No I/O, no engine code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerbSpec {
    pub key: VerbKey,
    pub title: &'static str,
    pub target_bytes: u64,
    pub action: &'static str,
    pub show_custom_ui: bool,
}

/// The four children, in the exact order Explorer must enumerate them.
pub const CHILDREN: [VerbKey; 4] = [
    VerbKey::To500Kb,
    VerbKey::To1Mb,
    VerbKey::To2Mb,
    VerbKey::Custom,
];

/// Committed dev/release surrogate-server class IDs (plan §Global Constraints).
/// Stable constants: changing either requires re-registration and an Explorer restart.
pub const DEV_CLSID: GUID = GUID::from_u128(0xd6f1_97f4_302b_4bda_9c9b_bd63_00c9_19d3);
pub const RELEASE_CLSID: GUID = GUID::from_u128(0xcfe6_cc55_6cc5_4b21_a486_57a4_90f1_e122);

pub fn spec(key: VerbKey) -> VerbSpec {
    match key {
        VerbKey::Root => VerbSpec {
            key,
            title: "Built-in Compress",
            target_bytes: 0,
            action: "",
            show_custom_ui: false,
        },
        VerbKey::To500Kb => VerbSpec {
            key,
            title: "To 500 KB",
            target_bytes: 512_000,
            action: "preset",
            show_custom_ui: false,
        },
        VerbKey::To1Mb => VerbSpec {
            key,
            title: "To 1 MB",
            target_bytes: 1_048_576,
            action: "preset",
            show_custom_ui: false,
        },
        VerbKey::To2Mb => VerbSpec {
            key,
            title: "To 2 MB",
            target_bytes: 2_097_152,
            action: "preset",
            show_custom_ui: false,
        },
        VerbKey::Custom => VerbSpec {
            key,
            title: "Custom\u{2026}",
            target_bytes: 1_048_576,
            action: "custom",
            show_custom_ui: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_targets_and_titles() {
        assert_eq!(spec(VerbKey::To500Kb).target_bytes, 512_000);
        assert_eq!(spec(VerbKey::To1Mb).target_bytes, 1_048_576);
        assert_eq!(spec(VerbKey::To2Mb).target_bytes, 2_097_152);
        assert_eq!(spec(VerbKey::Custom).target_bytes, 1_048_576);

        assert_eq!(spec(VerbKey::Root).title, "Built-in Compress");
        assert_eq!(spec(VerbKey::To500Kb).title, "To 500 KB");
        assert_eq!(spec(VerbKey::To1Mb).title, "To 1 MB");
        assert_eq!(spec(VerbKey::To2Mb).title, "To 2 MB");
        assert_eq!(spec(VerbKey::Custom).title, "Custom\u{2026}");
    }

    #[test]
    fn children_order_actions_and_flags() {
        assert_eq!(
            CHILDREN,
            [
                VerbKey::To500Kb,
                VerbKey::To1Mb,
                VerbKey::To2Mb,
                VerbKey::Custom
            ]
        );
        for key in CHILDREN {
            assert_eq!(spec(key).key, key);
        }
        assert_eq!(spec(VerbKey::To500Kb).action, "preset");
        assert_eq!(spec(VerbKey::To1Mb).action, "preset");
        assert_eq!(spec(VerbKey::To2Mb).action, "preset");
        assert_eq!(spec(VerbKey::Custom).action, "custom");
        assert!(!spec(VerbKey::To500Kb).show_custom_ui);
        assert!(!spec(VerbKey::To1Mb).show_custom_ui);
        assert!(!spec(VerbKey::To2Mb).show_custom_ui);
        assert!(spec(VerbKey::Custom).show_custom_ui);
    }

    #[test]
    fn clsid_constants_match_committed_guids() {
        assert_eq!(
            DEV_CLSID.to_u128(),
            0xd6f1_97f4_302b_4bda_9c9b_bd63_00c9_19d3u128
        );
        assert_eq!(
            RELEASE_CLSID.to_u128(),
            0xcfe6_cc55_6cc5_4b21_a486_57a4_90f1_e122u128
        );
    }
}
