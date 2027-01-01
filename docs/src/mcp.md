# MCP server

The MCP server lets an AI assistant explore and maintain your library with the same actions as the command-line tool:

- **Read-only tools:** `status`, `list_systems`, `get_system`, `list_games`, `get_game`, [`identify`](commands/identify.md), `get_ore_details`, `search_games`, `get_settings`, `downloadable_systems` and `parse_game_name`.
- **Mutating tools:** `import_dats`, `download_dats`, `import_metadata`, `import_roms`, `sort_roms`, `check_roms`, `convert_roms`, `compact_roms` and `set_setting`.
- **Destructive tools:** `purge_roms`, `purge_systems`, `purge_games` and `purge_irds`, which refuse to run without `confirm: true`.

Mutating tools run to completion within the call, report progress as they go, and can be cancelled.
The server also exposes resources (`oxyromon://status`, `oxyromon://systems`, `oxyromon://systems/{id}` and `oxyromon://settings`) and two guided prompts, `onboard_system` and `audit_system`.

## Over stdio

[`oxyromon mcp`](commands/mcp.md) speaks over stdio, and `--read-only` hides every mutating tool:

```json
{
  "mcpServers": {
    "oxyromon": {
      "command": "oxyromon",
      "args": ["mcp"]
    }
  }
}
```

## Over HTTP

[`oxyromon server`](commands/server.md) also serves it over HTTP at `/mcp`:

```json
{
  "mcpServers": {
    "oxyromon": {
      "url": "http://127.0.0.1:8000/mcp"
    }
  }
}
```

Every tool is available there, as `--read-only` only exists over stdio.
The server has no authentication: see [Security](web-ui.md#security).
