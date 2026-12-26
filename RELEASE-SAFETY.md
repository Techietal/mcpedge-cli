# Release safety

Use a clean checkout and a Rust toolchain with its library copyright file. Keep credentials,
real captures and generated reports outside the checkout. The embedded demo is synthetic.
Operator labels, notes, declared scopes and tool names may appear in reports.
Inspect every file before sharing it. Never submit live credentials in a bug report.

## Native test matrix

The [native CI template](ci/native.yml.example) is inactive in its template location. Review the pinned actions and repository permissions before activation. An authorized maintainer can install it as `.github/workflows/ci.yml` in a reviewed change. Check all three platforms on the intended release commit. Only use artifacts from a verified run.

## Candidate checks

Run these from the repository root using Python 3.11 or newer.

~~~sh
cargo fmt --check
cargo test --locked
python3 tests/private_build.py
python3 tests/privacy.py target/release/mcpedge
python3 tests/advisories.py
python3 tests/release.py target/release linux-x64
~~~

Use the native package target (linux-x64, windows-x64 or macos-arm64) and the .exe
suffix for Windows. The template repeats the remapped build before running the suites. The Linux
CI job checks OSV for exact public crates.io names and versions from Cargo.lock. It
excludes the workspace package. A missing response, incomplete results or advisory
requires review. Check that job before distributing any platform. A green job cannot
rule out unreported issues.

The access fixture records attempted RPC methods before validating them. Discovery
allows only server/discover and tools/list in the modern access fixture. The protocol
fixture also checks the legacy handshake. The privacy suite checks terminal output,
JSON, HTML, malformed inputs, cursors and tool result bodies with synthetic markers.

## Notices

The archive carries LICENSE verbatim. tests/notices.py collects the actual license,
notice, attribution and copyright files from locked dependencies across build targets,
including nested notices from ring, ureq and unicode-ident. It retains upstream terms
including the Unicode, ISC, BSD, Apache, MIT and CDLA notices. See THIRD-PARTY-NOTICES.txt
inside the ZIP. The Rust library copyright file is packaged separately. Review changes
to the dependency inventory and embedded sources on each upgrade.

## Before changing visibility

- Inspect every intended branch, tag, author address, CI log, release and downloadable
  asset. Scan history for secrets and manually review matches without printing values.
- Confirm the owner accepts publication of historical author metadata. Otherwise keep
  the history private and prepare a separate reviewed export.
- Review or retire earlier private binaries before changing visibility. New ZIP safeguards
  do not alter earlier assets. Never substitute binaries silently under an existing tag.
- Extract each candidate, verify checksums and inspect the example list, license,
  upstream notices and executable paths. Keep real customer or operator data out.
- Record all native job results and the advisory check for the exact commit. A successful
  local packaging test alone does not clear these checks.
