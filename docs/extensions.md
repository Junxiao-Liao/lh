# Extensions and MCP

## Extensions

Model providers, MCP, web fetch and web search are extensions written in [Lua](https://www.lua.org/). You can turn each one on or off in `/config`, where its settings and secrets are too. `/reload` picks up changes to the code.

```sh
lh install official:mcp
lh install https://github.com/someone/their-extension
lh install ./my-extension -l
```

`-l` installs for this project only. Run the same command again to update.

`web_fetch` and `web_search` (DuckDuckGo) are on by default. Alternative backends are off until enabled: search (`search_searxng`, `search_openserp`, `search_ddgs`), fetch (`fetch_trafilatura`, `fetch_scrapling`, `fetch_crawl4ai`, `fetch_firecrawl`), and both (`web_searxncrawl`, `web_searcharvester`).

In `/config`, extension changes made while work is running are saved at once and take effect when that work finishes, so nothing is interrupted. The `mcp` extension's settings also list the MCP servers, where servers can be added, edited, switched off and removed; changing a global server while the scope is `project` saves a copy for that project. Leaving an extension's settings, also with `Ctrl+C`, saves the valid edits and reports the others; only an extension you are just turning on stays off while a required field is missing or invalid. Project values override global values. A saved setting that this version of `lh` does not know or cannot read stops nothing: it is named at the start and ignored, and an unreadable approval mode, list of allowed hosts or `subagents.general.enabled` counts as the strictest value. `subagents.general.enabled` remains a raw configuration key rather than a setup toggle.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="images/extensions-light.webp">
  <img src="images/extensions-dark.webp" alt="The extensions page of /config">
</picture>

## Write your own

```sh
lh ext new my_tool
lh ext verify my_tool
```

`new` creates a small working extension and `verify` checks it and lists what it adds. `lh -e <folder>` loads an extension for one run without installing it. To start from an official extension, use `lh ext copy`; `lh ext diff` and `lh ext revert` show and undo your changes. You can also ask `lh` to write one with the built-in `/extension-authoring` skill.

Extensions run with your permissions, so read one before you install it. Extensions that come with a project are not loaded until you trust them.

## MCP servers

The `mcp` extension connects stdio and Streamable HTTP servers, managed in `/config` (Extensions, `mcp`) or with `lh ext mcp`, and adds nothing to a request until a server is enabled. The model then sees a short catalog, looks up tool schemas with `mcp_search` (a server that cannot be reached is named in the result and does not hide the others), calls tools with `mcp_call`, and can combine several calls in a sandboxed Lua script with `mcp_run`; every call passes the approval gate. A server runs from its first use until the session ends, unless an idle timeout is set. A server that stopped is started again on the next call, with growing pauses while it keeps failing; a call that was lost on the way is repeated only when the server marks the tool as read-only.

```sh
lh ext mcp add files -- npx -y @modelcontextprotocol/server-filesystem .
lh ext mcp list
```

Store header tokens with `lh ext mcp secret` and refer to them in the header as <code>&#123;&#123;secret:name&#125;&#125;</code>.
