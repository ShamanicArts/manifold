# Security Policy

## Supported versions

Security fixes are provided for:

- **Stable `0.2.x` releases** (latest stable tag on the `main` branch).
- **Current nightly/prerelease builds** (`0.2.x-nightly.*`), as development
  previews of the next stable release.

Older tags and pins are unsupported; upgrade to the latest stable release
before reporting an issue if possible.

## Reporting a vulnerability

Please report security issues **privately** through GitHub Security
Advisories:

<https://github.com/ShamanicArts/manifold/security/advisories/new>

Do not open a public issue, pull request, or discussion for a suspected
vulnerability. Include:

- The affected version/tag and crate or package (`manifold-core`,
  `manifold-clap`, `manifold-vst3`, `manifold-auv3`, `manifold-web`,
  `@shamanicarts/manifold`, etc.).
- Platform/host details (DAW, OS, browser, Wasm runtime).
- A minimal reproduction (project, graph, import file, or crafted input).
- Impact assessment and any proposed mitigation.

We aim to acknowledge reports within a few business days and will coordinate
disclosure and a fix through the advisory.

## In scope

- Memory corruption, out-of-bounds access, undefined behavior, or crashes on
  the audio thread in native plug-ins (CLAP, VST3, AUv3), `manifold-core`,
  `manifold-native`, or Wasm hosts.
- Authorization, origin, or network-boundary flaws in the Remote UI / host
  services (for example preview servers or control endpoints accepting
  unintended access, path traversal, or cross-origin write access).
- Denial-of-service in parsers and project/import paths (malformed manifests,
  graphs, presets, PsychoScript/JS sources, WAV/sample inputs, or crafted Wasm
  modules causing unbounded CPU/memory use or hangs).
- Supply-chain issues in release artifacts (for example tampered tarballs or
  CI publishing credentials/token exposure).

## Out of scope

- Bugs that require loading a malicious plug-in the user explicitly installed
  outside Manifold's host boundary, unless they cross a Manifold isolation
  guarantee.
- Denial of service from intentionally huge user-authored projects on the
  user's own machine without a boundary bypass.
- Vulnerabilities in third-party DAWs, browsers, operating systems, or
  unrelated npm/crates.io packages with no Manifold-specific impact.
- Social engineering, physical access, or issues only reproducible with
  unsupported versions.
