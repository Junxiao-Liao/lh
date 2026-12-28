# Web search and pages

The model can search the web and read pages. Both work without a key.

| Tool | What it does |
|---|---|
| `web_search` | Searches with [Parallel](https://parallel.ai), or with [Exa](https://exa.ai) when Parallel gives no answer |
| `web_fetch` | Reads a page and turns it into text. When a site turns programs away, needs JavaScript, cannot be reached or gives a PDF file, it asks Parallel, Exa or [Jina](https://jina.ai/reader/) instead |

Connections follow the [approval mode](../safety/approval-modes.md).

The model sees every tool that is switched on, and can use several searches and readers for one question, also in deep research.

Parallel, Exa and Jina are free up to a limit. They see what is searched for and the addresses of the pages they read. Addresses such as `localhost`, `192.168.1.5` or `wiki.internal`, and those with a token or key in them, are never sent to them.

## With your own key

Switch on as many as you like in `/config`, Extensions, and enter the key. They come on top of the free ones.

| Extension | Get a key |
|---|---|
| `search_deepseek`, `fetch_deepseek` | [DeepSeek](https://platform.deepseek.com/api_keys); the second one reads pages |
| `search_tavily` | [Tavily](https://app.tavily.com) |
| `search_exa` | [Exa](https://dashboard.exa.ai/api-keys) |
| `search_brave` | [Brave Search](https://api-dashboard.search.brave.com/app/keys) |
| `search_serper` | [Serper](https://serper.dev/api-keys), results of Google |
| `search_firecrawl` | [Firecrawl](https://www.firecrawl.dev/app/api-keys) |
| `search_linkup` | [Linkup](https://app.linkup.so) |
| `search_parallel` | [Parallel](https://platform.parallel.ai) |
| `search_perplexity` | [Perplexity](https://www.perplexity.ai/account/api/keys) |
| `search_you` | [You.com](https://you.com/platform/api-keys) |

## Search with your own server

| Extension | Needs |
|---|---|
| `search_ddgs` | [uv](https://docs.astral.sh/uv/) on your computer |
| `search_searxng` | A SearXNG server |
| `search_openserp` | An OpenSERP server |

## Other ways to read pages

| Extension | Needs |
|---|---|
| `fetch_trafilatura` | uv on your computer |
| `fetch_scrapling` | uv on your computer; can use a browser for pages that need JavaScript |
| `fetch_crawl4ai` | A Crawl4AI server; runs JavaScript |
| `fetch_firecrawl` | A Firecrawl server; can search too |

## Both in one

| Extension | Needs |
|---|---|
| `web_searxncrawl` | A searxNcrawl or SearCrawl server |
| `web_searcharvester` | A Searcharvester server |

## Without saved settings

In a container or a script, the environment can switch extensions on and fill in their settings:

```sh
export LH_EXTENSIONS=search_tavily,fetch_deepseek
export LH_SECRET_SEARCH_TAVILY_API_KEY=...
export LH_SECRET_FETCH_DEEPSEEK_API_KEY=...
```

`LH_CONFIG_SEARCH_SEARXNG_BASE_URL` is the same for a setting, here `base_url` of `search_searxng`.
