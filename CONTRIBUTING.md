# Contributing to Manifold

Manifold is an MIT-licensed audio engine and plug-in framework. Contributors
working **on** this repository should read [`AGENTS.md`](AGENTS.md) first: it
documents the architecture, real-time audio rules, typed multi-port routing,
the `manifold-node-v1` contract, and the node catalog / `SKILL.md` parity
requirements.

## License policy

- Manifold is **MIT-only**. Do not introduce GPL, LGPL, or AGPL dependencies
  (for example `rusty_link`) anywhere in `Cargo.toml` or `Cargo.lock`.
- Do not vendor upstream crates under `vendor/` and do not commit prebuilt
  `.bundle.js` files; CI rejects both.
- Add a dependency only when it earns its place and stays compatible with the
  MIT-clean dependency graph.
- If you add a dependency with attribution, font, Unicode, or weak-copyleft
  terms, update [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

## Commit attribution

Commits must be authored by the human contributor responsible for the change.

- **No `Co-Authored-By:` trailers.**
- **No AI/agent/bot names or emails** as author or committer.
- CI's `commit-attribution` check rejects both and fails the build.

## Local build and verification

Run the checks matching your change before opening a pull request. A typical
Linux contributor loop is:

```sh
# Rust formatting, lints, and tests
cargo fmt --all --check
cargo clippy $RUST_PACKAGES --all-targets -- -D warnings
cargo test $RUST_PACKAGES

# WebAssembly runtimes and packs
./scripts/build-wasm.sh
./scripts/build-prepared-wasm.sh

# JS/TS checks and Node tests
npm --prefix packages/manifold ci
npm --prefix web install
npx --prefix web tsc --project packages/manifold/tsconfig.json
npm --prefix web test
npm --prefix web run format:check
npm --prefix web run build
npm --prefix web run build:editor
```

`RUST_PACKAGES` and the full platform matrix (including macOS/Windows native
plug-in checks and the lean `cargo check -p manifold-core --no-default-features`
build) are listed in [`AGENTS.md`](AGENTS.md).

When changing public JavaScript/TypeScript APIs, entrypoints, packs, or
primitives, keep `skills/manifold/SKILL.md` and `skills/manifold/references/*`
byte-identical to their `packages/manifold/` counterparts:

```sh
diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md
diff -ru skills/manifold/references packages/manifold/references
```
