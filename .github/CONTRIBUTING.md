# Contributing to Athena

Start with a [bug report or feature request](ISSUE_TEMPLATE/) describing the device workflow. Do not include real
identifiers, credentials, command history or private screenshots. Follow [Security](SECURITY.md) for vulnerabilities.

## Build and check

Use the Rust version declared in [Cargo.toml](../Cargo.toml) with rustfmt and clippy. On Linux the build needs only a C
compiler and `pkg-config`; the Android check also needs the SDK, NDK and cargo-ndk the [quality gate](workflows/ci.yml) installs.

```sh
cargo install cargo-nextest --version 0.9.140 --locked
cargo install cargo-audit --version 0.22.2 --locked
cargo install cargo-deny --version 0.20.2 --locked
cargo xtask gate
cargo xtask android-check
cargo deny --locked check
```

The gate runs formatting, workspace Clippy with warnings denied, nextest, doc tests and the RustSec audit; `android-check`
lints the Android-only code for the phones and runs the app's JUnit tests. Neither exercises a physical phone or installs a
build. Use a disposable state folder with `--home` or `ATHENA_HOME` for
experiments. Never use another person's devices for a test.

## Changes

- Keep access checks in the host. A cached name, a selected device and a capability advertised earlier are not grants.
- Keep command-line and window behavior on the same session and protocol paths. Document wire changes and behavior with older peers.
- Exercise success, cancellation and refusal. For UI work, try short and overflowing histories, the on-screen keyboard and device switching.
- For a vendored change, record the upstream revision and the reason in that component's patch notes. Do not format unrelated vendor files.
- Use [the demo](../docs/desktop.md) for public images. The default window can display real device data.

Open a focused pull request with the checks you ran and anything you could not verify. A maintainer can apply the
`run:ci` label to run the full gate on a fork revision. Release workflows are manual; a pull request needs no signing secrets.
