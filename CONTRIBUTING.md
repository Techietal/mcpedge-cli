# Contributing to MCPedge

Start with a reproducible difference between two observations. A good change tells the operator what changed, where it was first observed and what remains uncertain.

Start from the current `main` branch. For a public project, use a fork or a topic branch. For restricted access, work only in an authorized private checkout. Keep private material out of forks and public discussions. See [conduct](CODE_OF_CONDUCT.md) and [confidential reporting](SECURITY.md).

Before committing, review both author and committer identities with `git var GIT_AUTHOR_IDENT` and `git var GIT_COMMITTER_IDENT`. To keep a personal email private, use your GitHub-provided noreply address in this checkout. Check any co-author trailers as well.

## First change

Install stable Rust with Cargo and rustfmt, Git and Python 3.11 or newer. The first build fetches locked crates. From a clean checkout of the agreed base, run these commands in Bash. On Windows use Git Bash with Python available as python3 or substitute python and add .exe to the binary path.

~~~bash
git switch -c feature/explain-catalog-change
cargo fmt --check
cargo test --locked
cargo build --release --locked
python3 tests/privacy.py target/release/mcpedge
python3 tests/report.py target/release/mcpedge
~~~

Try a small exercise in a disposable checkout. Add a fictional third tool to examples/contracts/full.json. Run the command below. Expect exit 1, the same missing search tool and the same middleware-to-public boundary. The extra tool satisfies the minimum at the first two checkpoints. Revert just your exercise edit before starting real work.

~~~bash
./target/release/mcpedge diagnose --config examples/contracts/availability.toml
~~~

Good first contributions include clarifying an exit code in the [quick start](QUICKSTART.md), adding a synthetic catalog edge case in tests/baseline.py or improving the accessible labels of an offline report. Discuss changes to the CLI, JSON schema or dependencies before implementing them.

## What to test

| Change | Evidence to include |
|---|---|
| Discovery, auth or visibility | Run tests/protocol.py, tests/oauth.py or tests/access.py with the release binary. Show that discovery invokes no tools. |
| A diagnostic rule | Add a healthy control, a failure and incomplete evidence. Run tests/diagnose.py and tests/verification.py. |
| Timing | Compare a sustained change with a single spike. Run tests/latency.py and tests/performance.py. |
| Rendering or user input | Run tests/report.py and tests/privacy.py. Use synthetic markers in place of secrets. |
| Distribution or quick start | Follow [release checks](RELEASE-SAFETY.md). The packaging suite executes the documented shell examples. Review them before running. |

Pass the built executable as the first argument to each Python suite. Network fixtures require loopback sockets. Record blocked checks explicitly. Keep real endpoints and credentials out of tests. The [source guide](README.md) covers fixtures and architecture.

## Submit a focused change

1. Explain the user-visible problem and how to reproduce it using invented data. Use the [bug](.github/ISSUE_TEMPLATE/bug_report.md) or [feature](.github/ISSUE_TEMPLATE/feature_request.md) outline if templates are unavailable.
2. Run the relevant tests. For a fix, demonstrate the failure on the base revision and the passing case on your branch.
3. Check your Git author address, staged diff and file list. Exclude logs, personal paths, generated reports and local environments. Contributions must be yours to share under the [MIT license](LICENSE). Preserve third-party notices.
4. Open a pull request against the agreed base using the [review checklist](.github/PULL_REQUEST_TEMPLATE.md). State any compatibility impact and skipped checks.

Maintainers reproduce the example, review privacy and side effects, inspect the candidate checks and confirm the target branch before merging. Request changes when evidence is missing. Keep release and visibility decisions separate.
