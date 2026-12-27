# Web search and pages

The model can search the web and read pages. Both work without a key.

| Tool | What it does |
|---|---|
| `web_search` | Searches with DuckDuckGo |
| `web_fetch` | Reads a page and turns it into text |

Connections follow the [approval mode](../safety/approval-modes.md).

## Other search services

Switch them on in `/config`, Extensions.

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

If you switch one on, switch off the built-in tool it replaces, so that the model does not have to choose.
