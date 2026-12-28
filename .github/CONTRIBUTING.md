# Contributing to Athena

Start with a [bug report or feature request](ISSUE_TEMPLATE/) describing the device workflow. Do not include real
identifiers, credentials, command history or private screenshots. Follow [Security](SECURITY.md) for vulnerabilities.

## Build and check

Use the Rust version declared in [Cargo.toml](../Cargo.toml) with rustfmt, clippy and the target `wasm32-unknown-unknown`, which
Athena's own [extensions](../docs/extensions.md) are built for. On Linux the build needs only a C
compiler and `pkg-config`; the Android check also needs a JDK (17 or newer) and the SDK, NDK and cargo-ndk the [quality gate](workflows/ci.yml) installs.

```sh
sh scripts/install-ci-tools.sh cargo-nextest cargo-audit cargo-deny   # x86_64 Linux; elsewhere: cargo install --locked
cargo xtask gate
cargo xtask android-check
cargo deny --locked check
```

The gate runs formatting, workspace Clippy with warnings denied, nextest, doc tests, the extensions and the RustSec audit; `android-check`
lints the Android-only code for the phones and runs the app's Java tests. Neither exercises a physical phone or installs a
build. Use a disposable state folder with `--home` or `ATHENA_HOME` for
experiments. Never use another person's devices for a test.

`cargo xtask android-trial` builds the app as `ro.athena.trial`, which is installed beside the Athena that a phone's person uses
and shares nothing with it. With `x86_64` after it, that task and `android-dev` build for an emulator.

## Changes

- Keep access checks in the host. A cached name, a selected device and a capability advertised earlier are not grants.
- Keep command-line and window behavior on the same session and protocol paths. Document wire changes and behavior with older peers.
- Exercise success, cancellation and refusal. For UI work, try short and overflowing histories, the on-screen keyboard and device switching.
- For a vendored change, record the upstream revision and the reason in that component's patch notes. Do not format unrelated vendor files.
- Use [the demo](../docs/desktop.md) for public images. The default window can display real device data.

Open a focused pull request with the checks you ran and anything you could not verify. A maintainer can apply the
`run:ci` label to run the full gate on a fork revision. Release workflows are manual; a pull request needs no signing secrets.
