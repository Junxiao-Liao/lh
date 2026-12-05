pub struct OfficialExtension {
    pub name: &'static str,
    pub manifest: &'static str,
    pub entry: Option<&'static str>,
}

pub(super) const LEGACY_SEEDED_EXTENSIONS: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "web_fetch",
    "web_search",
];

pub(super) const LEGACY_OFFICIAL_HASHES: &[(&str, &str)] = &[
    (
        "agy",
        "e21300c3ffeda6de71630999a77cf55289c54dc762831b186ac89fbba340cbf0",
    ),
    (
        "anthropic",
        "31ee39c3ccabb3cbfd3a23acee2b4b749c349126f5893a51867bda3a5070e88c",
    ),
    (
        "claude",
        "ea6b29db7001cb742000edd964db9022994ce50d626fb17fc07c18f96ecf3b74",
    ),
    (
        "codex",
        "d8e9f977ab7e59c030dd56c7735033cbafb05a6b9169354e6b67a43e591f2285",
    ),
    (
        "gemini",
        "3f8726b473286fea6da01b5ba1ba67a14eafa602751aa5ae9fb9a731f41e3a7c",
    ),
    (
        "openai",
        "7e788bf4e76a72bbe4d32c9d39b06c726e4f1e05694b1280d13595b9facfa4cb",
    ),
    (
        "openrouter",
        "b3330fdf342ac0f7a1950240f5fd822648455f09359852e82577c4090358502f",
    ),
    (
        "web_fetch",
        "0069778e1799033fc8e6d9ec3a5bc314f2b91139b962555ede2681fce0b45902",
    ),
    (
        "web_search",
        "89d3eaab5cc23400650e208e38e52cac4975676d9ee746d46c03b42f5504c4ba",
    ),
];

pub const OFFICIAL_EXTENSIONS: &[OfficialExtension] = &[
    OfficialExtension {
        name: "openrouter",
        manifest: include_str!("../../../extensions/openrouter/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "openai",
        manifest: include_str!("../../../extensions/openai/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "anthropic",
        manifest: include_str!("../../../extensions/anthropic/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "gemini",
        manifest: include_str!("../../../extensions/gemini/extension.toml"),
        entry: Some(include_str!("../../../extensions/gemini/main.lua")),
    },
    OfficialExtension {
        name: "web_fetch",
        manifest: include_str!("../../../extensions/web_fetch/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_fetch/main.lua")),
    },
    OfficialExtension {
        name: "web_search",
        manifest: include_str!("../../../extensions/web_search/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_search/main.lua")),
    },
    OfficialExtension {
        name: "claude",
        manifest: include_str!("../../../extensions/claude/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "codex",
        manifest: include_str!("../../../extensions/codex/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "agy",
        manifest: include_str!("../../../extensions/agy/extension.toml"),
        entry: None,
    },
];

pub(super) fn is_legacy_hash(name: &str, disk_hash: Option<&str>) -> bool {
    let Some(hash) = disk_hash else {
        return false;
    };
    LEGACY_OFFICIAL_HASHES
        .iter()
        .any(|(ext_name, legacy_hash)| *ext_name == name && *legacy_hash == hash)
}
