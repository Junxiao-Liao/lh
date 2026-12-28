pub struct OfficialExtension {
    pub name: &'static str,
    pub manifest: &'static str,
    pub entry: Option<&'static str>,
}

const fn provider(name: &'static str, manifest: &'static str) -> OfficialExtension {
    OfficialExtension {
        name,
        manifest,
        entry: None,
    }
}

pub(super) const LEGACY_SEEDED_EXTENSIONS: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "web_fetch",
    "web_search",
    "web_read",
];

pub(super) const LEGACY_OFFICIAL_HASHES: &[(&str, &str)] = &[
    (
        "anthropic",
        "31ee39c3ccabb3cbfd3a23acee2b4b749c349126f5893a51867bda3a5070e88c",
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
    provider(
        "alibaba",
        include_str!("../../../extensions/alibaba/extension.toml"),
    ),
    provider(
        "alibaba-cn",
        include_str!("../../../extensions/alibaba-cn/extension.toml"),
    ),
    provider(
        "baseten",
        include_str!("../../../extensions/baseten/extension.toml"),
    ),
    provider(
        "cerebras",
        include_str!("../../../extensions/cerebras/extension.toml"),
    ),
    provider(
        "chutes",
        include_str!("../../../extensions/chutes/extension.toml"),
    ),
    provider(
        "deepinfra",
        include_str!("../../../extensions/deepinfra/extension.toml"),
    ),
    provider(
        "deepseek",
        include_str!("../../../extensions/deepseek/extension.toml"),
    ),
    provider(
        "fireworks-ai",
        include_str!("../../../extensions/fireworks-ai/extension.toml"),
    ),
    provider(
        "groq",
        include_str!("../../../extensions/groq/extension.toml"),
    ),
    provider(
        "huggingface",
        include_str!("../../../extensions/huggingface/extension.toml"),
    ),
    provider(
        "minimax",
        include_str!("../../../extensions/minimax/extension.toml"),
    ),
    provider(
        "minimax-cn",
        include_str!("../../../extensions/minimax-cn/extension.toml"),
    ),
    provider(
        "mistral",
        include_str!("../../../extensions/mistral/extension.toml"),
    ),
    provider(
        "moonshotai",
        include_str!("../../../extensions/moonshotai/extension.toml"),
    ),
    provider(
        "moonshotai-cn",
        include_str!("../../../extensions/moonshotai-cn/extension.toml"),
    ),
    provider(
        "nebius",
        include_str!("../../../extensions/nebius/extension.toml"),
    ),
    provider(
        "novita-ai",
        include_str!("../../../extensions/novita-ai/extension.toml"),
    ),
    provider(
        "nvidia",
        include_str!("../../../extensions/nvidia/extension.toml"),
    ),
    provider(
        "ollama-cloud",
        include_str!("../../../extensions/ollama-cloud/extension.toml"),
    ),
    provider(
        "opencode",
        include_str!("../../../extensions/opencode/extension.toml"),
    ),
    provider(
        "sambanova",
        include_str!("../../../extensions/sambanova/extension.toml"),
    ),
    provider(
        "siliconflow",
        include_str!("../../../extensions/siliconflow/extension.toml"),
    ),
    provider(
        "siliconflow-cn",
        include_str!("../../../extensions/siliconflow-cn/extension.toml"),
    ),
    provider(
        "stepfun",
        include_str!("../../../extensions/stepfun/extension.toml"),
    ),
    provider(
        "tencent-tokenhub",
        include_str!("../../../extensions/tencent-tokenhub/extension.toml"),
    ),
    provider(
        "togetherai",
        include_str!("../../../extensions/togetherai/extension.toml"),
    ),
    provider(
        "vercel",
        include_str!("../../../extensions/vercel/extension.toml"),
    ),
    provider(
        "volcengine",
        include_str!("../../../extensions/volcengine/extension.toml"),
    ),
    provider(
        "xai",
        include_str!("../../../extensions/xai/extension.toml"),
    ),
    provider(
        "xiaomi",
        include_str!("../../../extensions/xiaomi/extension.toml"),
    ),
    provider(
        "zai",
        include_str!("../../../extensions/zai/extension.toml"),
    ),
    provider(
        "zai-coding-plan",
        include_str!("../../../extensions/zai-coding-plan/extension.toml"),
    ),
    provider(
        "zhipuai",
        include_str!("../../../extensions/zhipuai/extension.toml"),
    ),
    OfficialExtension {
        name: "mcp",
        manifest: include_str!("../../../extensions/mcp/extension.toml"),
        entry: Some(include_str!("../../../extensions/mcp/main.lua")),
    },
    OfficialExtension {
        name: "web_fetch",
        manifest: include_str!("../../../extensions/web_fetch/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_fetch/main.lua")),
    },
    OfficialExtension {
        name: "web_search",
        manifest: include_str!("../../../extensions/web_search/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/free_services.lua"),
            include_str!("../../../extensions/web_search/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_tavily",
        manifest: include_str!("../../../extensions/search_tavily/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_tavily/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_exa",
        manifest: include_str!("../../../extensions/search_exa/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_exa/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_brave",
        manifest: include_str!("../../../extensions/search_brave/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_brave/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_serper",
        manifest: include_str!("../../../extensions/search_serper/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_serper/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_firecrawl",
        manifest: include_str!("../../../extensions/search_firecrawl/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_firecrawl/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_linkup",
        manifest: include_str!("../../../extensions/search_linkup/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_linkup/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_parallel",
        manifest: include_str!("../../../extensions/search_parallel/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_parallel/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_perplexity",
        manifest: include_str!("../../../extensions/search_perplexity/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_perplexity/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_you",
        manifest: include_str!("../../../extensions/search_you/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_you/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_deepseek",
        manifest: include_str!("../../../extensions/search_deepseek/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/keyed_search.lua"),
            include_str!("../../../extensions/search_deepseek/main.lua")
        )),
    },
    OfficialExtension {
        name: "fetch_deepseek",
        manifest: include_str!("../../../extensions/fetch_deepseek/extension.toml"),
        entry: Some(include_str!("../../../extensions/fetch_deepseek/main.lua")),
    },
    OfficialExtension {
        name: "web_read",
        manifest: include_str!("../../../extensions/web_read/extension.toml"),
        entry: Some(concat!(
            include_str!("../../../extensions/shared/free_services.lua"),
            include_str!("../../../extensions/web_read/main.lua")
        )),
    },
    OfficialExtension {
        name: "search_searxng",
        manifest: include_str!("../../../extensions/search_searxng/extension.toml"),
        entry: Some(include_str!("../../../extensions/search_searxng/main.lua")),
    },
    OfficialExtension {
        name: "search_openserp",
        manifest: include_str!("../../../extensions/search_openserp/extension.toml"),
        entry: Some(include_str!("../../../extensions/search_openserp/main.lua")),
    },
    OfficialExtension {
        name: "search_ddgs",
        manifest: include_str!("../../../extensions/search_ddgs/extension.toml"),
        entry: Some(include_str!("../../../extensions/search_ddgs/main.lua")),
    },
    OfficialExtension {
        name: "fetch_trafilatura",
        manifest: include_str!("../../../extensions/fetch_trafilatura/extension.toml"),
        entry: Some(include_str!(
            "../../../extensions/fetch_trafilatura/main.lua"
        )),
    },
    OfficialExtension {
        name: "fetch_scrapling",
        manifest: include_str!("../../../extensions/fetch_scrapling/extension.toml"),
        entry: Some(include_str!("../../../extensions/fetch_scrapling/main.lua")),
    },
    OfficialExtension {
        name: "fetch_crawl4ai",
        manifest: include_str!("../../../extensions/fetch_crawl4ai/extension.toml"),
        entry: Some(include_str!("../../../extensions/fetch_crawl4ai/main.lua")),
    },
    OfficialExtension {
        name: "fetch_firecrawl",
        manifest: include_str!("../../../extensions/fetch_firecrawl/extension.toml"),
        entry: Some(include_str!("../../../extensions/fetch_firecrawl/main.lua")),
    },
    OfficialExtension {
        name: "web_searxncrawl",
        manifest: include_str!("../../../extensions/web_searxncrawl/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_searxncrawl/main.lua")),
    },
    OfficialExtension {
        name: "web_searcharvester",
        manifest: include_str!("../../../extensions/web_searcharvester/extension.toml"),
        entry: Some(include_str!(
            "../../../extensions/web_searcharvester/main.lua"
        )),
    },
];

pub fn is_official_extension(name: &str) -> bool {
    OFFICIAL_EXTENSIONS.iter().any(|ext| ext.name == name)
}

pub(super) fn is_legacy_hash(name: &str, disk_hash: Option<&str>) -> bool {
    let Some(hash) = disk_hash else {
        return false;
    };
    LEGACY_OFFICIAL_HASHES
        .iter()
        .any(|(ext_name, legacy_hash)| *ext_name == name && *legacy_hash == hash)
}
