# Catch a missing tool in Playwright MCP

What happens if a deployment drops `--caps pdf`? [Microsoft Playwright MCP](https://github.com/microsoft/playwright-mcp#tools) still starts, but `browser_pdf_save` disappears. This demo catches the change and checks the repair against the same baseline.

| Playwright MCP 0.0.88 | Advertised tools | MCPedge result |
| --- | ---: | --- |
| With `--caps pdf` | 26 | Save the baseline |
| Default capabilities | 25 | Exit 1 · missing `browser_pdf_save` |
| With `--caps pdf` again | 26 | Exit 0 · baseline satisfied |

## Run it

You need Node.js 20+, npm and MCPedge. Clone the branch you are viewing or download it from **Code → Download ZIP** on the repository page. Run either block from the repository root. No browser install, account, API key or agent is needed.

**With the published beta** — [download, verify and extract the native ZIP](../../QUICKSTART.md#get-the-package). Replace the example path with the executable you extracted.

```sh
node examples/playwright/demo.mjs /path/to/mcpedge
```

**With Rust installed** — build the CLI from this checkout instead.

```sh
cargo build --release --locked
node examples/playwright/demo.mjs
```

The middle check **should exit 1**. The script verifies that the missing name is exactly `browser_pdf_save`, then starts the server again with PDF enabled. The complete demo exits 0 on success and prints the following line.

```text
Verified 26 → 25 → 26 against one baseline. No browser tools called.
```

## What it checks

The [script](demo.mjs) starts three successive local servers on system-assigned loopback ports. It uses `mcpedge inventory` to compare all advertised names, `snapshot` to save the first catalog and `check` to test the other two. It stops each server and removes its temporary files. The script installs the locked npm packages in its temporary directory with install scripts disabled. The first install needs npm registry access. The demo itself only contacts localhost.

This is an intentional configuration change. Discovery can show which tool went missing. It cannot establish the cause in an unknown deployment or prove that a PDF can be saved.
