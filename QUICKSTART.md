# MCPedge 0.3.0-beta.1

Find where an MCP tool disappears, restore the example catalog and verify the repair. Everything in this walkthrough runs locally with synthetic data. You need neither a server nor credentials.

**Security concern?** Read [SECURITY.md](SECURITY.md) before sharing anything. If you joined a private beta, reply only to your inviter. Keep findings out of issues and group messages.

## Get the package

If you already extracted the native ZIP, skip to **Run the demo**.

- **CI builds** — If you have a GitHub Actions artifact, extract its outer ZIP first. Match the commit and platform before testing.
- **Published builds** — Open [GitHub Releases](https://github.com/Techietal/mcpedge-cli/releases) and select exactly `v0.3.0-beta.1`. Download the native ZIP and its matching `.zip.sha256` file. If the tag is absent, this version is not available there. Do not use a source archive or an older build for this walkthrough.

Put both files in a fresh folder.

| System | Artifact |
|---|---|
| Apple silicon Mac | mcpedge-macos-arm64 |
| Linux x64 | mcpedge-linux-x64 |
| Windows x64 | mcpedge-windows-x64 |

Open a terminal in that folder. These builds are unsigned. Verify the source and checksum before executing them. Stop if the checksum fails or your system blocks execution. The checksum detects corruption and does not authenticate the publisher.

**macOS or Linux** (Bash)

~~~bash
(
  set -e
  case "$(uname -s)" in
    Darwin) platform=macos-arm64 ;;
    Linux) platform=linux-x64 ;;
    *) exit 2 ;;
  esac
  archive="mcpedge-0.3.0-beta.1-$platform.zip"
  if [ "$platform" = macos-arm64 ]; then
    shasum -a 256 -c "$archive.sha256"
  else
    sha256sum -c "$archive.sha256"
  fi
  mkdir mcpedge-beta
  unzip -q "$archive" -d mcpedge-beta
)
if [ "$?" -eq 0 ]; then cd mcpedge-beta; fi
~~~

**Windows** (PowerShell 7)

~~~powershell
$archive = 'mcpedge-0.3.0-beta.1-windows-x64.zip'
$expected = ((Get-Content "$archive.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
if (Test-Path mcpedge-beta) { throw 'Use a fresh folder' }
Expand-Archive $archive -DestinationPath mcpedge-beta -ErrorAction Stop
Set-Location mcpedge-beta
~~~

## Run the demo

From the extracted folder, run `./mcpedge --version` then `./mcpedge demo`. On Windows use `.\mcpedge.exe --version` and `.\mcpedge.exe demo`. Expect version 0.3.0-beta.1 and **DIFFERENCE**. The example delays progress updates until the call nearly finishes. **Exit 1 is intentional.** Exit 0 means the selected checks passed. Exit 2 means incomplete evidence or invalid input.

## Diagnose and verify a repair

Run one block below. It works on a temporary copy of the sample contract. The public checkpoint advertises one tool instead of two and lacks search. The first observed change is between middleware and public. Restoring the sample catalog clears both rules. Open review.html at the printed path to inspect both results.

**macOS or Linux**

~~~bash
(
  set -e
  lab=$(mktemp -d "$PWD/mcpedge-example.XXXXXXXX")
  cp examples/contracts/* "$lab/"
  code=0
  ./mcpedge diagnose --config "$lab/availability.toml" --json > "$lab/before.json" || code=$?
  [ "$code" -eq 1 ] || { echo "Unexpected diagnosis exit $code"; exit 2; }
  cp "$lab/full.json" "$lab/reduced.json"
  ./mcpedge verify --against "$lab/before.json" --config "$lab/availability.toml" --json > "$lab/check.json"
  ./mcpedge report "$lab/before.json" "$lab/check.json" --output "$lab/review.html"
  printf '%s\n' "$lab/review.html"
)
~~~

**Windows**

~~~powershell
$lab = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -Type Directory -Path $lab -ErrorAction Stop | Out-Null
Copy-Item examples/contracts/* $lab -ErrorAction Stop
.\mcpedge.exe diagnose --config "$lab/availability.toml" --json > "$lab/before.json"
if ($LASTEXITCODE -ne 1) { throw 'Expected a difference' }
Copy-Item "$lab/full.json" "$lab/reduced.json" -Force -ErrorAction Stop
.\mcpedge.exe verify --against "$lab/before.json" --config "$lab/availability.toml" --json > "$lab/check.json"
if ($LASTEXITCODE -ne 0) { throw 'Repair check failed' }
.\mcpedge.exe report "$lab/before.json" "$lab/check.json" --output "$lab/review.html"
if ($LASTEXITCODE -ne 0) { throw 'Report failed' }
Write-Output "$lab/review.html"
~~~

## Next steps and removal

Use `./mcpedge --help` for more commands. To list tools on a server you control, replace the example URL in `./mcpedge inventory --direct https://example.com/mcp`. Discovery lists names without calling tools. Treat names, labels and reports as private. Never put credentials in a URL. Review contracts before using --live. The --call flag can have side effects.

If the executable lacks permission on macOS or Linux, verify the archive and extract it with unzip to preserve permissions. If a report file exists, choose a new output path. To uninstall, delete the extracted folder and any temporary example folders you created. No service or system-wide installation is required.

[Release notes](CHANGELOG.md) · [License](LICENSE) · [Full source guide](https://github.com/Techietal/mcpedge-cli#readme)
