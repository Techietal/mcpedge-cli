# When five tools mean both a pass and a failure

A client on Atlas Research MCP could see five tools. We granted it one additional read action, then removed that grant. The client saw five tools again. **Was that a successful restoration or a regression?** It depends on which tools the client needs.

This was a maintainer test of [MCPedge v0.3.0-beta.1](https://github.com/Techietal/mcpedge-cli/releases/tag/v0.3.0-beta.1) on an Apple silicon Mac. We used the same OAuth client and endpoint throughout. The only planned change was a temporary project grant restricted to `list_documents`.

## What we observed

| Stage | Advertised tools | Against the original five | Against the expanded six |
|---|---:|---|---|
| Initial sign-in and repeat discovery | 5 | Pass | — |
| Temporary read grant | 6 | Pass, extra tools allowed | Reference captured |
| Grant removed | 5 | Pass | Fail, missing `list_documents` |

The operator controlled the permission change. A separate local helper handled OAuth sign-in, passed a short-lived token to MCPedge, and compared the exact sets of names. MCPedge used `inventory` for live discovery, then `snapshot` and `check` on the saved name-only catalogs. No advertised tool was called. The helper confirmed that the restored set matched the original exactly.

A baseline sets a minimum count and required names. If your application depends on `list_documents`, the original baseline is too permissive. Capture the reference with the intended identity and permissions, and review it before relying on it. A catalog alone cannot establish why a tool disappeared or whether a call would succeed.

## Replay the comparison offline

Use Bash from the [extracted package](../QUICKSTART.md). This example substitutes five invented names for the original tools. It reproduces the baseline checks without connecting to Atlas or changing any permissions.

~~~bash
(
  set -eu
  lab=$(mktemp -d)
  printf '%s\n' '{"tools":[{"name":"a"},{"name":"b"},{"name":"c"},{"name":"d"},{"name":"e"}]}' > "$lab/start.json"
  printf '%s\n' '{"tools":[{"name":"a"},{"name":"b"},{"name":"c"},{"name":"d"},{"name":"e"},{"name":"list_documents"}]}' > "$lab/expanded.json"
  cp "$lab/start.json" "$lab/restored.json"

  ./mcpedge snapshot "$lab/start.json" > "$lab/five.json"
  ./mcpedge snapshot "$lab/expanded.json" > "$lab/six.json"
  ./mcpedge check "$lab/expanded.json" --baseline "$lab/five.json"
  ./mcpedge check "$lab/restored.json" --baseline "$lab/five.json"
  code=0
  ./mcpedge check "$lab/restored.json" --baseline "$lab/six.json" || code=$?
  test "$code" -eq 1
)
~~~

The first two checks pass. The last check reports **DIFFERENCE** and names `list_documents` as missing. Exit 1 is expected for that check. Exit 2 means the evidence is incomplete or invalid.

For live checks, keep credentials and real catalogs private. See [baseline usage](../README.md#verify-tool-availability-against-a-baseline) for the token and endpoint options.
