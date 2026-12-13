# Web UI and desktop app

[`oxyromon server`](commands/server.md) serves the web UI at `http://127.0.0.1:8000` by default, and the [desktop app](installation.md#desktop-app) shows the same UI in its own window.
From there you can browse systems, games and ROM files, see each system's completion, download a ROM file, edit global and per-system settings, purge a system, import DAT files, uploaded or fetched from Redump, and import ROM files.

<p align="center">
  <img src="https://github.com/alucryd/oxyromon/raw/master/resources/web.png" alt="the web UI" width="100%">
</p>

When you import a ROM from a URL, the server uses the same [timeouts as DAT downloads](commands/download-dats.md).
Large ROMs can take as long as needed while data keeps arriving.

The UI loads nothing from the internet, so it works offline.

The page keeps itself up to date: a change shows a few seconds after it is made, whether from the web UI, MCP or the command line, and a long job such as an import refreshes it at least every 30 seconds.

The server also serves a GraphQL API at `/graphql`, and the [MCP server](mcp.md) at `/mcp`.

## Security

The server has no authentication.
It can also import ROM files from a URL, which the server itself downloads, so it reaches anything the server can reach.
Keep it on the default loopback address unless you trust your network.
