# MCPedge

**Which MCP tool disappeared, and where?** MCPedge is a Rust CLI that compares what Model Context Protocol servers advertise across routes and identities. It also checks responses and progress delivery, then verifies repairs against the same policy.

[Download v0.3.0-beta.1](https://github.com/Techietal/mcpedge-cli/releases/tag/v0.3.0-beta.1) · [Quick start](QUICKSTART.md) · [Live case study](docs/permission-change.md) · [Sample HTML report](docs/missing-search.html) · [How it works](docs/architecture.md)

## Install the beta

Download your platform ZIP and matching `.zip.sha256` from the release. [Verify the checksum and extract the ZIP](QUICKSTART.md#get-the-package) before running it. The binaries are unsigned. Stop if verification fails or your OS blocks execution.

| Platform | Download | Validation |
|---|---|---|
| macOS Apple silicon | [ZIP](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-macos-arm64.zip) · [SHA-256](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-macos-arm64.zip.sha256) | CI and maintainer testing against a live MCP server |
| Linux x64 | [ZIP](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-linux-x64.zip) · [SHA-256](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-linux-x64.zip.sha256) | CI passed, manual testing pending |
| Windows x64 | [ZIP](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-windows-x64.zip) · [SHA-256](https://github.com/Techietal/mcpedge-cli/releases/download/v0.3.0-beta.1/mcpedge-0.3.0-beta.1-windows-x64.zip.sha256) | Experimental. CI passed, manual testing pending |

## Try it with Playwright MCP

Drop `--caps pdf` and Playwright MCP still starts, but `browser_pdf_save` disappears. [Run the live demo](examples/playwright/README.md) to watch MCPedge catch the missing tool and verify its return against the original baseline. It uses local servers and never calls a browser tool.

## A live permission change

On Atlas Research MCP, a temporary read grant changed one client’s catalog from five tools to six. Removing the grant returned it to five. MCPedge identified `list_documents` as missing against the six-tool baseline. [Replay the comparison offline](docs/permission-change.md#replay-the-comparison-offline) to see why the original five-tool baseline still passed.

## Where did `search` go?

An MCP server advertises `list` and `search`. A client sees only `list`. Where should you start looking?

| Checkpoint | Advertised tools | Policy result |
|---|---|---|
| Origin | `list`, `search` | Pass |
| Middleware | `list`, `search` | Pass |
| Public route | `list` | Missing `search`, below minimum |

The first observed loss is **between middleware and the public route**. Compare the credentials, policy and deployed revision on those paths before attributing a cause. After restoring the catalog, rerun the same contract. The example clears both failed checks.

## Try it offline

From the extracted folder, run this in Bash. For PowerShell, follow the [Windows walkthrough](QUICKSTART.md#diagnose-and-verify-a-repair).

~~~bash
./mcpedge diagnose --config examples/contracts/availability.toml
~~~

**Exit 1 is expected** for this synthetic difference. Exit 0 means the selected checks passed. Exit 2 indicates invalid or incomplete evidence. Follow the [repair walkthrough](QUICKSTART.md#diagnose-and-verify-a-repair) to generate an offline report. To preview a completed one, download the sample HTML above and open it locally.

The offline examples need no account, model or server. Live discovery contacts the endpoints you choose. An explicit `--call` can execute a tool repeatedly. Use a safe test tool and treat reports as private until reviewed.

## Participate

- [Report a bug](https://github.com/Techietal/mcpedge-cli/issues/new?template=bug_report.md) using synthetic data or [propose a feature](https://github.com/Techietal/mcpedge-cli/issues/new?template=feature_request.md).
- [Contribute a change](CONTRIBUTING.md) and review the [code of conduct](CODE_OF_CONDUCT.md).
- [Report security concerns privately](SECURITY.md). Keep real traces and reports out of issues.

## Build from source

Use a Rust toolchain with Cargo. The verified build used Rust 1.101.0 on Apple silicon. The first build downloads the dependencies pinned in Cargo.lock. The compiled CLI runs without a separate runtime.

```sh
git clone https://github.com/Techietal/mcpedge-cli.git
cd mcpedge-cli
cargo build --release --locked
./target/release/mcpedge --help
```

The examples below use a POSIX shell. Run them from the repository root. The demo and trace analysis work offline after compilation.

## Diagnose a checkpoint chain

The [availability contract](examples/contracts/availability.toml) reproduces a missing tool between middleware and the public route. The expected exit is 1.

```sh
bin=./target/release/mcpedge
"$bin" diagnose --config examples/contracts/availability.toml --json > chain.json || test "$?" = 1
"$bin" report chain.json --output chain.html
```

Supply 1–16 uniquely named checkpoints in operator-defined order from origin to client. Checkpoints are independent observations. Use equivalent identities, backend revisions and inputs, and compare captures from the same window. Review trusted contracts and environment bindings before enabling network requests. A contract can send a named token to a configured URL. Never use unreviewed files with secrets in CI.

- **Availability** uses the existing version 1 baseline JSON. Each checkpoint takes a single or paginated `catalog` file relative to the contract or a `url_env` containing the name of an endpoint variable, optionally with `token_env` naming a bearer credential. Live discovery automatically selects the protocol and follows tools/list cursors. Additional tools are allowed. Changes that still satisfy the minimum policy are outside this check.
- **Challenge** uses [challenge.toml](examples/contracts/challenge.toml). Set ORIGIN_URL, GATEWAY_URL and PUBLIC_URL, then run `mcpedge diagnose --live --config examples/contracts/challenge.toml`. Each checkpoint expects HTTP 401 and an unambiguous Bearer challenge with a resource_metadata parameter. This is a presence check. It does not fetch metadata or establish authenticated access. Unexpected HTTP status is inconclusive. Credentials and query parameters are disallowed.
- **Scope** includes one check per file. Every live source requires `--live`. Availability, access and challenge never invoke tools. The performance check below requires explicit consent for tool execution.

Exit 0 means all checkpoints passed. Exit 1 means at least one failed with complete evidence. Exit 2 means invalid input or incomplete evidence, even when a known failure is also present. Inspect `contract_failed` for known failures. An unknown checkpoint interrupts comparisons. The first passing-to-failing pair appears in `first_observed_regression`. A failure present at the first point has no attributable incoming boundary. A later recovery never erases a failure. A boundary alone cannot prove which component caused a change.

Run `python3 tests/diagnose.py target/release/mcpedge` for synthetic controls. An optional second argument is a trusted HTTPS MCP URL for one unauthenticated initialize request via curl. The harness reuses its 401 locally across five controlled cases and writes JSONL to stdout. No live endpoint is used by CI.

## Compare identities and declared permissions

Use [access.toml](examples/contracts/access.toml) with up to eight profiles and eight ordered checkpoints. The example checks a contributor, a reader and an anonymous request. Set the URL and bearer environment variables named in the example for your own endpoints. Review every binding before enabling live requests. Each profile uses a fresh client per checkpoint. No tool is called.

```sh
"$bin" diagnose --config examples/contracts/access.toml --live --json > before.json
"$bin" report before.json --output access.html
# After an operator makes a change, repeat the same policy and workload.
"$bin" verify --against before.json --config examples/contracts/access.toml --live
```

- Use `protocol = "modern"`, `"legacy"` or `"auto"`. Each checkpoint maps profile names to token variable names in `tokens`. Anonymous requests omit Authorization. Live URLs cannot include queries. Distinct nonempty credentials are required per named profile within each checkpoint. A label or two different token values cannot authenticate the identity of a subject. Confirm the account, grants and service version separately.
- Set `expect = "catalog"` with optional `minimum_tools`, `required` and `forbidden`. Alternatively require an exact HTTP `"401"` or `"403"` at discovery or the first list request. A denial never counts as an empty catalog. Interrupted pagination, excluded tools and transport failures leave evidence incomplete. Use the challenge contract to inspect header contents.
- Each profile is compared across adjacent checkpoints. At each checkpoint the first profile is also compared to each other profile. Only comparable complete catalogs receive name deltas. Deltas are informational. A contract violation fails even if both routes agree. A visible tool may still be denied at invocation or restricted to specific resources.
- For offline use replace each checkpoint's `url_env` and `tokens` with `captures = { contributor = "writer.json", reader = "reader.json", anonymous = "anon.json" }` and omit `--live`. Examples are `{"http":200,"protocol":"2026-07-28","catalog":{"tools":[{"name":"read"}]}}` and `{"http":401,"stage":"server/discover"}`. The catalog can also contain a complete pages array as described below.
- For declared permissions exported by a service use `protocol = "manifest"` and `expect = "manifest"` on every profile. Each capture is a complete JSON array such as `[{"name":"edit","scope":"write"}]`. Set `scopes = { edit = "write" }` on a profile to require that exact declaration. The minimum, required and forbidden rules apply to action names. Action counts can differ from top-level MCP tool counts when one tool dispatches many operations. This mode trusts the operator's capture and does not inspect tokens.
- Reports contain profile labels, binding variable names, tool names and declared scopes. Treat them as private. Verification compares policy, checkpoint order, profiles, source types and successful catalog versions. It cannot detect changed values behind unchanged environment variable names.

Run `python3 tests/access.py target/release/mcpedge` for local controls. Supply an Nginx executable as the second argument to add a third checkpoint and emit the fault, recovery and verification as JSONL.

## Explain findings and verify a repair

`diagnose` now returns a rule identifier, observed evidence, a possible explanation, an alternative and a suggested check for each violation. Rules run locally. They cannot establish which configuration change caused a difference.

Save a failing result first. After your change, rerun the contract or compare two saved results. For the included offline example, copy the example directory to a temporary location and change the public catalog there.

```sh
bin=./target/release/mcpedge
lab=$(mktemp -d)
cp examples/contracts/* "$lab/"
"$bin" diagnose --config "$lab/availability.toml" --json > "$lab/before.json" || test "$?" = 1
cp "$lab/full.json" "$lab/reduced.json"
"$bin" verify --against "$lab/before.json" --config "$lab/availability.toml" --json > "$lab/check.json"
"$bin" diagnose --config "$lab/availability.toml" --json > "$lab/after.json"
"$bin" verify --against "$lab/before.json" --after "$lab/after.json"
"$bin" report "$lab/before.json" "$lab/check.json" --output "$lab/review.html"
```

| Outcome | Meaning | Exit |
|---|---|---|
| fixed | All previous violations cleared with no new ones | 0 |
| clean | Both observations passed | 0 |
| persistent | All previous violations still present | 1 |
| partial | Some cleared and others remain | 1 |
| regressed | At least one newly violated rule, even if others cleared | 1 |
| inconclusive | Missing evidence, incompatible contracts or bad input | 2 |

The unit of comparison is a rule at a named point or boundary. Counts, individual required names, challenge conditions, latency stages and individual progress positions are tracked separately. Persistent means the same rule still fails. Its severity can change. Compare before and after measurements for magnitude.

Use trusted JSON from this build. Older results lack the policy fields needed for verification. Reprocess original inputs when available. Matching requires the same ordered names, source types, environment variable names, tool selection, baseline requirements, stage limits, sample counts and streaming coverage. These checks cannot establish capture freshness, endpoint identity behind a variable, actual credentials, data provenance or equivalent server state. Confirm those separately. Reports can include internal tool names and variable names. Keep them private.

`--after` is offline. A rerun with `--config` requires `--live` for network access and an explicit matching `--call` for tool execution. Review the config before running it. Measurement compatibility is assessed after collection. No automatic remediation is performed.

## Isolate latency and streaming faults

Use [performance.toml](examples/contracts/performance.toml) with a trusted read-only tool that accepts empty arguments and emits repeatable progress. Supply ORIGIN_URL, MIDDLEWARE_URL and PROXY_URL in the environment. The contract orders endpoints from the server outwards. The CLI measures each adjacent pair independently and alternates request order.

```sh
bin=./target/release/mcpedge
"$bin" diagnose --config examples/contracts/performance.toml --live --call sample --json > result.json
"$bin" report result.json --output performance.html
```

**Explicit execution.** A live contract requires `--live`. Only `--call NAME` executes a tool. Three points and five runs can make 20 calls, including ten at the middle point. Check side effects and cost first. Omit `--call`, `streaming` and `late_ms` for discovery timing only. Optional `token_env` bindings work per checkpoint. Use 2–16 checkpoints, 5–100 runs per boundary (default 5) and equivalent credentials and workloads. Live response mismatches stop that boundary and make the overall result inconclusive.

For offline analysis use a paired latency JSONL file or a saved latency report per incoming boundary. Omit `runs` and URL bindings. Paths are relative to the contract. Add more checkpoints with their own `pairs` files as needed.

```toml
version = 1
check = "performance"
slow_ms = 100
[[checkpoint]]
name = "origin"
[[checkpoint]]
name = "public"
pairs = "current.jsonl"
reference = "previous.jsonl"
```

- Each stage uses the median reference gap for that boundary plus `slow_ms` (default 100 ms). Without `reference`, the budget is simply `slow_ms`. Sustained means strictly over the limit in at least 80% of pairs. Review gaps against expected network cost. Independent windows cannot be added to reconstruct a single request.
- Set `streaming = true` at the top to check progress. Imported call rows (four legacy stages or three stages with `modern=true`) require `updates_ms`, for example `[[5,150,300],[5,450,460]]` for direct and route arrivals with 500 ms completion. Only mark `matched=true` after verifying corresponding responses and progress sequences. Imported evidence is trusted. Live checks match numeric progress values within each pair. Use a stable sequence with 2–1024 events. Missing or inconsistent observations produce exit 2.
- An update is late when its arrival delay and the delay remaining after subtracting the completion shift both exceed `late_ms` (default 70 ms). At least 80% must qualify at the same update position. A uniform delay only affects completion. A timing pattern alone cannot identify a buffering component.
- Read `boundaries` for all observations, including independent faults later in the chain. The first flagged boundary is relative to the measured endpoints. A fault already present at the origin can be invisible to relative comparisons. Exit 2 takes precedence over known findings. Consult `contract_failed` for simultaneous failures.

For the optional integration lab run `python3 tests/nginx_chain.py target/release/mcpedge /path/to/nginx`. This starts loopback-only fixtures and a temporary Nginx instance. The first trial adds 220 ms to tools/list in middleware and enables Nginx response buffering. The second removes both. Each trial prints one JSON record. The standard CI suite uses Python fixtures without an Nginx dependency.

### Reproduce a delayed stream

```sh
./target/release/mcpedge demo
./target/release/mcpedge analyze examples/direct.jsonl examples/partial.jsonl
./target/release/mcpedge analyze examples/direct.jsonl examples/fixed.jsonl
./target/release/mcpedge analyze examples/result.jsonl examples/opaque.jsonl --json
```

The demo and partial example intentionally exit 1. The second progress update arrives around 289 ms on the route versus 96 ms directly, yet the two calls finish within a millisecond of one another. The fixed example exits 0. In the opaque example the text changed while structuredContent remained equal. These examples were recorded in a controlled local experiment with synthetic data.

| Synthetic trace | Expected observation | Exit |
|---|---|---:|
| [batch](examples/batch.jsonl) | Progress bunches from update 1 | 1 |
| [partial](examples/partial.jsonl) | Update 1 arrives promptly. Update 2 arrives late | 1 |
| [shift](examples/shift.jsonl) | The entire call slows down | 1 |
| [fixed](examples/fixed.jsonl) | Delivery matches the direct reference within tolerance | 0 |
| [opaque](examples/opaque.jsonl) | Text changes while the structured value stays equal, using result.jsonl as the reference | 1 |

In the partial example, a check of total duration alone would miss the problem. The table shows milliseconds since the start of each tool call.

| Route | Update 1 | Update 2 | Update 3 | Completion |
|---|---:|---:|---:|---:|
| Direct | 2.01 | 96.34 | 192.75 | 289.24 |
| Partially buffered | 1.74 | 288.75 | 288.76 | 288.77 |

## Verify tool availability against a baseline

Two routes can agree while both have lost required tools. Capture a baseline from a deployment you have independently verified, using the intended role and permissions. Review the names before adopting the file. Never replace your reference automatically with the latest run.

```sh
bin=./target/release/mcpedge
"$bin" snapshot --direct https://trusted.example.com/mcp --direct-token-env MCP_TOKEN > candidate.json
# After a successful exit and review, keep the approved file as baseline.json.
"$bin" check --baseline baseline.json --direct https://current.example.com/mcp --direct-token-env MCP_TOKEN
"$bin" compare --baseline baseline.json --direct https://origin.example.com/mcp \
  --remote https://gateway.example.com/mcp --direct-token-env DIRECT_TOKEN --remote-token-env ROUTE_TOKEN --json
```

Snapshot and check only initialize and discover tools. Neither executes a tool. A snapshot contains the minimum count and all observed names, sorted and case-sensitive. It excludes descriptions, schemas, URLs and tokens. Names can still reveal private information. Store snapshots and reports privately. To define a minimum policy instead, edit the JSON. The following example requires a catalog of at least two tools, one of which must be named `sample`.

```json
{"version":1,"minimum_tools":2,"required_tools":["sample"]}
```

For offline use, provide a complete tools/list result such as `{"tools":[{"name":"sample"}]}` or its successful JSON-RPC response. A name-only export is sufficient. A snapshot from that example would require just one tool. A check against the policy above would exit 1 because the count is too low.

```sh
"$bin" snapshot known-good.json > candidate.json
"$bin" check direct.json route.json --baseline baseline.json --json
"$bin" analyze examples/direct.jsonl examples/fixed.jsonl --baseline baseline.json
```

- `check` evaluates each supplied catalog independently. Extra tools, schema changes and reordering do not fail a minimum policy. The second input is optional. JSON reports include `evidence.baseline.failed_on` (direct, route, both or neither), per-side counts, shortfalls and missing required names.
- `compare` and `analyze` still stop at the first difference. If initialization fails first, the catalog is untested. At discovery, these commands check the baseline as well as differences between tool sets and definitions. A failed check stops live execution before any optional tool call.
- Exit 0 means the selected checks passed, 1 means a difference including a contract failure, and 2 means invalid or incomplete evidence. Incomplete catalogs, duplicate names and unsupported baseline versions are rejected. The baseline must have a positive minimum or at least one required name.
- A failure on both sides can indicate a shared deployment, policy or identity change. Verify that the baseline still applies before restoring access. A count shortfall is a lower bound. Only required names can be specifically identified as missing.

## Compare endpoints

### Protocol and catalog discovery

```sh
"$bin" inventory --direct "$MCP_URL" --protocol auto --json > inventory.json
"$bin" report inventory.json --output inventory.html
"$bin" snapshot --direct "$MCP_URL" --protocol modern > policy.json
"$bin" check --direct "$MCP_URL" --protocol legacy --baseline policy.json
```

Use `--direct-token-env TOKEN_VAR` for a protected endpoint. Inventory prints sorted names, selected version, page count and excluded count. Treat tool names as private. Inspect a snapshot before adopting it as a baseline.

Auto starts with stateless `server/discover` (2026-07-28). A legacy HTTP 400, unsupported discovery method or supported older version hint can trigger one 2025 handshake. Authentication challenges stop discovery. Pin modern or legacy to test either path independently. Modern requests carry protocol and client metadata, method and applicable name headers. Explicit calls mirror schema-declared `x-mcp-header` arguments into Mcp-Param headers, which intermediaries may log. Invalid mirror declarations exclude that tool. Discovery never retries a tool invocation.

Inventory, live snapshot, check and compare accept `--protocol`. Contracts select automatically. A one-shot comparison across generations compares catalogs and any requested call, marking negotiation as incomparable. Repeated timing requires matching generations, including saved references. Modern discovery uses the initialization budget and has no initialized notification. The OAuth challenge probe and raw trace analysis retain their legacy handshake scope.

Live discovery follows opaque cursors including the empty string until a missing or null nextCursor. Repeated cursors, duplicate names, malformed or interrupted pages and catalogs beyond 100 pages or 16 MiB of serialized results fail without accepting partial data. For offline snapshot and check, capture each result and its request cursor in order, for example

```json
{"pages":[{"result":{"tools":[],"nextCursor":""}},{"cursor":"","result":{"tools":[{"name":"last"}]}}]}
```

Run `python3 tests/protocol.py target/release/mcpedge` for local wire tests. Run `python3 tests/nginx_chain.py target/release/mcpedge /path/to/nginx --modern` for a three-page streaming chain. Omit `--modern` for the legacy control.

Use two endpoints you operate, exposing the same backend version, identity, permissions and data. Replace both URLs. The default checks protocol discovery and every tools/list page. It never calls a tool.

```sh
./target/release/mcpedge compare --direct http://127.0.0.1:8000/mcp \
  --remote https://gateway.example.com/mcp
```

To compare results, explicitly choose a deterministic, harmless tool. **This can execute the tool twice per pair**, once per endpoint. Never use a tool that writes data, sends messages, bills you or performs another irreversible action. A call may reach the first endpoint even if the second request fails. Earlier differences stop the workflow before invocation. Arguments default to an empty object.

```sh
./target/release/mcpedge compare --direct http://127.0.0.1:8000/mcp \
  --remote https://gateway.example.com/mcp \
  --call sample --args-file arguments.json --require-progress --json
```

Create `arguments.json` with a JSON object matching the tool schema, or omit `--args-file` for an empty object. For authenticated endpoints, use separate --direct-token-env NAME and --remote-token-env NAME options with existing environment variable names. Keep secrets out of URLs and command lines. HTTPS is required except for localhost and loopback IPs. Automatic redirects are disabled. This preview uses bundled public TLS roots. It has no interactive OAuth, custom CA option or session teardown request.

## Measure latency across repeated pairs

Use the same read-only workload and client identity for each measurement window. Leave off `--call` to stop at tool discovery. **With `--runs 20 --call sample`, the CLI can execute 40 calls.** Never repeat a tool with write, billing or external side effects.

```sh
bin=./target/release/mcpedge
"$bin" compare --direct "$DIRECT" --remote "$ROUTE" --runs 20 --json > reference.json
# Review and retain the reference only if it is representative of the intended deployment.
"$bin" compare --direct "$DIRECT" --remote "$ROUTE" --runs 20 \
  --latency-baseline reference.json --list-ms 150 --json > current.json
"$bin" latency current.json --latency-baseline reference.json --list-ms 150
```

- Supply 5–100 pairs. Each pair starts fresh clients, which may reuse connections within the pair. Direct runs first on odd pairs, routed first on even pairs. The endpoints alternate at each protocol stage. Timings include request transmission, network and response processing. The initialized notification is measured through HTTP acknowledgement.
- Modern samples use `server/discover` and cumulative `tools/list`. The legacy discovery stages are `initialize`, `notifications/initialized` and `tools/list`. An explicit tool adds `tools/call`. A protocol, availability, result or progress difference still stops the run immediately. Failed runs are never silently dropped. A complete JSON report contains numeric samples for later analysis. Repeated mode summarizes stage completion times, not individual progress timestamps.
- For each pair, subtract direct time from route time. Report medians, nearest-rank p95, maximum and median absolute deviation (MAD) in milliseconds for direct, route and paired differences. The median of the differences can differ from subtracting two medians. At 20 pairs p95 is the second-largest value. A handful of tail observations give a rough estimate.
- By default a stage exceeds its limit if the paired difference is strictly greater than 100 ms. Set `--slow-ms` for all stages or override with `--init-ms`, `--notify-ms`, `--list-ms` or `--call-ms`. With a reference, the limit is the reference median paired difference plus that tolerance. A stage triggers exit 1 when at least 80% of pairs exceed the limit. This persistence rule is a diagnostic heuristic. It provides no statistical significance guarantee. Review p95 and exceedance counts even on exit 0.
- Without a reference, a sustained gap may reflect expected network overhead. With one, a slowdown affecting both paths equally can leave the gap unchanged. Review absolute times too. Use comparable stage counts, connections, workloads and machines. MCPedge validates stage counts but cannot establish equivalent workloads. `--baseline` remains a separate tool availability contract.

The offline `latency` command accepts a previous complete latency JSON report or 5–100 JSONL rows in the following format. The arrays contain elapsed milliseconds in the stage order above, omitting the final element when there is no call. Number the pairs consecutively from 1. Set matched to true only after checking successful equivalent responses. The CLI trusts this assertion for imported data. Mismatched, malformed or incomplete pairs prevent a verdict.

```json
{"pair":1,"matched":true,"direct":[2.0,0.5,1.2,0.8],"route":[203,160,230,197]}
```

## Compare OAuth discovery

Use two endpoints you operate. The dedicated command sends an unauthenticated initialize to each URL. It does not log in, register a client, request tokens or invoke tools.

```sh
./target/release/mcpedge oauth --direct https://origin.example.com/mcp \
  --remote https://gateway.example.com/mcp --json
```

The first difference stops the comparison. Exit 1 identifies a change, exit 0 covers the selected discovery checks only, and exit 2 means the evidence is incomplete or unsupported.

| Stage | Evidence |
|---|---|
| `initialize` | HTTP status and presence of WWW-Authenticate, Bearer and its resource_metadata parameter |
| `oauth/resource` | Metadata status, media type, JSON object, path choice, resource identity relative to the endpoint and single-server declaration |
| `oauth/issuer` | Server metadata delivery, issuer match and advertised PKCE S256 support |

The ordinary `compare` command also inspects paired HTTP 401 challenges automatically, without extra requests. If the route alone loses the header it exits 1 with `WWW-Authenticate missing on route`. If the challenges match, compare remains inconclusive because the authenticated MCP exchange is unavailable. A missing header can affect discovery even when a well-known endpoint still works. Check both before assigning a cause.

The discovery probe accepts HTTPS or loopback HTTP. Query strings and credential flags are rejected. It fetches only standard protected-resource paths on each specified origin and supports one same-origin root issuer. With no metadata hint on either side it tries the path-specific well-known URL, then the root on 404. It does not follow redirects. Cross-origin identity providers, custom metadata paths, multiple issuers and the authorization flow are outside this preview. Each metadata body is capped at 1 MiB. Challenge comparisons cover selected fields, not every scheme, scope or error value. Reports omit raw challenge values and metadata URLs.

Offline `analyze` accepts a response's `transport_headers.www_authenticate` (or `WWW-Authenticate`) as a string or list of header values. Use an empty array only for an observed absence. An omitted field is unknown. Never treat a filtered trace as proof of header loss. Offline analysis makes no network requests.

### Reproduce the controlled header test

```sh
python3 tests/https_challenge.py ./target/release/mcpedge "$MCP_TEST_URL"
```

This optional test needs curl and an authorized HTTPS endpoint ending in /mcp that returns 401 with Bearer resource_metadata. It sends two unauthenticated initialize requests through a loopback relay. Both live challenges must exist. The relay removes only the routed header for the first comparison. It reuses the two responses in memory for the dedicated command, an intact control and the reversed fault. Only the local responses change. The CLI receives no expected verdict or fault label.

## Create a standalone offline report

Save the JSON output from a diagnostic command, then render it locally. The demo deliberately returns exit code 1 for a detected change.

```sh
mcpedge demo --json > demo.json || test "$?" = 1
mcpedge report demo.json --output demo.html
```

Combine saved results in display order. Each label and note applies to the following file.

```sh
mcpedge report --title "Deployment review" \
  --label "Tool inventory" availability.json \
  --label "Response time" --note "Second window compared with the first" timing.json \
  --label "OAuth" oauth.json --output review.html
```

Use diagnostic results from `check`, `latency`, `compare`, `oauth`, `analyze` or `demo` with `--json`. Process raw catalogs, timing pairs and traces with their respective commands first. Ordinary JSONL produces one section per result. The controlled challenge harness format groups records containing `command`, `omit`, `exit` and `report` in one table.

Open the HTML directly in a browser. Styles are inline and there are no scripts or remote assets. Select a summary card to jump to the evidence. Expand individual timings for each direct/route pair. Print view omits these detailed rows. A latency result below the sustained threshold can still contain individual spikes.

The renderer uses the supplied verdicts. Exit 0 means the file was rendered successfully, even if a diagnostic found a problem. Exit 2 indicates an input or output error. Omit `--output` for stdout. Named outputs must be new files. Limits are 32 sections, 32 records per file and 16 MiB total input. Review labels, notes, findings and private tool names before sharing.

## Command reference

| Command or flag | Behavior |
|---|---|
| `report RESULT.json ... [--output FILE]` | Generate a single offline HTML file |
| `demo` | Run the embedded delayed-update example |
| `analyze DIRECT.jsonl ROUTE.jsonl` | Compare a single captured transaction per path without replay |
| `compare --direct URL --remote URL` | Compare initialization and tool discovery over HTTP |
| `--call NAME` | Invoke a selected test tool on both paths after the earlier checks match |
| `--args-file PATH` | Supply tool arguments as a JSON object |
| `--direct-token-env NAME`, `--remote-token-env NAME` | Read separate bearer tokens from environment variables |
| `--late-ms N` | Set the excess update lateness threshold, default 70 ms |
| `--slow-ms N` | Set the additional total time threshold, default 100 ms |
| `--require-progress` | Require at least two updates for a clean timing comparison |
| `--json` | Print one machine-readable report for automation |

## Interpret the finding

| Code | Meaning |
|---|---|
| 0 | No selected difference through the reported stage |
| 1 | An observed difference. Check the stage, evidence and next step |
| 2 | Inconclusive, including invalid inputs, unsupported flows and incomplete evidence |

Use --json for CI. Reports omit result bodies and credentials. Baseline findings may name missing tools. Trace files themselves may contain sensitive data. Keep the raw files private. Never assume an exit of 0 guarantees a healthy integration. Verification consists of running the same comparison against the corrected route with the same reference.

- MCPedge compares HTTP status, presence of a JSON-RPC result, initialization result and tool definitions by name. Tool order is ignored. A different server version can stop the comparison early. The CLI checks the first selected stage with a difference and can show multiple findings at that stage.
- Tool results compare isError, ordered content blocks and structuredContent. JSON objects and arrays embedded in text are normalized for formatting and key order. Result-level _meta is ignored. Dynamic fields like timestamps can trigger changes. The CLI cannot see a proprietary client's internal model input.
- Progress updates are paired in order by their numeric progress values, after matching the request token within each capture. For update i the test is (route arrival − direct arrival) − (route finish − direct finish) > --late-ms, default 70. A separate slowdown test uses --slow-ms, default 100. The thresholds are adjustable integer milliseconds. Use repeated paired runs to assess noisy routes. Timing differences alone do not establish which component caused them.
- Use --require-progress for a streaming canary. Without it, equal outputs with fewer than two progress notifications can return 0 and an insufficient timing indication. SSE comment heartbeats are not progress messages. A change in the progress sequence is itself a finding.

## Preview scope

Offline trace input for analyze is mcpsnoop 0.31 HTTP JSONL, one session per file with one initialize, one tools/list and one tools/call exchange. Use equivalent client profiles and parameters. No calls are replayed. Use only trusted files up to 16 MiB. Multi-call, paginated, concurrent and stdio traces are outside this version.

Live input is Streamable HTTP. In legacy mode the client requests 2025-11-25 and accepts 2025-06-18 or 2025-03-26 as well. It processes JSON or SSE, using a 12-second request timeout and an approximately 8 MiB response cap. Interactive OAuth authorization, server-initiated requests, interactive tools and resumable streams are outside this build. A legacy initialized notification must receive HTTP 202. Direct and route calls run sequentially. Comparison is observational and cannot distinguish a gateway transformation from an upstream change without additional controls.

## Troubleshooting

| Observation | Next check |
|---|---|
| Initialization changed | Compare protocol version, advertised capabilities and server build. Check the HTTP status and media type if one route returned an unexpected response. |
| Tool set changed | Verify that the two identities have equivalent scopes and gateway policies. |
| Text channel changed | Compare text blocks with the structured value in the original captures. Check serialization at each boundary. |
| Progress bunched near completion | Repeat against a stable test tool, then compare each intermediary and rerun after changing the suspected buffering setting. |
| Inconclusive | Check that each file has one complete exchange per method, or check live endpoint reachability and protocol support. |

## Code map

| Path | Responsibility |
|---|---|
| [src/diagnose.rs](src/diagnose.rs) | Checkpoint policies and explanations |
| [src/protocol.rs](src/protocol.rs) | Protocol selection and catalog pagination |
| [src/access.rs](src/access.rs) | Profile and permission comparisons |
| [src/performance.rs](src/performance.rs) | Checkpoint timing comparisons |
| [src/verify.rs](src/verify.rs) | Repair verification |
| [src/report.rs](src/report.rs) and [src/report.css](src/report.css) | Offline HTML and print styles |
| [src/latency.rs](src/latency.rs) | Paired stage statistics and historical comparisons |
| [src/oauth.rs](src/oauth.rs) | Authentication challenge comparison and scoped discovery |
| [src/main.rs](src/main.rs) | CLI, stage comparison, timing rules, report rendering and unit tests |
| [src/trace.rs](src/trace.rs) | Parse HTTP captures, correlate exchanges and progress tokens |
| [src/baseline.rs](src/baseline.rs) | Snapshot and minimum tool availability checks |
| [src/live.rs](src/live.rs) | Streamable HTTP client, negotiation and JSON or SSE decoding |
| [examples](examples) | Synthetic captures used by the demo and tests |
| [tests/check.py](tests/check.py) | Black-box integration runner |
| [tests/fixtures.py](tests/fixtures.py) | Local synthetic origin and forwarding gateway |
| [tests/archive](tests/archive) | Archived HTTP pairs for repeatable regression tests |

## Build and test

The release was built with Rust 1.101.0. The dependency lockfile is included. Initial compilation needs access to crates.io. The optional Python integration runner uses the standard library only and binds to temporary loopback ports.

```sh
cargo build --release --locked
cargo test --locked
python3 tests/check.py target/release/mcpedge tests/archive
python3 tests/baseline.py target/release/mcpedge
python3 tests/oauth.py target/release/mcpedge
python3 tests/latency.py target/release/mcpedge
python3 tests/report.py target/release/mcpedge
python3 tests/diagnose.py target/release/mcpedge
python3 tests/performance.py target/release/mcpedge
python3 tests/verification.py target/release/mcpedge
```

The integration runner checks the executable against live synthetic fixtures and archived captures, including two known limitations where delaying only SSE comments is invisible in the recorded JSON-RPC messages. Timing assertions assume a lightly loaded machine. These tests establish behavior on known fixtures, not accuracy across real deployments.

## Native packages

For published versions, choose a matching ZIP and checksum from [GitHub Releases](https://github.com/Techietal/mcpedge-cli/releases). CI artifacts are temporary.


The [native CI workflow](.github/workflows/ci.yml) runs formatting, unit tests and the CLI and privacy suites on Linux x64, Windows x64 and Apple silicon macOS. GitHub Actions retains native ZIPs and SHA-256 files for 14 days. If using an Actions artifact, extract the outer archive and verify the inner ZIP before extracting it with the examples.

- Linux users can run `sha256sum -c *.zip.sha256`.
- macOS users can run `shasum -a 256 -c *.zip.sha256`.
- Windows users can compare `(Get-FileHash .\\*.zip).Hash` with the first field in `Get-Content .\\*.sha256`.

Run `./mcpedge --version` or `.\\mcpedge.exe --version` from the extracted folder. Packages are unsigned. For packaging use Python 3.11+ and run `python3 tests/private_build.py` to remap local paths, then run `python3 tests/release.py target/release linux-x64` with the matching platform name (`linux-x64`, `macos-arm64`, or `windows-x64`). See [CHANGELOG.md](CHANGELOG.md) for the release history.

## License and publication checks

Original MCPedge code is licensed under [MIT](LICENSE), copyright 2026 Techietal.
Third-party code retains its own terms. Native archives include upstream notices for the
locked crates and the Rust library. See [release safety](RELEASE-SAFETY.md) for
the checks to run before distributing a build.
