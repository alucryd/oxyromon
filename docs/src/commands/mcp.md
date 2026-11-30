# mcp

Serves MCP over stdio, as described in [MCP server](../mcp.md).
Nothing else may write to standard output while it runs.
It needs the `mcp` feature, which the release binaries have.

```text
{{#include help/mcp.txt}}
```
