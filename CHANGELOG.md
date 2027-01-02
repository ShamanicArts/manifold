# Changelog

All notable changes to **Manifold** (`@shamanicarts/manifold` and the Rust workspace crates) are documented in this file.
Release notes are generated automatically on every `vX.Y.Z` release via `scripts/generate-changelog.mjs`.

## [v0.2.70] - 2027-01-02

> JS/JSR: `0.2.70` · Rust crates: `0.2.70` (lockstep Rust crates + JSR)

### Added

- **daw, fx, web:** Wave 3 live-performance primitives (MidiClip 2..16 quantized bank, Compressor soft-knee & sidechain HPF/LPF) (#149) ([`0461351b`](https://github.com/ShamanicArts/manifold/commit/0461351b28b731188fec6e82ce4acc79c8493a72))
- **fx, spectral:** Wave 2 live-performance primitives (Stutter SubdivideLatched, MicroLooper tempoSync/4s, PitchSyncMangler retuneMs/confidenceCv) (#148) ([`4c42ec67`](https://github.com/ShamanicArts/manifold/commit/4c42ec67fcca89a1c237313c6893c3aadc5a0e1d))
- **core, looper, web:** Wave 1 live-performance primitives (multi-slot MorphBank, PCM slice transfer, LoopLayer) (#146) ([`77ea3f74`](https://github.com/ShamanicArts/manifold/commit/77ea3f7402b48a35e622e5c8fc9081fdb67a237c))
- **installer:** generic MIT packaging factory & reusable installer host adapters (#151) ([`944c4149`](https://github.com/ShamanicArts/manifold/commit/944c4149ed38c5e920fb33f447f4945d02ab7803))
- **plugin-host, native-gui:** add opt-in host diagnostics reporter, WebView fallback banner, and ubuntu-24.04 shell floor (#145) ([`2bc9d4e2`](https://github.com/ShamanicArts/manifold/commit/2bc9d4e29e3c37ec6034c42063fbefb85b75b7ef))
- **pattern, morph:** add @shamanicarts/manifold/pattern DSL and JS+Rust headless MorphPhysics (#143) ([`aa72cf36`](https://github.com/ShamanicArts/manifold/commit/aa72cf36498d4f6501e4ebfee46311a347c77928))
- **daw, looper, sampler:** add AutomationLane A/B bar-deadline arrival, looper undo/crossfade/octave/origin, and sampler live receipt (#140) ([`204ea537`](https://github.com/ShamanicArts/manifold/commit/204ea537404a63150c5bb8a08d341f6c60f894c9))
- **ydsp:** wire manifold/ydsp pack across native 3-OS shells, call_indirect Wasm, and JS/TS (#139) ([`10e2f79b`](https://github.com/ShamanicArts/manifold/commit/10e2f79b13d6d33504a75b9f42c7d5072d2027df))
- **ydsp:** add opt-in manifold-ydsp live-JIT adapter crate for YUP yup_dsp_jit ([`2571ae42`](https://github.com/ShamanicArts/manifold/commit/2571ae421c6c0d74fc57f261e3663cc558140993))
- **cli, test-host, preview:** add manifold lint, createMockPluginHost, and resilient preview hot-reload (#125) ([`6cfd8e5b`](https://github.com/ShamanicArts/manifold/commit/6cfd8e5b89702e9dcf802d42abf21e8008540d7a))
- **cli:** add manifold verify single-command verification and seeded fuzz gate (#128) ([`6148d177`](https://github.com/ShamanicArts/manifold/commit/6148d177b88e14861303fa66b649728c3dd9926f))
- **ui:** add plugin-wide GPU toggle and mountShaderSurface primitive (#123) ([`fb8ed631`](https://github.com/ShamanicArts/manifold/commit/fb8ed631032a88911c826e3c6008182562300a92))
- **clap, vst3, host:** enable CLAP WebView resize/get_resize_hints and VST3 fixed-aspect side-grip checkSizeConstraint (#126) ([`e231cbdd`](https://github.com/ShamanicArts/manifold/commit/e231cbdd6c51299c290780d7e460beb944e3c310))
- **vst3, clap, ui:** wire native DAW parameter context menus (IComponentHandler3 + CLAP_EXT_CONTEXT_MENU) (#124) ([`abed524c`](https://github.com/ShamanicArts/manifold/commit/abed524c8eaae77470f571a496d7e24c5e9ce115))
- **host, ui:** persist bounded non-audio editorState across DAW window close/reopen ([`565afc2a`](https://github.com/ShamanicArts/manifold/commit/565afc2aae9c885e7c2c781fd787e5361afdbac9))
- **host, native-gui:** automatically downgrade parameter-only editor refreshes to parameters-delta frames ([`c43ffe04`](https://github.com/ShamanicArts/manifold/commit/c43ffe04d3290f09deea8f79af7608ebde54238f))
- **ui, host:** add shared Ctrl+wheel fine control, closed-dropdown wheel, smart unit parsing, native egui wheel, and event-driven parameters-delta push ([`7b236046`](https://github.com/ShamanicArts/manifold/commit/7b236046ad55b22c18930fb6a9448c1b6a9b0f45))
- **hub, remote:** serve /__manifold/* from manifold hub and honor __MANIFOLD_SESSION_HUB__.wsPath in Rust and JS WS connectors ([`43c6583c`](https://github.com/ShamanicArts/manifold/commit/43c6583c107a4f5c5cc4db09ec5be0959c06e06f))
- **services, host, cli:** add Stage 1 session registry, single-port manifold hub multiplexer, aggregated OSCQuery, and pure-MIT mDNS ([`65cb8620`](https://github.com/ShamanicArts/manifold/commit/65cb862088bd7f32aaa91d721a95ad55184295b2))
- **pkg, cli:** export @shamanicarts/manifold/remote-utils subpath and support bundle unwrapping + repeatable --define in manifold bundle-ui ([`21551ed0`](https://github.com/ShamanicArts/manifold/commit/21551ed09b0280c2a9d55de70af2839f7099fbf1))
- **browser, cli:** add headless createDualHostPlayer, createRemoteViewportFit, encodeQrMatrix, and manifold bundle-ui ([`d2ef59b9`](https://github.com/ShamanicArts/manifold/commit/d2ef59b99b2664b557a625787fdd6ce28a6fff05))
- **catalog, export:** unify self-documenting primitive metadata and portable 3-OS prebuilt bundle assembler ([`c99af28f`](https://github.com/ShamanicArts/manifold/commit/c99af28fd27f75afbc199838c9bf9af4d86b4b2e))

### Performance

- **ci:** keep all CI jobs under 5 minutes (strip debuginfo, nextest, fix slow test loops) (#144) ([`689e5d64`](https://github.com/ShamanicArts/manifold/commit/689e5d64e08f0603167188c27a17543f960d37e7))

### Fixed

- **plugin-host:** default WEBKIT_DISABLE_DMABUF_RENDERER=1 for Linux manifold-editor on XWayland (#147) ([`9c318ec3`](https://github.com/ShamanicArts/manifold/commit/9c318ec3684851d36cb7b2c14317c12761bcb9d8))
- **editor, sampler:** bound-queue WebView2 resource uploads, init OLE for Windows drops, and hide startup flash ([`fd7cb8bc`](https://github.com/ShamanicArts/manifold/commit/fd7cb8bc9d468cbee0a7c069ad00d4c40b788df2))
- **ydsp:** Windows MSVC CMake path handling and YUP/AsmJit/SLEEF/xsimd/zlib third-party notices (#142) ([`9fbc01b2`](https://github.com/ShamanicArts/manifold/commit/9fbc01b2df16a5307ec5382f13a9289135332b17))
- **cli, lint:** handle MIDI-enabled effects, slow-bloom reverb tail extension, poly node budgets, custom webViews, choiceValues, and --help exit codes ([`001c82af`](https://github.com/ShamanicArts/manifold/commit/001c82af8f42c6318b72c2cd48bc04d17c64163e))
- **ui, cli:** follow global gpu mode for gpu:'auto', parse unitless [0..1] percentages, and detect zero-input generators in verify ([`8f7d972b`](https://github.com/ShamanicArts/manifold/commit/8f7d972b0d47cd991ce2707c571c443331bc8dd6))
- **ui, editor:** expose isGestureActive, guard toggle/button right-click, forward WebView errors, and set dark WebView background ([`20a59823`](https://github.com/ShamanicArts/manifold/commit/20a59823eee1e6e4d630c0ad9a19d7b29ca28c0f))
- **ui, native-ui:** read raw egui MouseWheel for Ctrl+wheel/detents and pass real bounds to percentage parser ([`3ffcce20`](https://github.com/ShamanicArts/manifold/commit/3ffcce20b559c6b60cd0959cc6e611304ca1724c))
- **mdns, tests:** replace local machine hostname with studio-host in doc comment and mDNS test ([`1e2bfd1f`](https://github.com/ShamanicArts/manifold/commit/1e2bfd1fb386eb23769d8f657b645e0fa3f63de0))
- **hub:** inject __MANIFOLD_SESSION_HUB__ right after <head> so early boot scripts see wsPath ([`19755995`](https://github.com/ShamanicArts/manifold/commit/19755995fa57a5a6faa1e6d97c6543230375ea67))

### Changed

- optimize release & CI happy path (drop opt-in YDSP CMake/WASM from default shells, parallelize release & verify) ([`6ab172d9`](https://github.com/ShamanicArts/manifold/commit/6ab172d972d0a42ecc6a85aa2a51c4b25c669f3b))
- **hub:** assert __MANIFOLD_SESSION_HUB__ injects before early <head> scripts ([`d933c326`](https://github.com/ShamanicArts/manifold/commit/d933c32659653703ba2b514be9da52a7251cd22c))
- **dsp, browser, docs:** fix f32 ULP smoothers, split bridge/host monoliths, lazy-load acorn in package.js, warn on 256-slot mod budget, and add minimal examples ([`d5102779`](https://github.com/ShamanicArts/manifold/commit/d5102779e7631e796b3714ddd06da28bcdcb7da5))

**Full Changelog:** [`v0.2.69...v0.2.70`](https://github.com/ShamanicArts/manifold/compare/v0.2.69...v0.2.70)

## [v0.2.69] - 2026-12-30

> JS/JSR: `0.2.69` · Rust crates: `0.2.69` (lockstep Rust crates + JSR)

### Added

- **confined, reflection:** preserve structured GraphContractError details, add versioned reflection snapshot, and reuse warm PsychoScript sessions ([`e8cbd8b8`](https://github.com/ShamanicArts/manifold/commit/e8cbd8b812539efdf39d9574748831f4582cb609))
- **remote:** relay live Host CPU and output meters to Remote Client and emit manifold-remote-status event ([`dacf56bc`](https://github.com/ShamanicArts/manifold/commit/dacf56bc7a7e1f4d315bf8ff158c1c89957b20b3))
- **native:** wire native Full Plugin UI Remote Mode across CLAP and VST3 ([`2b758fc0`](https://github.com/ShamanicArts/manifold/commit/2b758fc018e3c7edff93e8840be1bf375382d241))
- **ui, remote:** enable full multi-touch across all UI controls and add zero-lowering Dumb Remote Client with batched parameter frames ([`540c78e3`](https://github.com/ShamanicArts/manifold/commit/540c78e3c63b78ac43036e4399cbeb3e704c6ba9))
- **remote:** add generic opaque app-state/app-message sync channel, Host->Remote mod-route mirroring, and shared-port OSCQuery ([`a9e37177`](https://github.com/ShamanicArts/manifold/commit/a9e3717737c068875d1c201536af8c8e07abbb27))
- **remote, mcp, ui:** LAN/Tailscale OSC, Full Plugin UI remote mode, per-plugin MCP, and Settings Panel ([`ba19968b`](https://github.com/ShamanicArts/manifold/commit/ba19968b3657939826eb447ad51b5e4527a39d92))
- **morph, modulation, plugin-host:** unified MorphBank slot allocator, shared compiler & editor metadata round-trip ([`c255e440`](https://github.com/ShamanicArts/manifold/commit/c255e4400ebdc3de33b711d40f8b3886e6f5658d))
- blur pointer-activated instrument buttons, toggles, steppers, and segmented controls ([`babb131a`](https://github.com/ShamanicArts/manifold/commit/babb131aa5ad49cfb22cc7d1467445d1a2a5ec36))
- fix dropdown highlight specificity and stop closed triggers hijacking QWERTY play ([`1fa9d4b9`](https://github.com/ShamanicArts/manifold/commit/1fa9d4b9bb334f9f88a6ac805cfa0728de132a8b))
- **morph, sampler:** multi-hop prewarm, log morph, gate-linked discrete switches, site modRoutes, and SampleInstrument pingPong/live-swap ([`3291ca06`](https://github.com/ShamanicArts/manifold/commit/3291ca068e55ed0a5514718549e598da01888914))
- **ui, docs:** migrate all 11 standard UI controls to pure DOM + inline SVG, add SVG skin contract, modulation dirty-gating, and self-documenting reference generator ([`f6b807ca`](https://github.com/ShamanicArts/manifold/commit/f6b807ca745f1051db49828f8eff7c579980d984))

### Performance

- **core:** O(1) mod-route depth fast path, MorphBank settle skip & Mseg Blood lowering fix ([`6e3b81e7`](https://github.com/ShamanicArts/manifold/commit/6e3b81e759f38ea6e3dad59939407bff3c3e494a))
- **dsp, core, host:** fix WavetableOsc f32 ULP stall + 1U path, chunk Mseg LFOs, 64-sample non-feedback mod sub-block, gate headless FFT ([`440134fa`](https://github.com/ShamanicArts/manifold/commit/440134fa5c4a79ab2701fe444d97bb9d82638d61))
- **core:** fix idle-tail FX thrash, hoist voice sleep skip, add full-block idle and CustomNode FM/PM demand gating ([`4015fa5f`](https://github.com/ShamanicArts/manifold/commit/4015fa5fcd264b92f5c66d26e9c8cb8ea664c9f1))
- **ui:** lazy SVG knob variants/ticks, shared defs, and unclipped compact knob flex layout ([`745be5b5`](https://github.com/ShamanicArts/manifold/commit/745be5b57409ea5b412d3e7d0ee17014275c5445))

### Fixed

- **confined, reflection:** fix warm session dirty-check ordering and pooled limits.timeoutMs leak; add structured widget optionFields/overloads ([`198bd31c`](https://github.com/ShamanicArts/manifold/commit/198bd31ca4463671f8af3052325a63bcc7aa50d0))
- **remote:** read live #defaultTapNodeId on each network meter pump tick ([`7c818030`](https://github.com/ShamanicArts/manifold/commit/7c8180303224c2c7e592f0d055b0885830beed33))
- **preview-bridge:** apply upstreamAppPath/appPath and upstreamOrigin/appOrigin in configure() ([`13ff399d`](https://github.com/ShamanicArts/manifold/commit/13ff399dda40fb616814d15339204240a595cbb2))
- **remote:** re-hydrate Remote Client catalog and reset stale bridge state on Host plugin switches ([`2cac1d29`](https://github.com/ShamanicArts/manifold/commit/2cac1d296f3dc58198ffc998f3d12a32a779696b))
- **preview-bridge:** enforce loopback Host/Origin on local MCP and restrict WS host role, update TS types and SKILL.md ([`ffb3ca81`](https://github.com/ShamanicArts/manifold/commit/ffb3ca8153a4002a18eb42ecedbdb7af55ff9619))
- **fx, plugin-host:** unity small-signal ModDelay saturation, preserve staged state on pre-process save, and bump zvariant 5.15.2 ([`94ac564b`](https://github.com/ShamanicArts/manifold/commit/94ac564b3318da3f1f3965031b950ca66ea9c286))
- **native:** unwrap network.configure payload, forward status IPC, and publish live DAW CPU metering ([`f1e454d6`](https://github.com/ShamanicArts/manifold/commit/f1e454d65043a894c6cabcd8bbc9761c0e056c06))
- **remote:** preserve control scale and choiceValues across WS snapshot hydration ([`7091b21c`](https://github.com/ShamanicArts/manifold/commit/7091b21c28d72e3f25a4a41b9ef5cabf1937a9b1))
- **mcp, browser:** fix Browser MCP audition_notes, live list_mod_routes, list_presets/apply_preset, and live audio meter telemetry ([`c204b5ed`](https://github.com/ShamanicArts/manifold/commit/c204b5ed2f97a91444f075e9c20f5a0bd2330870))
- **remote, osc:** eliminate bidirectional WS/OSC f32 echo loops, stabilize sticky OSC/OSCQuery ports, and expose onMorphState ([`d3bf85f5`](https://github.com/ShamanicArts/manifold/commit/d3bf85f5f6d36f98ca9d17aeca87a0c149cfaac9))
- **preview-bridge:** 302-redirect Full Plugin UI root to upstream sub-path so relative assets resolve ([`d9fb75d6`](https://github.com/ShamanicArts/manifold/commit/d9fb75d6a0bf1e0e40c506a88bcf13e8b67e4726))
- **browser:** make Full Plugin UI Remote Mode ready with zero-AudioContext remote host adapter ([`fbd3434e`](https://github.com/ShamanicArts/manifold/commit/fbd3434e5a4dc7b44d9daebdd0f9f0348e519c74))
- **morph:** read post-mod effective axes, serialize locks, publish ACK state ([`7a9743b8`](https://github.com/ShamanicArts/manifold/commit/7a9743b8d656a7aeaf4ffab3ec684360b6ead139))
- **plugin-host, core:** preserve headless mod telemetry with active routes & stop per-block demand_dirty thrash ([`79a7e04f`](https://github.com/ShamanicArts/manifold/commit/79a7e04f226aa0ca9d2ef02eab542db1340a81b8))
- **native:** honor signal.idleSleep in NativeProject::prepare, sparse arp scan, and 0-voice SampleInstrument early-out ([`408ac49d`](https://github.com/ShamanicArts/manifold/commit/408ac49d94b1f16b15e499c5d38e7747a7b117d4))
- **core, ci:** support CV-modulated MidiArpeggiator params and require CARGO_REGISTRY_TOKEN on stable releases ([`dd593ad4`](https://github.com/ShamanicArts/manifold/commit/dd593ad40c58fc214354f2870687fc3a461ab3de))

### Changed

- **package:** export ./ui-spec.json in packages/manifold/package.json ([`e809f2d6`](https://github.com/ShamanicArts/manifold/commit/e809f2d6a652c4eea5376ee43ba4e2b0fe204dfd))
- **manifold:** remove reflection.js and --snapshot ahead of v0.2.69 ([`82514f89`](https://github.com/ShamanicArts/manifold/commit/82514f8936aa7fc495c46d9adbd46ac33228582e))
- **phase-vocoder:** assert invalid-parameter code and named fftOrder error message ([`d2b8c884`](https://github.com/ShamanicArts/manifold/commit/d2b8c884fd0c38eacf1540c97368d1f2016b0b07))
- **remote:** disable HTTP keep-alive socket reuse in remote-and-mcp.test.js across sticky-port server restarts ([`17c3abb8`](https://github.com/ShamanicArts/manifold/commit/17c3abb85b4cdf08676f2395651c0485796e35c3))
- **ui:** remove plugin-settings panel and exports from manifold ([`c3d08710`](https://github.com/ShamanicArts/manifold/commit/c3d087108ca6d856f6bcc99ac3b6b39fec59d27f))
- **arp:** stop bypassed MidiArpeggiator from latching external trigger edges ([`a9037b34`](https://github.com/ShamanicArts/manifold/commit/a9037b34a516d2e1fa76cff9f41546addbf6c191))

**Full Changelog:** [`v0.2.68...v0.2.69`](https://github.com/ShamanicArts/manifold/compare/v0.2.68...v0.2.69)

## [v0.2.68] - 2026-12-28

> JS/JSR: `0.2.68` · Rust crates: `0.2.68` (lockstep Rust crates + JSR)

### Added

- **native, presets:** add Layer 1 RT zero-alloc live swap/relink proof and Layer 2 preset-library-v1 cross-runtime implementation & fixtures ([`0673febc`](https://github.com/ShamanicArts/manifold/commit/0673febc788dff3c63d84821adb0ab66454d48f2))
- **primitives:** open composable CV/audio/trigger/scaleMask seams across Batches A-F ([`33dac073`](https://github.com/ShamanicArts/manifold/commit/33dac073c2b4988b91c3ac71095e12bf832c037f))
- **core:** upgrade midiArpeggiator with orthogonal controls and open CV seams ([`8a2ebf4e`](https://github.com/ShamanicArts/manifold/commit/8a2ebf4ea69913b52cddc881153ba2d0a6985e04))
- **device-state-v1:** implement Layer 1 container/state/MFR1 contract, §7 conformance fixtures & §1.1 exports ([`d8418017`](https://github.com/ShamanicArts/manifold/commit/d841801706e52f69da73f49dfaf2eba4c5652a42))
- **wave5:** Blood Wasm ABI v1, DSP glides/cubic, parallel threshold, iOS recovery & supply-chain checksums ([`7f3cefe7`](https://github.com/ShamanicArts/manifold/commit/7f3cefe7ec6749e116c833e3436961f15cd03e9c))
- **ui, native-gui, node:** 28-theme WCAG contrast parity, reduced motion, X11 idle backoff & shared ABI caps ([`e9e3e296`](https://github.com/ShamanicArts/manifold/commit/e9e3e2968aa633949944b17996cf464342357f30))
- **js:** expose voices.controls.voiceMode when poly() sets voiceMode ([`6df0f4d3`](https://github.com/ShamanicArts/manifold/commit/6df0f4d3ed6f2be79fe871006afe302ba259e76a))
- **core, host, js:** audio-thread RT MorphBank with silent pre-warm/locks and native VoiceAllocator Mono/Legato ([`3481e64b`](https://github.com/ShamanicArts/manifold/commit/3481e64b1b251e8d94e77174a9ffbb0417ea8eb0))

### Performance

- **core:** hoist Mixer pan sin_cos with chunked glide interpolation and add PC-058d control-domain demand gating for CvSelect/CvMath(Multiply) ([`cc41357a`](https://github.com/ShamanicArts/manifold/commit/cc41357aa89aa4f8a620e8b686ffda04cfec8feb))
- **core, dsl:** zero-memset sleeping nodes, hoisted SpanContext, gated demand_dirty, Mixer bus skip, Voronoi Studio 1% floor, and poly partials inputs ([`f4230cbd`](https://github.com/ShamanicArts/manifold/commit/f4230cbda4fe3ce9ab156e797dffddf7966b746a))
- **core, native, clap, ci:** coalesce dense MPE events, index live state transfer, chunk offline ramps, and harden RT/CI edges ([`e5fec466`](https://github.com/ShamanicArts/manifold/commit/e5fec466dfa8f4eb86f50b328479cf79341cda55))
- **workspace:** cache per-node param specs and O(1) endpoint target index in GraphWorkspace.setParameter ([`d4712c5c`](https://github.com/ShamanicArts/manifold/commit/d4712c5c6a83a842d3b1a65bfcdc5d92e8205f47))
- **core, spectral, browser:** O(1) parameter-batch + SAB ring batching, unwired MIDI voice_owner, sine-bank QualityTier ([`c8131ac8`](https://github.com/ShamanicArts/manifold/commit/c8131ac8980ec013b6f34da79cbeebfccc83c868))

### Fixed

- **fx:** use 8-grain pool in ReverseDelay so LFO timeMs modulation never overwrites active grains ([`93fa3456`](https://github.com/ShamanicArts/manifold/commit/93fa34562579a8a5717525d9e11124a29b2d24fa))
- **core, fx:** smooth LinearBlend, Panner, TimeShaper, MultibandDynamics, StereoDelay + accept preset-library-v1 spec ([`76839779`](https://github.com/ShamanicArts/manifold/commit/768397796fee53e5385894ae6b04d66c84e6d863))
- **spectral, core, blood, dsl:** harmonic shiftMode, pitch-sync formant/alternator, PC-058d CV-zero demand sleep, poly audio inputs, and manifold-blood lowering ([`44371d3b`](https://github.com/ShamanicArts/manifold/commit/44371d3bf37e69cc6b16f5c833d4e2aaa2345642))
- **clap:** satisfy clap-validator default values, unbound slot state reproducibility, and out-of-range value clamping ([`8ab21ae0`](https://github.com/ShamanicArts/manifold/commit/8ab21ae055c314a67cb26b202084e89c384b9a0d))
- **ci:** gate wave5 lowerer test behind feature and unpack clap-validator tar.gz ([`d518f915`](https://github.com/ShamanicArts/manifold/commit/d518f91534834b0a559dc0ff1c8b174ac6be34db))
- **dsp:** Wasm32 denormal protection, cubic Hermite resampling, click-free glides & pan law ([`0f11917b`](https://github.com/ShamanicArts/manifold/commit/0f11917bdf8393e555179c583d5566eac4509c97))
- **pack-daw:** keep AutomationLane::apply_command Blood-lowerable without as_chunks ([`f71fc2b8`](https://github.com/ShamanicArts/manifold/commit/f71fc2b89ee4338a9948ad071137f34c0806a3cd))
- **security, rt, cli:** harden FFI/plugin boundaries, browser safety, native GUI classes, and CLI ergonomics ([`01ea20f3`](https://github.com/ShamanicArts/manifold/commit/01ea20f34d397562f6b444c401c31ca5104cb896))
- **spectral:** use Blood-lowerable set_quality_tier on SineBank ([`19bba0ad`](https://github.com/ShamanicArts/manifold/commit/19bba0ad0ebbb2a217f128c873673093d3b2e6f3))

### Changed

- **confined:** regenerate confined-bundle.generated.js for GraphWorkspace O(1) cache ([`8d0d959c`](https://github.com/ShamanicArts/manifold/commit/8d0d959cb0657a39c4f47740a8bbc6baffca8758))
- **spectral:** iterate slice directly in SineBank Eco floor loop for clippy 1.101 ([`fe9935a9`](https://github.com/ShamanicArts/manifold/commit/fe9935a90b7a242ddaf7fa6b07788dc89019b7d1))

### Documentation

- **skill:** document @shamanicarts/manifold/presets Layer 2 entrypoint in SKILL.md ([`5893e1e6`](https://github.com/ShamanicArts/manifold/commit/5893e1e6c92f4e10091a87865cbe1584eb33bec8))
- **readme:** add Building from Source section explaining Rust/WASM, CLI, and plug-in builds ([`d2fd8d0d`](https://github.com/ShamanicArts/manifold/commit/d2fd8d0d34b7c85ed5f137ae9769a10b49976563))
- **spec:** mark device-and-state-v1 RFC as Accepted (signed off) ([`796a9dab`](https://github.com/ShamanicArts/manifold/commit/796a9dabd17978e187c424b1c6765d223ab5ecba))
- **spec:** refine device-and-state-v1 RFC (retainedAssets, graph target, MFR1 caps & package boundaries) ([`53a0cb5c`](https://github.com/ShamanicArts/manifold/commit/53a0cb5c78e9aa2bfe79552b2436b48efeba69d9))
- **spec:** draft Layer 1 DeviceContainer & StateSnapshot v1 RFC ([`3e19e63d`](https://github.com/ShamanicArts/manifold/commit/3e19e63d097507625ef1a5e9e70b6a79701e94cf))

**Full Changelog:** [`v0.2.67...v0.2.68`](https://github.com/ShamanicArts/manifold/compare/v0.2.67...v0.2.68)

## [v0.2.67] - 2026-12-26

> JS/JSR: `0.2.67` · Rust crates: `0.2.66` (JS/CLI release)

### Fixed

- **ui:** responsive narrow mountLoudnessMeter and split-contrast compact-slider ink ([`6d0105f7`](https://github.com/ShamanicArts/manifold/commit/6d0105f74c9f601408beda8185e52c5c4091d24a))

**Full Changelog:** [`v0.2.66...v0.2.67`](https://github.com/ShamanicArts/manifold/compare/v0.2.66...v0.2.67)

## [v0.2.66] - 2026-12-26

> JS/JSR: `0.2.66` · Rust crates: `0.2.66` (lockstep Rust crates + JSR)

### Fixed

- **ui:** enforce keyboard-only focus rings across web and native egui (never mouse or touch) ([`e7b3e4f9`](https://github.com/ShamanicArts/manifold/commit/e7b3e4f901b73b907c8f686be6b676e9567b9dcd))
- **services:** wait for tiny_http listener socket close in RemoteUiServer::stop ([`111cfd0e`](https://github.com/ShamanicArts/manifold/commit/111cfd0e14ce35fa8bf8d38cec12195d410509aa))
- **ui:** scope openPageOverlay inert to rootEl and protect options.trigger (PC-062e) ([`45669a57`](https://github.com/ShamanicArts/manifold/commit/45669a57f880a87cf9e7a7b9d4765c14e022ad5a))

### Changed

- **ui:** move donut and looper widgets out of core into ui/looper and widgets_looper ([`b00b8e26`](https://github.com/ShamanicArts/manifold/commit/b00b8e26b0032476b377045a74af1a8419457fc4))

**Full Changelog:** [`v0.2.65...v0.2.66`](https://github.com/ShamanicArts/manifold/compare/v0.2.65...v0.2.66)

## [v0.2.65] - 2026-12-26

> JS/JSR: `0.2.65` · Rust crates: `0.2.65` (lockstep Rust crates + JSR)

### Added

- **preview:** add opt-in local OSC, OSCQuery, and Remote Touch WS bridge (PC-067b) ([`078f55d9`](https://github.com/ShamanicArts/manifold/commit/078f55d9704aed7a952f5afde8e89147d2ab22fa))

### Fixed

- **prepared:** keep zero-overhead slots compatibility view over dense slotArray (PC-068) ([`6855dfe4`](https://github.com/ShamanicArts/manifold/commit/6855dfe4e0bd93e55acf755e9126db4033b2d197))

### Changed

- 4-wide SIMD wavetableOsc unison & batched Wasm pack dispatch ([`f69e2efc`](https://github.com/ShamanicArts/manifold/commit/f69e2efcfff8ce96401280ceb1e967628f5b57de))
- opt-in native DAW Remote Touch Surface HTTP/WebSocket server ([`fc393901`](https://github.com/ShamanicArts/manifold/commit/fc39390193506771a29c3db99dca48ae8f08f947))
- add N-site Voronoi/Sibson patch morphing and morph-aware Eco pruning ([`42fc4443`](https://github.com/ShamanicArts/manifold/commit/42fc44436364a93c1d803cf840f764865fd182d2))

### Documentation

- **skill, confined:** update SKILL.md for Batch 3 and regenerate confined bundle ([`194ebc94`](https://github.com/ShamanicArts/manifold/commit/194ebc94a98dfd56f26a646f939c31876c6ca978))

**Full Changelog:** [`v0.2.64...v0.2.65`](https://github.com/ShamanicArts/manifold/compare/v0.2.64...v0.2.65)

## [v0.2.64] - 2026-12-26

> JS/JSR: `0.2.64` · Rust crates: `0.2.64` (lockstep Rust crates + JSR)

### Added

- **native:** add PresetV2 deduplicated ResourcePool and RT-safe Tier-1 morph engine ([`2e628305`](https://github.com/ShamanicArts/manifold/commit/2e628305b5412d97059ad114a22ed82d08d751d1))
- **ui:** PC-066 manifold-ui egui catch-up, portable ManifoldCanvas, and web-slot ([`e84cd271`](https://github.com/ShamanicArts/manifold/commit/e84cd271426e72858fd7412b72ff7c2bbf0b4db9))
- **manifold:** add PresetV2 resource pool and playable patch morphing (PC-065) ([`b26cb08e`](https://github.com/ShamanicArts/manifold/commit/b26cb08e6d22366f1a83de8eb43103a64c88d2d3))

### Performance

- **synth, fx:** add zero-PDC-jump Eco (tier 2) DSP headroom (PC-064b) ([`bc48f724`](https://github.com/ShamanicArts/manifold/commit/bc48f7241d90d01085731b32560f72ed23636c00))

### Changed

- **wasm, pkg, skill:** wire manifold-canvas exports, guard confined Symbol.for, rebuild Wasm & sync SKILL.md ([`eeec3eef`](https://github.com/ShamanicArts/manifold/commit/eeec3eefe25617344c94fbda412a5b9487559db0))
- **repo:** remove three accidental zero-byte root files (Auto, Eco, Studio) ([`472c861c`](https://github.com/ShamanicArts/manifold/commit/472c861cc5937249a6e95eb0680b7c5e07e567a8))

**Full Changelog:** [`v0.2.63...v0.2.64`](https://github.com/ShamanicArts/manifold/compare/v0.2.63...v0.2.64)

## [v0.2.63] - 2026-12-26

> JS/JSR: `0.2.63` · Rust crates: `0.2.62` (JS/CLI release)

### Fixed

- **browser:** forward setQualityMode, getQualityReport, and resetCpuTelemetry on startInstrument/startEffect (PC-064b) ([`98949dcd`](https://github.com/ShamanicArts/manifold/commit/98949dcd7d564c9bdd87f590f2ad334c6abc8de7))

**Full Changelog:** [`v0.2.62...v0.2.63`](https://github.com/ShamanicArts/manifold/compare/v0.2.62...v0.2.63)

## [v0.2.62] - 2026-12-25

> JS/JSR: `0.2.62` · Rust crates: `0.2.62` (lockstep Rust crates + JSR)

### Added

- **native, clap, vst3:** wire PC-063c CLAP per-note poly mod, PC-064 offline Studio render & PC-063b network/quality IPC ([`1bbc835d`](https://github.com/ShamanicArts/manifold/commit/1bbc835d71ed931c92063afaa1597597fc2f97b8))
- **wasm, skill:** wire ext_set_quality_tier JS bridges, sync SKILL.md, and rebuild Wasm runtimes (PC-063d, PC-064) ([`44258d6f`](https://github.com/ShamanicArts/manifold/commit/44258d6fa83a10bad2edd41011604d5e05890663))
- **ui, browser:** split automation gestures, browser QualityMode wiring, and UI paths guide (PC-063a, PC-064) ([`94846d32`](https://github.com/ShamanicArts/manifold/commit/94846d3217c55ef08bc6a92a830c576fd95511d8))
- **packs:** wire timeShaper transport sync, wavetableOsc PDC, and QualityTier DSP scaling (PC-063d, PC-064) ([`cbebaa11`](https://github.com/ShamanicArts/manifold/commit/cbebaa118552e158eb1d4d37e95db349900db552))
- **plugin-host, services:** add opt-in OSC/OSCQuery/Link bridge and QualityMode IPC (PC-063b, PC-064) ([`9f038b8f`](https://github.com/ShamanicArts/manifold/commit/9f038b8f73051e09478735d0fa8c4915e958bbfa))
- **core, web:** PC-064 quality mode/offline Studio restore & PC-063c voice note_id param offsets ([`dece3245`](https://github.com/ShamanicArts/manifold/commit/dece3245f988e508de71493843f1842219163509))
- **node:** add QualityMode, QualityTier, CustomProcessCtx::quality_tier, and manifold_node_set_quality_tier ABI (PC-064) ([`06eb9358`](https://github.com/ShamanicArts/manifold/commit/06eb935804cff8d3275e58f5c7e9c7a84edfdf87))

**Full Changelog:** [`v0.2.61...v0.2.62`](https://github.com/ShamanicArts/manifold/compare/v0.2.61...v0.2.62)

## [v0.2.61] - 2026-12-25

> JS/JSR: `0.2.61` · Rust crates: `0.2.61` (lockstep Rust crates + JSR)

### Added

- **release:** add automatic changelog and GitHub Release notes generation ([`2ed5c989`](https://github.com/ShamanicArts/manifold/commit/2ed5c989ff190009291e7a8e4afe202bf6c44f18))
- **ui, lint:** add 360-deg rotary encoder mode on knobs and ban loop-donut misuse at root ([`1d2ae4b4`](https://github.com/ShamanicArts/manifold/commit/1d2ae4b467808ba3510d3300a20e59ba6ba93895))

### Fixed

- **manifold-ui:** log-scale wide xypad/spatial-panner ranges and unify meter unit formatting ([`9f4af4a0`](https://github.com/ShamanicArts/manifold/commit/9f4af4a0c3f40044ce4895241e614a299b1e7c44))
- **manifold-ui:** honor keyboard height + control_geometry, fader well contrast/min-height, top-aligned weighted rows, and non-colliding ADSR header ([`a5747416`](https://github.com/ShamanicArts/manifold/commit/a57474168a89538efd5d363d80a51452aeb3719e))
- **ui, lint, web:** replace loop-donut misuse on knobs with real rotary knobs and add donut-as-knob lint ([`528a2fdf`](https://github.com/ShamanicArts/manifold/commit/528a2fdfced3d56b03ee39aff3a63fb6043e9aa5))

**Full Changelog:** [`v0.2.60...v0.2.61`](https://github.com/ShamanicArts/manifold/compare/v0.2.60...v0.2.61)

## [v0.2.60] - 2026-12-25

> JS/JSR: `0.2.60` · Rust crates: `0.2.59` (JS/CLI release)

### Added

- **pc-062:** scroll snap/indicators/gutter fades, disabled ink, overlay inert, pie mod hygiene ([`833631af`](https://github.com/ShamanicArts/manifold/commit/833631aff44da764c64c073ce1bdf4c4116407d2))
- **ui:** add PC-062 contrast-solved disabled/palette text tokens, drawCanvasTag, and keyboard/mod-dot CSS ([`84f32096`](https://github.com/ShamanicArts/manifold/commit/84f320963413dd8f6dcdacd0371fe46afde652f9))

### Fixed

- **ui:** PC-062b/c value-controls disabled ink, typography floor, and narrow StepSelector ([`398e96f8`](https://github.com/ShamanicArts/manifold/commit/398e96f85cb85f3be06c71c2d7c6da1e027fc614))

### Documentation

- **skill:** document PC-062 disabled/palette-text tokens, drawCanvasTag, ScrollRegion options, and overlay inert ([`0eee4305`](https://github.com/ShamanicArts/manifold/commit/0eee4305517b4e9ad834b9c454da081f2f198810))

**Full Changelog:** [`v0.2.59...v0.2.60`](https://github.com/ShamanicArts/manifold/compare/v0.2.59...v0.2.60)

## [v0.2.59] - 2026-12-25

> JS/JSR: `0.2.59` · Rust crates: `0.2.59` (lockstep Rust crates + JSR)

### Fixed

- **blood, fx:** skip Rust-only process_mono_channel_planar in Blood lowerer and accept slice FM ([`53610a74`](https://github.com/ShamanicArts/manifold/commit/53610a74297d3e812fa88255b838e76b6f8619ad))

**Full Changelog:** [`v0.2.58...v0.2.59`](https://github.com/ShamanicArts/manifold/compare/v0.2.58...v0.2.59)

## [v0.2.58] - 2026-12-25

> JS/JSR: `0.2.58` · Rust crates: `0.2.58` (lockstep Rust crates + JSR)

### Added

- **web:** add rolling CPU telemetry, hysteresis overload controller, and output NaN sanitizer (PC-061) ([`70fa011f`](https://github.com/ShamanicArts/manifold/commit/70fa011f63a04e0ffb2dfd54dcedfd466a972daa))

### Performance

- **synth, fx:** fix stereo_split_active leak, single-channel split eval, and WavetableOsc caching (PC-059, PC-060) ([`b5ff06b2`](https://github.com/ShamanicArts/manifold/commit/b5ff06b28472fb85da378bb17f22978484080bc8))
- **core, web:** optimize execution/modulation hot path and add RT-safe overload tier (PC-058, PC-061) ([`dcc7d054`](https://github.com/ShamanicArts/manifold/commit/dcc7d054b0c574a52bf8d39f4fe72b005d9316a8))

### Fixed

- **midi, cli, web:** auto-connect Web MIDI and standardize init, preview, and workbench UI shells ([`38879d03`](https://github.com/ShamanicArts/manifold/commit/38879d03bc605980d93c8decb8ce896d18fe1af1))

**Full Changelog:** [`v0.2.57...v0.2.58`](https://github.com/ShamanicArts/manifold/compare/v0.2.57...v0.2.58)

## [v0.2.57] - 2026-12-25

> JS/JSR: `0.2.57` · Rust crates: `0.2.53` (JS/CLI release)

### Fixed

- **ui, a11y:** restore keyboard navigation, focus retention, and keyboard-capture guards across custom selectors (PC-057) ([`397153e1`](https://github.com/ShamanicArts/manifold/commit/397153e164a717f61e1a6429b909c1ff6c68063c))

**Full Changelog:** [`v0.2.56...v0.2.57`](https://github.com/ShamanicArts/manifold/compare/v0.2.56...v0.2.57)

## [v0.2.56] - 2026-12-25

> JS/JSR: `0.2.56` · Rust crates: `0.2.53` (JS/CLI release)

### Fixed

- **ui-spec:** register PC-049..PC-056 mount* exports in ui-spec.json and regenerate spec ([`f432c9df`](https://github.com/ShamanicArts/manifold/commit/f432c9dfa2eb357fdd3205d180e7bb7697e95be7))

**Full Changelog:** [`v0.2.55...v0.2.56`](https://github.com/ShamanicArts/manifold/compare/v0.2.55...v0.2.56)

## [v0.2.55] - 2026-12-25

> JS/JSR: `0.2.55` · Rust crates: `0.2.53` (JS/CLI release)

### Added

- **ui:** wire PC-049..PC-056 exports, native WebView editor modules, CSS token hygiene, and SKILL.md parity ([`335bd81a`](https://github.com/ShamanicArts/manifold/commit/335bd81a0fc447451dfa0e70bb3ef05ae4513716))
- Add PC-055 anchored overlays and PC-056 layout grammar UI primitives ([`4093105e`](https://github.com/ShamanicArts/manifold/commit/4093105e241e47982db605804c01b1c3cc03066b))
- **ui:** add PC-054 non-knob value controls (ValueCell, StepSelector, ReadoutField) ([`7e794cd6`](https://github.com/ShamanicArts/manifold/commit/7e794cd6144bcc46af5ad48a5836e4e4477f7b8a))
- **ui:** add control style registry, rail fader, surface-aware knobs, and spectrum tick decimation (PC-051, PC-053) ([`cd87423b`](https://github.com/ShamanicArts/manifold/commit/cd87423b7cdc85cd7c388729f42dc419e1bf4a69))
- **ui:** add surface-context ink, palette scoping, material/type tokens, and synced theme switcher (PC-049, PC-050, PC-052) ([`2fa25c4b`](https://github.com/ShamanicArts/manifold/commit/2fa25c4b88589df5b16378d5d45d079f61747919))
- **source-lint, web:** add automatic device script validator, fix workbench MIDI/batching/layout and clean all 21 presets ([`7ef373cb`](https://github.com/ShamanicArts/manifold/commit/7ef373cb6282d7fc901496d04f71e75248f90f11))

**Full Changelog:** [`v0.2.54...v0.2.55`](https://github.com/ShamanicArts/manifold/compare/v0.2.54...v0.2.55)

## [v0.2.54] - 2026-12-25

> JS/JSR: `0.2.54` · Rust crates: `0.2.53` (JS/CLI release)

### Fixed

- **device-browser:** keep voice-0 targetEffective when active before falling back across voices ([`8d71b8d4`](https://github.com/ShamanicArts/manifold/commit/8d71b8d44b0e5d7b2c6bb3bd3c13f6597223b190))

**Full Changelog:** [`v0.2.53...v0.2.54`](https://github.com/ShamanicArts/manifold/compare/v0.2.53...v0.2.54)

## [v0.2.53] - 2026-12-25

> JS/JSR: `0.2.53` · Rust crates: `0.2.53` (lockstep Rust crates + JSR)

### Added

- **web:** add hardware Web MIDI connect button, port selector, and activity LED to workbench ([`648b6040`](https://github.com/ShamanicArts/manifold/commit/648b60402cf85b0539d4b8e41535b533987a431e))

### Fixed

- **ui, ci:** brighten active preset category badge contrast and use bash for Windows shell upload ([`0c1c7dc7`](https://github.com/ShamanicArts/manifold/commit/0c1c7dc7354c68e7c1a3fe8928413240a95bbb3c))
- **core, ui, browser:** active-voice telemetry wake (PC-041b), light-theme dark-well ink (PC-047), and poly modTelemetry tracking (PC-048) ([`a44807fb`](https://github.com/ShamanicArts/manifold/commit/a44807fb967cda55dd7a3a1a355d6d84ee208923))

**Full Changelog:** [`v0.2.52...v0.2.53`](https://github.com/ShamanicArts/manifold/compare/v0.2.52...v0.2.53)

## [v0.2.52] - 2026-12-25

> JS/JSR: `0.2.52` · Rust crates: `0.2.52` (lockstep Rust crates + JSR)

### Added

- **export:** restore zero-Rust prebuilt plugin export and binary stamping primitives ([`13e71682`](https://github.com/ShamanicArts/manifold/commit/13e716829d50f2871f9f543f071157fda9816855))
- **web:** add 21 playable mini-VST review presets covering new primitives and UI kit ([`b5e48f6b`](https://github.com/ShamanicArts/manifold/commit/b5e48f6b5abf44dd8b21478506ef3840be6fdee9))

### Fixed

- **core, browser, ui:** sleep idle poly voices behind ModulatedGain (PC-041) and resolve PC-042..PC-046 ([`3af1d690`](https://github.com/ShamanicArts/manifold/commit/3af1d690521ea00c3cb6a7ffad63d417088cf17e))

**Full Changelog:** [`v0.2.51...v0.2.52`](https://github.com/ShamanicArts/manifold/compare/v0.2.51...v0.2.52)

## [v0.2.51] - 2026-12-25

> JS/JSR: `0.2.51` · Rust crates: `0.2.51` (lockstep Rust crates + JSR)

### Added

- **plugin-host:** add lock-free native WebView nodeMeters snapshot (PC-040) ([`5e4130ae`](https://github.com/ShamanicArts/manifold/commit/5e4130ae31fff7db4c6a2ebd4f31157c6e2fdbaf))
- **spectral:** add EQ8 TiltShelf curve, per-band L/R/M/S placement, and 12/24/48 dB/oct LP/HP slopes (PC-039) ([`e1879425`](https://github.com/ShamanicArts/manifold/commit/e1879425f17df618e51590ae1b50883a9975243b))
- **engines:** model a split rotary cabinet with independent horn and drum inertia ([`781730f2`](https://github.com/ShamanicArts/manifold/commit/781730f2344e63f761974771a36c8990e6c092c7))
- **synth:** add a pressure-driven single reed with a register vent ([`24f93dcc`](https://github.com/ShamanicArts/manifold/commit/24f93dcc192a1925e4b2594fcfe409b47c441ec7))
- **io:** track MIDI clock drift with bounded timestamp prediction ([`b7341a14`](https://github.com/ShamanicArts/manifold/commit/b7341a147fe9a22c282f9e95d57338504e97ef9d))
- **spatial:** fit measured binaural IR pairs to a first-order reference FIR ([`0df88f32`](https://github.com/ShamanicArts/manifold/commit/0df88f327ba899f405c1d4fa2c0664c0fd5b1fbf))
- **node:** negotiate external ACN fields with explicit first-order fallback ([`c79a146d`](https://github.com/ShamanicArts/manifold/commit/c79a146d6d961d54ba3fcf175f0c1f05bede2e26))
- **sampler:** clock directional slice ends and wraps at their true sample boundaries ([`40a3f243`](https://github.com/ShamanicArts/manifold/commit/40a3f2439d02eb1b842842cac7ad9b910bfc7c1f))
- **spatial:** bound scene voice allocation and preserve virtual emitter clocks ([`91c6075d`](https://github.com/ShamanicArts/manifold/commit/91c6075d3b16de7375e285803b8d094612573cf1))
- **browser:** carry acknowledged kit edits between independent rhythm patterns ([`26285bc6`](https://github.com/ShamanicArts/manifold/commit/26285bc6d047f0fe762e759f608d0d7b5673ceb7))
- **stream:** protect selected attacks on the mapped WSOLA timeline ([`b45a318b`](https://github.com/ShamanicArts/manifold/commit/b45a318bb528da028ade26e0c497d96e8d5e4d06))
- **synth:** add a shared hammer bank with sympathetic strings and pedal action ([`7ce69ae9`](https://github.com/ShamanicArts/manifold/commit/7ce69ae93878843f690aee07c9e4af1ed1dd90c8))
- **services:** queue timed OSC groups atomically and expose host bundle controls ([`079272af`](https://github.com/ShamanicArts/manifold/commit/079272af8a5a7f81f98530c165cbd5a598f351bc))
- **stream:** follow transport markers across paged Hermite and WSOLA windows ([`3baa6b39`](https://github.com/ShamanicArts/manifold/commit/3baa6b39bcf7066aadeaabaccf51436e62354517))
- **synth, sampler:** add WavetableOsc spectral morphing + Squeeze warp and SampleRegion wide speed + pingPong (PC-035, PC-036) ([`bcdaefd8`](https://github.com/ShamanicArts/manifold/commit/bcdaefd8adc0a07a15724a60aa1a108b19c3cbda))
- **io:** isolate MIDI transport from channel traffic and track external clocks ([`89411ec9`](https://github.com/ShamanicArts/manifold/commit/89411ec949bd01435299e29d7e230f53d4ceb832))
- **stream:** share budgeted, pinned pages across signed-rate playback cursors ([`52681c20`](https://github.com/ShamanicArts/manifold/commit/52681c2022c70b79898cf9c3b3c7aaf221f7c871))
- **engines:** add declarative createDynamicEqEngine (D08) and rebuild Wave 4 catalogs and pack Wasm ([`771fefa0`](https://github.com/ShamanicArts/manifold/commit/771fefa019bba1584f9e8b6201cf5d83f8f5379f))
- **pack-fx:** add floorDb noise-floor ramp and gainDb output to GainComputer (D07) ([`c48fc8bc`](https://github.com/ShamanicArts/manifold/commit/c48fc8bc4e114617853eb59b3455ad18b507d033))
- **partials:** preserve identified trajectories across crossings and silent gaps ([`867d1fd0`](https://github.com/ShamanicArts/manifold/commit/867d1fd097441a74738f9e15eb8caa1474a0918b))
- **io:** project captured transport onto a calibrated presentation clock ([`dc438b0f`](https://github.com/ShamanicArts/manifold/commit/dc438b0fa3221489cd9fd18b2cda072703d71baf))
- **wavetable:** bake shortest-phase morphs and admit all 256 custom frames ([`111f0e1e`](https://github.com/ShamanicArts/manifold/commit/111f0e1e2654eb45abdba2632b1e4ba21e045d54))
- **daw:** switch prepared MIDI Clip patterns on a beat grid with owned releases ([`e6683f46`](https://github.com/ShamanicArts/manifold/commit/e6683f460e575abfc3bb65f9f64aee96d70962e3))
- **pack-synth:** add sample-rate through-zero FM and independent stereo PM ([`b6016aff`](https://github.com/ShamanicArts/manifold/commit/b6016aff2215c59bcd0db81d1b7b80202f5f5f31))
- **tracker:** compile integer-tick rows with effect memory, scoped locks and seek checkpoints ([`2bc6c1a7`](https://github.com/ShamanicArts/manifold/commit/2bc6c1a78d5ef7e129b2a8400b1b1566a5522cfe))
- **engines:** share continuously running tonewheels across MIDI contacts ([`d71efe52`](https://github.com/ShamanicArts/manifold/commit/d71efe52870612356ec5b74ee8c425607a3445b5))
- **compose:** separate Turing pitch taps from register length ([`37b168b2`](https://github.com/ShamanicArts/manifold/commit/37b168b2de8ce56c160891aba65f8b20213154bf))
- **plugin-host:** add native WebView IPC parity for modulation, presets, node resources, commands, and telemetry (PC-031) ([`31bdbc2b`](https://github.com/ShamanicArts/manifold/commit/31bdbc2bfafc334799d7850eb859f493ae1b0a66))
- **tuning:** prepare non-octave pitch maps and retune polyphonic voices with stock nodes ([`aaca943a`](https://github.com/ShamanicArts/manifold/commit/aaca943a1cd317ea7e5b408271321c253cc166a7))
- **engines:** add declarative createVocoderEngine, createFilterBankEngine, and createHarmonicShifterEngine ([`7dad8882`](https://github.com/ShamanicArts/manifold/commit/7dad8882da6ce2ebead6a6573534a69dd9a02832))
- **browser:** preserve scoped event words through both queues and rebuild Wasm ([`01968c7a`](https://github.com/ShamanicArts/manifold/commit/01968c7ab524f2a74406970fc44570e4de963124))
- **events:** follow independent note gestures through transforms, voices and native hosts ([`4fce0ae7`](https://github.com/ShamanicArts/manifold/commit/4fce0ae7aff439aa2dae927ceaedde89fc3c48e4))
- **sampler:** retain layered attack and release selections by note occurrence ([`e4beaa43`](https://github.com/ShamanicArts/manifold/commit/e4beaa43e1c0b18ec495412559bac16fde289e8b))
- **compose:** preserve Step retriggers and subdivide swung cells in v2 ([`2f8c3319`](https://github.com/ShamanicArts/manifold/commit/2f8c33191ed4f2d81b2ce142ce52c27ca6e2474c))
- **compose:** count irregular clock edges and transfer reset history ([`a556c43b`](https://github.com/ShamanicArts/manifold/commit/a556c43b64bd4ee5bd4f2c5304a8270570c0fa6d))
- **pack-synth:** widen WavetableOsc headroom — 16 unison, 256 frames, phaseOffset, Inv/Random stack (PC-029) ([`11e398a0`](https://github.com/ShamanicArts/manifold/commit/11e398a062d5cfbef73b29e8bf25d48e260661f5))
- **editor:** honor authored webView width/height and register modulation UI subpaths (PC-030) ([`3bc747b6`](https://github.com/ShamanicArts/manifold/commit/3bc747b69ac0f0c61f7bf6f3d835d3f5bf0f41f1))
- **dsp:** expose atomic delay-tap, micro-looper, spectral-freeze and composed modulation engines ([`c4cda71d`](https://github.com/ShamanicArts/manifold/commit/c4cda71d876bf71b6c6f5ff0a5242df14139dd7e))
- **dsp:** expose atomic biquad, gain-computer, hilbert, quadrature-osc, schmitt-trigger and composed FX engines ([`86295a9b`](https://github.com/ShamanicArts/manifold/commit/86295a9bc0cb9b62d3287f25883b6e81f25d9d69))
- add scoped expression, event counting, retriggerable Step and region routing ([`22c569c2`](https://github.com/ShamanicArts/manifold/commit/22c569c21a04b82d3d006675c697eed511f51880))
- **ui:** lift pie-dial, mod-session, and pie-mod-overlay primitives (PC-017) and fix STEREO_PCM JSDoc (PC-025) ([`3e549c9b`](https://github.com/ShamanicArts/manifold/commit/3e549c9b976965d55c23d79a7cd74b16c6bd39f1))
- **pack-synth:** add PC-024 WavetableOsc unisonBlend, unisonStack, and Asym/Mirror/AM warp modes ([`54c0ad2b`](https://github.com/ShamanicArts/manifold/commit/54c0ad2b5dc8f964a2ecd58ae88b0ca5fc161e80))
- **fx:** add creative AnalogFilter topologies (PC-023) and stereo params on 5 FX nodes (PC-025) ([`af01b13e`](https://github.com/ShamanicArts/manifold/commit/af01b13e8adf28451e94f8993372b1eeb9791bfa))
- **core:** widen slew-control max to 96000 samples for portamento glide (PC-019) ([`a4a4520f`](https://github.com/ShamanicArts/manifold/commit/a4a4520ff37d7517cccc52992dddb402fb742ff5))
- **ui:** add setModulationRange and stereo live setModulation to knob, compact slider, and fader (PC-017 Layer 1) ([`efb24998`](https://github.com/ShamanicArts/manifold/commit/efb24998a7e37b7a25990412b2e20a6cca048921))
- **core, web, native, js:** add core additive ModulationTable, opt-in stereo params, poly() lowering, and flat SAB telemetry (PC-018) ([`42f18854`](https://github.com/ShamanicArts/manifold/commit/42f188548c531af8ff7d91c7c34e04a251d93cbe))
- **ui:** add themed openContextMenu and attachContextMenu primitives + knob/fader hooks (PC-016) ([`f8a1f9c0`](https://github.com/ShamanicArts/manifold/commit/f8a1f9c0af8901fa6ed81b1053fa5e716843d830))
- **ui:** add 1:1 portable extended widgets, FOA centroid fix, ControlRef stripping, and UI parity check ([`c2867eda`](https://github.com/ShamanicArts/manifold/commit/c2867eda1335ea60c82a4061bcfcc46f00f272b9))
- **io:** add opt-in MIT/Apache cpal audio and midir MIDI hardware adapters ([`e2c50073`](https://github.com/ShamanicArts/manifold/commit/e2c500732b319d1d2d5e9caf16b58928662e60a2))
- **daw:** unify Waves 1-6 through manifold-node-v1, NativeProcessor, and manifold-audio front doors ([`bfdbf6d0`](https://github.com/ShamanicArts/manifold/commit/bfdbf6d01abd2ba021d6d5f6e717ebacc5c5da2a))
- **host-clap:** add MIT-clean opt-in manifold-host-clap crate with HostedPluginBackend and Manifold.clap self-hosting ([`4645c230`](https://github.com/ShamanicArts/manifold/commit/4645c23026bd8cae82a25b210db6cda5664eaa4d))
- **core:** add compile-time ParallelDag, ExecutionPlan::process_parallel, and bit-exact parity suite ([`1bf65d5f`](https://github.com/ShamanicArts/manifold/commit/1bf65d5f57382e56a716b842df50c1bf124729f2))
- **stream:** add TempoMap-coupled beat warp engine and manifold/stream-{player,recorder} CustomNodes ([`e257a2c3`](https://github.com/ShamanicArts/manifold/commit/e257a2c393f1046e62d61e22e7970ac4b09fc190))
- **packs:** wire DAW and compose nodes to sub-block TransportSpan ([`3b2a4ae8`](https://github.com/ShamanicArts/manifold/commit/3b2a4ae8cfb0d65f30c18de6dd7b2b5b38d39468))
- **native:** add OfflineRenderer stem bounce and TrackFreeze with provenance and tail capture ([`d0017b8d`](https://github.com/ShamanicArts/manifold/commit/d0017b8d1549d3fa81044d05e976611fba0c181f))
- **stream:** add dual-ring loop double-buffering, multi-track recorder, and streaming peak cache ([`451d48b1`](https://github.com/ShamanicArts/manifold/commit/451d48b1545bd1b6e627a93e4e8d85c2a4e6ad4f))
- **io:** add MIT-clean opt-in manifold-io crate with duplex audio/MIDI ports, hot-plug alignment, and latency ping ([`260dcd03`](https://github.com/ShamanicArts/manifold/commit/260dcd03d9ee66a3f603a54d45b5e64d84a45ab4))
- **native:** add per-block TimedAutomationRamp curve segments ([`563cab20`](https://github.com/ShamanicArts/manifold/commit/563cab20d236dbf11ddb9bc3183b99f46d5fbda1))
- **native:** add RT-safe automation write engine and off-audio curve thinning ([`a1596c1b`](https://github.com/ShamanicArts/manifold/commit/a1596c1b938e1e948c04b10854fb1a07996cc048))
- **core, node:** wire TransportSpan and TempoMap into CustomProcessCtx and ExecutionPlan ([`afa477ad`](https://github.com/ShamanicArts/manifold/commit/afa477ad6bdfe7906ab63460c4fcf286c5c9bbe9))
- **stream:** add MIT-clean opt-in manifold-stream crate with WAV backend, lock-free SPSC rings, and I/O worker ([`cecece3f`](https://github.com/ShamanicArts/manifold/commit/cecece3fbc7ff0998a65d6a5562f773be8f1feae))
- **core:** add lock-free zero-alloc AudioWorkerPool and DagRunScratch ([`7d0f56b0`](https://github.com/ShamanicArts/manifold/commit/7d0f56b057817b7e3cf846bd40d9aa8f92018fe4))
- **node:** add zero-alloc piecewise TempoMap and TransportSpan math ([`de98be31`](https://github.com/ShamanicArts/manifold/commit/de98be31735a3304137f36b8a7b57bbdb271a1cb))
- **core:** add zero-alloc timeline slicing, fades, loop split, and punch primitives ([`de2c754c`](https://github.com/ShamanicArts/manifold/commit/de2c754c2b18c2dcf183944e174ca98bf4410ae3))
- **manifold-blood:** fix Round 20 P0/P1s and complete Wave Q (mod-matrix, clip-player, 80/80 all-6-packs coverage) ([`8befff4e`](https://github.com/ShamanicArts/manifold/commit/8befff4e3d7d82520f9e5835cb8aefe043a5a4c7))
- **manifold-blood:** fix Round 19 P1s and lower SignalKind::Partials + 6 spectral partial/additive nodes (15/17 pack-spectral) ([`e5780d17`](https://github.com/ShamanicArts/manifold/commit/e5780d17603626e489c4ce13a575389233c4dbf4))
- **manifold-blood:** lower fft-spectrum + spectral-smear (9/17 pack-spectral, first FFT/STFT nodes in Blood) ([`cf8cb1ac`](https://github.com/ShamanicArts/manifold/commit/cf8cb1acb6269430c29b4fb8d40318f4da7142d7))
- **manifold-blood:** lower manifold/spatial-panner (7/7 = 100% pack-spatial) via helper planar arrays & fixed-Vec helpers ([`fb703298`](https://github.com/ShamanicArts/manifold/commit/fb703298b8467a74537461302af52938f6628bd0))
- **manifold-blood:** fix Round 14 smells and lower Wave N (all 6 manifold-pack-compose nodes) with per-handle MIDI output ([`d8f46187`](https://github.com/ShamanicArts/manifold/commit/d8f46187200c6ead23e58def582dc55840bf8121))
- **manifold-blood:** fix Round 13 smells and lower Wave M (mseg, automation-lane) with per-handle TransportState & apply_command ([`b6c86fa5`](https://github.com/ShamanicArts/manifold/commit/b6c86fa5e818917c3f235554b5c27293c073ce69))
- **blood:** lower bundled multi-bus mixers (BusMixer, CrossfadeRouter, FoaMixer) and 16-mode ModalBank ([`4bda1bf9`](https://github.com/ShamanicArts/manifold/commit/4bda1bf94b2b0d922f7df40ae3d10faff2028750))
- **blood:** lower FOA spatial, DAW multi-output/metering, and ZDF/SVF filter nodes ([`495ee568`](https://github.com/ShamanicArts/manifold/commit/495ee568478bd5f62d410d48e94826c9beedc516))
- **blood:** add BloodPromotionPack directory loader and include manifold-blood in crates.io waves ([`1232da86`](https://github.com/ShamanicArts/manifold/commit/1232da86c931991376840ca867362c46f7c9b73f))
- **blood:** lower same-file Copy helper structs and multi-output synth generators ([`feed31d2`](https://github.com/ShamanicArts/manifold/commit/feed31d2245d7c2bfb1f58befd46293cdb12f4fa))
- **verify:** add DPOR + ARM64 WeakMem proofs for tx cancel CAS and GraphHost plan swap ([`321c6a33`](https://github.com/ShamanicArts/manifold/commit/321c6a33a7a39ec879fdedbdf9ef0eb1e2458edc))
- **blood:** expand oracle to all 5 signals, lower stereo-delay & bit-crusher, add Windows loader ([`9d155333`](https://github.com/ShamanicArts/manifold/commit/9d155333c4b28f27f1e2a49ae4f9730cf77c141f))
- **cli:** add manifold init --blood and manifold build for Blood DSP packs ([`ecef8081`](https://github.com/ShamanicArts/manifold/commit/ecef80811cb2169fb402f93fc369b37c45b542c9))
- **blood:** add verify/blood DPOR and weak-memory self-verifier for lock-free core protocols ([`ee2668ca`](https://github.com/ShamanicArts/manifold/commit/ee2668ca0e1cd81c821f512afcfe50450b92c025))
- **blood:** add sdk/blood/manifold_node authoring SDK and live native hot-reload with state handoff ([`859a41be`](https://github.com/ShamanicArts/manifold/commit/859a41be7710333218548718f334be089468b162))
- **blood:** expand Rust-DSP lowerer for arrays, DSP helpers, and Ring buffers + pack-fx sweep ([`d8bd90e9`](https://github.com/ShamanicArts/manifold/commit/d8bd90e9d6e983638e923146710503a9903699d7))
- **blood:** manifold-blood adapter, equivalence oracle, and Rust-DSP to Blood lowerer ([`e27f5d8c`](https://github.com/ShamanicArts/manifold/commit/e27f5d8c80a0a081b86e6fe33f1281d2f98f023b))
- Add G7 programmable-device substrate and close receipt sequence reuse window ([`99375e66`](https://github.com/ShamanicArts/manifold/commit/99375e66c1b044a5affa2fb67cb2a43450078d7e))
- **jsr:** add JSR workspace manifests, @ts-self-types, HTTPS wasm/json loading, styles helper, and OIDC publish workflow ([`bb03ca38`](https://github.com/ShamanicArts/manifold/commit/bb03ca38db814ef554290837e8911dcac0ed3d1b))
- **ui-web:** continuous mobile touch handling, narrow ADSR layout, and modal focus traps ([`1efed093`](https://github.com/ShamanicArts/manifold/commit/1efed093998fd2fb22951b834f231649cf7e8bed))
- **native-gui, ui:** wire native OS AccessKit screen-reader adapters across Linux, macOS, and Windows ([`3b773628`](https://github.com/ShamanicArts/manifold/commit/3b773628043783684995803ddd5433fe1543758b))
- **runtime, ui-web, cli, docs:** add readMetersBatch, studio canvas accessibility, PresentationNode metadata, inspect a11y checks, and restructured authoring guide ([`f9f6d679`](https://github.com/ShamanicArts/manifold/commit/f9f6d679c8ba2ca26632a8276b2d6e05039b2281))
- **dsp:** finish Tier-2 DSP upgrades across fx, spectral, spatial, and all Wasm warm-up packs ([`36e3b994`](https://github.com/ShamanicArts/manifold/commit/36e3b99412ecf1513fee5525ca788a543d72e979))
- **dsp:** upgrade FX, spectral, and synth packs with Tier-2 DSP and Wasm warm-up ([`e838c4d0`](https://github.com/ShamanicArts/manifold/commit/e838c4d06525e8520532240fa2fc796761574cef))
- **core, ui-web, ui, cli:** add DSP primitives, idleSleep, mobile touch/Safari runtime, studio SVG icons, scrollbars, a11y, and native AccessKit ([`e8a27009`](https://github.com/ShamanicArts/manifold/commit/e8a270093be1a70d65e029a24a088e2e9131fdad))
- **ui-web, cli:** add dev-only mountAuditionBar test-source bar and wire into manifold preview ([`c54771be`](https://github.com/ShamanicArts/manifold/commit/c54771befc4150f77342f0c4098225462a8fbcd1))
- **ui:** add zero-browser SVG UI perception, advisory faceplate lints, procedural layout proposer, and skill guidance ([`57a24bcd`](https://github.com/ShamanicArts/manifold/commit/57a24bcdd703e203bcecb1361da84a7233a464b1))
- restore composition runtime and unify Browser/Native compositional UI ([`3e3ffb68`](https://github.com/ShamanicArts/manifold/commit/3e3ffb683a5dd6cc162cb20bce190d077b59ca03))
- unify Web <-> Native log scaling, unit formatting, physical ADSR geometry, idle scopes, chord theory spelling, scale keyboard, and preset matching ([`dd074784`](https://github.com/ShamanicArts/manifold/commit/dd074784230eea5e9cf945636744194981086a99))
- 1:1 single-view Browser <-> Native House UI parity, playable plugin MIDI, live analysis telemetry, and bundled webView UI modules ([`793ed802`](https://github.com/ShamanicArts/manifold/commit/793ed802dc5035584dd0f3118ecff7877c58f830))
- **ui-web:** add mountChordPads, mountPerformanceDeck, scale-aware mountKeyboard (tint/fold), and prune orphaned composition-view cruft ([`eeaf09fe`](https://github.com/ShamanicArts/manifold/commit/eeaf09fee8e227d6199858f55e5d78d5d9223a8f))
- **daw-ui:** add 5 DAW UI primitives (transport, timeline, automation curve, clip launcher, channel strip) and wire prepared sendCommand + readNodeMeters ([`d93c6ae1`](https://github.com/ShamanicArts/manifold/commit/d93c6ae1000fb4fbb1e099bb920b63986a276602))
- **faust:** add pure-MIT opt-in manifold-faust adapter crate bridging Faust DSP into manifold-node-v1 ([`ea75a9b5`](https://github.com/ShamanicArts/manifold/commit/ea75a9b52f762d6089f989bba009933ea67b9e4f))
- **compose:** add manifold-pack-compose (Euclidean, step-seq, Turing Machine, chord-engine, Markov melody, microtonal mapper) ([`640f8dfa`](https://github.com/ShamanicArts/manifold/commit/640f8dfac069f693599d606cbb8ee6c7f42113d4))
- **dsp:** add convolver, multiband-dynamics (OTT), vocoder, bowed-string, membrane-drum, and chaos-osc + rebuild shared prepared Wasm ([`ecbb004d`](https://github.com/ShamanicArts/manifold/commit/ecbb004d858b2866551200b1ddab05bc31e2ace9))
- **daw:** add manifold-pack-daw (7 DAW mixing, clip, automation & EBU R128 metering nodes) ([`d3c7d030`](https://github.com/ShamanicArts/manifold/commit/d3c7d0307b0b37f2de064db8c78e4a089eab51ce))
- **spatial:** add manifold-pack-spatial (7 First-Order Ambisonics & 3D spatial DSP nodes) ([`294e26e6`](https://github.com/ShamanicArts/manifold/commit/294e26e6822980c3ff0f5dddfc8393fef28a509b))
- unify ThemeTokens, skin renderer hooks, and 5 built-in themes across manifold-ui-web and Rust manifold-ui ([`cd12cb7b`](https://github.com/ShamanicArts/manifold/commit/cd12cb7b171c3ca38ce9234dc198112790622bf1))
- Add player.replaceDevice() hot-swap and zero-alloc swap deglitch in prepared-processor ([`5196419f`](https://github.com/ShamanicArts/manifold/commit/5196419f34d0ac2054d2034b7f7eab83af6c3e2d))
- Add async drag-snapback regression test for mountDeviceView ([`c0120b9a`](https://github.com/ShamanicArts/manifold/commit/c0120b9aca08f75d1246f171f2fcf0c5a7629237))
- Add Manifold device.present() faces to synth engines and fix project-view choice labels & preset sync ([`0a472898`](https://github.com/ShamanicArts/manifold/commit/0a4728985c8deef8128ee5031e7e82606947a6e1))
- Add manifold-pack-synth crate (WavetableOsc, FmOperator) and wire pack-synth feature ([`8fe85941`](https://github.com/ShamanicArts/manifold/commit/8fe85941f582754c63e424b0dcb7674a43151745))
- Add AnalogFilter, Wavefolder, and ModalBank primitives to manifold-pack-fx ([`d43a594f`](https://github.com/ShamanicArts/manifold/commit/d43a594fce06545a60021b73e78ee30af1efa298))
- Add WAVETABLE and MODAL_TABLE resource kinds to manifold-node and wasm-bridge ([`45e8b17b`](https://github.com/ShamanicArts/manifold/commit/45e8b17b4081d4f4495bce26bf04693fef5ac408))
- Add generic portable nodeResources and Device.tapTable() across manifold-native, GraphWorkspace, Device, headless, worklet, and prepared hosts ([`700c8874`](https://github.com/ShamanicArts/manifold/commit/700c8874e04114915c4cacff2eca0aa1afb480bb))
- Add TAP_TABLE resource kind and independent L/R delay, ping-pong cross, and dcBlock controls to FeedbackSend/Return ([`362bc9eb`](https://github.com/ShamanicArts/manifold/commit/362bc9eb1300bc8786ce5632ffb4098fd188ab42))
- Add composable createReverbEngine and createDelayEngine with preset banks and end-to-end audio tests ([`d009573b`](https://github.com/ShamanicArts/manifold/commit/d009573be2d9aed3c2c9914eabd0d7a125d2a687))
- Add ModDelay, Diffuser, EarlyReflections, and 8-ch FdnTank DSP primitives to manifold-pack-fx ([`de0c4a36`](https://github.com/ShamanicArts/manifold/commit/de0c4a36dfb9a3d12eddbe8ca075abe8ad10a71c))
- Add DAG-safe sample-accurate FeedbackSend and FeedbackReturn audio bus nodes to manifold-core ([`15e8fb59`](https://github.com/ShamanicArts/manifold/commit/15e8fb59e81e0a11c176b3e423a4a60c6fbd088f))
- Add CLAP preset-discovery factory and fix CLAP_EVENT_PARAM_MOD base sync, poly filter, and live-route PDC ([`a95dc4d1`](https://github.com/ShamanicArts/manifold/commit/a95dc4d1072845bf66f4f8377481e3a5488dc5ed))
- Add opt-in lock-free SharedArrayBuffer SPSC control/MIDI/meter ring for AudioWorklet ([`e52611bc`](https://github.com/ShamanicArts/manifold/commit/e52611bc03eaa84af83fb719f522f4aeb04043ec))
- Add HiDPI scaling, dynamic resize, and content-fitted sizing to native egui plug-in editor ([`c2f626f0`](https://github.com/ShamanicArts/manifold/commit/c2f626f061317d24009193a27e2bf7ecc3f15a08))
- Add VST3 kIsBypass parameter and real graph-aware tail calculation in CLAP and VST3 ([`ef35f5bc`](https://github.com/ShamanicArts/manifold/commit/ef35f5bc6f0ebe05f3d14d82c8192e116950d4e8))
- Add 4x BS.1770 True-Peak ISP limiting to Limiter and expose distortion oversample in catalog ([`9b912405`](https://github.com/ShamanicArts/manifold/commit/9b9124057b9d77e452e9c02fbef21c570dd8f504))
- Add PolyBLEP anti-aliasing to Oscillator and expand VoiceSynth to 16 voices with de-click stealing ([`3e5b3906`](https://github.com/ShamanicArts/manifold/commit/3e5b3906977a16db8adab06021c3af6ad78d0626))
- Add PolyBLEP anti-aliased waveforms to VoiceSynth and opt-in lookahead PDC to Limiter ([`9207f6d4`](https://github.com/ShamanicArts/manifold/commit/9207f6d416d027c1762449d846ea2ec7c1e1c073))
- Add Wasm Multi-Memory bridge, optional static pack bundling in manifold-web, and rebuild Wasm runtimes ([`ccd1c9e2`](https://github.com/ShamanicArts/manifold/commit/ccd1c9e225573f6b5508cafc0c5433fabd1b2a1b))
- Add zero-WebView native egui plug-in GUI crate (manifold-native-gui) and optional manifold-ui app feature ([`55dd6acc`](https://github.com/ShamanicArts/manifold/commit/55dd6acc4c490ae5b7b9ee93f4ffeffde2bbc410))
- Add denormal guard, PDC, sub-block mod, liveness scratch pool, oversampling, feedback-zone, multi-MIDI and MPE to core and DSP packs ([`a890ac09`](https://github.com/ShamanicArts/manifold/commit/a890ac096d22c89898f4647a91e1a7c78b8dd987))
- Add PsychoScript-confined Device runner, resumable controller sessions, and manifold --confined ([`283d9cbe`](https://github.com/ShamanicArts/manifold/commit/283d9cbe6235b1944f1890f35ce902887236a254))
- Add core dc-blocker, panner, delay, ad-envelope, tempo-synced lfo, noise-gate, compressor sidechain, and rebuild Wasm ([`f06a963e`](https://github.com/ShamanicArts/manifold/commit/f06a963edeca50d19f58b62287a212537ba53807))
- Add device.poly, macro, preset, expose, mix/wetDry/modulate, control scaling, live meters, and manifold guide CLI ([`5648ccad`](https://github.com/ShamanicArts/manifold/commit/5648ccad1f886fc3dd79ea76e80621cc827a70c2))
- Add midiSwitch (midi-switch) routing primitive and categorize atomic vs macro primitives in SKILL.md ([`7a741c91`](https://github.com/ShamanicArts/manifold/commit/7a741c91e8ef5766a7331db1e233bf49ca19504a))
- Add CORS headers to manifold preview for sandboxed iframes and clarify UI-agnostic guidance in SKILL.md ([`9689421f`](https://github.com/ShamanicArts/manifold/commit/9689421f488e056b852ab254e294100ae43a1d33))
- Add device packaging and native CLAP/VST3 export to Manifold CLI and fix editor asset detection ([`47b70b6c`](https://github.com/ShamanicArts/manifold/commit/47b70b6cfc22c7acfd56a76f38663e5ea6f6c206))
- Add manifold CLI, headless Wasm renderer, root GraphContractError, autoplay guard, and progressive SKILL.md references ([`241c068e`](https://github.com/ShamanicArts/manifold/commit/241c068e156d1b7510a3877c20c693878fc8d568))
- Add contributor AGENTS.md and move consumer skill to skills/manifold/SKILL.md ([`3e6e5e17`](https://github.com/ShamanicArts/manifold/commit/3e6e5e17bb7e41aae8aaf7a80e9f32cc121ebdf9))

### Performance

- **synth:** optimize WavetableOsc spectral morphing (PC-037), add poly({ outputs }) multi-bus (PC-038), and preserve omitted legacy params ([`0431b687`](https://github.com/ShamanicArts/manifold/commit/0431b687873deada504515fd977d7d764aed8e8f))
- **synth:** optimize WavetableOsc with 2x OS for smooth warps, hoisted frame/mip/phase math, and linear 1024-pt mip lookup (PC-015) ([`0a3908e0`](https://github.com/ShamanicArts/manifold/commit/0a3908e089fa5e4decb25e3354761c29b254b03f))
- **dsp:** forward-looking WSOLA pitchShifter, Fold ADAA2, Simd4 hot loops, and manifest hygiene ([`aa1e39ae`](https://github.com/ShamanicArts/manifold/commit/aa1e39ae6db055fa0cc976dba4a93879e404bd67))
- **fx, sampler, web:** 3.9x DSP speedup, zero-rebuild prepared replaceSample, fix Rust 1.100 clippy CI ([`214b7d19`](https://github.com/ShamanicArts/manifold/commit/214b7d190584f65da3790bc160ef1e6e5325ae79))
- **browser:** eliminate O(N^2) workspace snapshots, parallelize Wasm boot/module loads, fast Base64 PCM, and add preloadDevice ([`c8930af2`](https://github.com/ShamanicArts/manifold/commit/c8930af277dfe851f0958518b483a5cbe921bd09))
- **dsp:** keep gliding Oscillator in SIMD128, fast_sin_unit in chorus, fast_tanh in distortion/fdnTank, and block-rate limiter meter ([`5ae3259a`](https://github.com/ShamanicArts/manifold/commit/5ae3259a238c6d301c03da5b92d7a7224df84383))
- **prepared:** enable multi-memory WASM copier on SharedArrayBuffer + fastStereo path ([`cc70438a`](https://github.com/ShamanicArts/manifold/commit/cc70438a17daf3216fed4e911f09d5c89470f5a7))
- poly voice sleep, 128-frame sub-block isolation, shared dsp_math, WASM SIMD128 unison, and DSP CPU telemetry ([`e0076b41`](https://github.com/ShamanicArts/manifold/commit/e0076b410fbdb8290cb6b820e45bf6148ce12dbd))
- Optimize AnalogFilter, Wavefolder, and WavetableOsc inner loops for Wasm realtime CPU ([`eed4a2ee`](https://github.com/ShamanicArts/manifold/commit/eed4a2eea0e83bdfc739af07665a32cbc779f4c2))

### Fixed

- **native:** honor declared output bindings during offline bounce ([`b512d2c9`](https://github.com/ShamanicArts/manifold/commit/b512d2c9b305abc35c2d5a062bffb4f21e827304))
- **spectral:** allow Blood-required indexed range loops in eq8 for Rust 1.101 clippy ([`fd5c911e`](https://github.com/ShamanicArts/manifold/commit/fd5c911e3ab65896e13ddbb53c7d4355b8526ff6))
- **spatial:** preserve quad and 5.1 outputs for blocks larger than 2048 frames ([`87feac17`](https://github.com/ShamanicArts/manifold/commit/87feac1774026c7c736b8f1006ed42a5da7facfa))
- **stream:** zero-pad partial WSOLA grains and drain overlap at EOF ([`d3266a2d`](https://github.com/ShamanicArts/manifold/commit/d3266a2d2418ee8cd6f33129be44a91cc46ea487))
- **tape:** rewind processing state and discard pending capture on graph reset ([`9e4a290c`](https://github.com/ShamanicArts/manifold/commit/9e4a290c1bddb13d13fcba07b560a8f00d72126c))
- **fx:** switch responses on the exact zero-gain frame across callbacks ([`a8cab4cd`](https://github.com/ShamanicArts/manifold/commit/a8cab4cd6ae3164dc3d6d8c0be22022bbbda86e8))
- **fx:** recognize short custom IRs with silent left or cross-only paths ([`70a66758`](https://github.com/ShamanicArts/manifold/commit/70a66758526df58c99ca2d5edda5b61a275271ce))
- **tape:** preserve flywheel response in seconds across sample rates ([`129f7925`](https://github.com/ShamanicArts/manifold/commit/129f79255bd8cdadb5cb9351e96a7cdf24c935a3))
- **confined:** exercise the PCM base64 encoder before selecting its fast path ([`38aa37eb`](https://github.com/ShamanicArts/manifold/commit/38aa37eb6c564691ae22a2f5520341048f914f74))
- **spectral, spatial:** restore Blood lowering compatibility on vocoder and foa_decoder and rebuild Wasm ([`b18066c8`](https://github.com/ShamanicArts/manifold/commit/b18066c8b574b2cfe4c32e2125419d124f445530))
- **stream:** count underruns at the read boundary, avoiding post-seek races ([`5a58c618`](https://github.com/ShamanicArts/manifold/commit/5a58c6188b68e4f1350fa34901a88ceb195148e6))
- **compose:** keep seeded replay and pitch taps portable to Blood ([`1b74cb79`](https://github.com/ShamanicArts/manifold/commit/1b74cb79c138612f7cf6ecfcb6a11484c719a69b))
- **spectral, spatial:** resolve J01 sine-bank norm glide, V01/V04 vocoder dry-tracking and tail, W04 FOA 5.1 center/LFE ([`86727e48`](https://github.com/ShamanicArts/manifold/commit/86727e48ced89c190e1b3e149ca893051e9ec93f))
- **vst3:** register hidden IMidiMapping params and strip vst3Bypass before package parse (PC-034) ([`683819b1`](https://github.com/ShamanicArts/manifold/commit/683819b10df324c335168bd6198e88b33beaecb9))
- **editor, web-view:** pass initial WebView size on Linux, forward resize, and accept export { fn as default } (PC-032, PC-033) ([`6325632f`](https://github.com/ShamanicArts/manifold/commit/6325632f10be434aec10dcaf1773a1f77f5955ce))
- **transport:** retain the absolute frame when a loop wraps inside a block ([`03b9b4de`](https://github.com/ShamanicArts/manifold/commit/03b9b4de271518c8d4d6eaef1ed8f1f9f12994b4))
- **compose:** replay Euclidean chance and offer deterministic per-step seeds ([`7914bbf8`](https://github.com/ShamanicArts/manifold/commit/7914bbf883b50eb7da855623985d2e11f9ccbe43))
- **pack-synth:** keep membrane impact and snare power stable across sample rates ([`c74fde66`](https://github.com/ShamanicArts/manifold/commit/c74fde66b2487d99329d54719773a35069697157))
- Fix Wave 3 research atlas issues (M08, M09, M10, W03, A05) and optimize FormantFilter settled path ([`78756fd8`](https://github.com/ShamanicArts/manifold/commit/78756fd81cab590d6d75e11c9653bca78c61521a))
- Fix Tier-1 spectral, analysis, true-peak and FDN RT60 accuracy bugs (S03, S04, A03, D04, D13) ([`3465ea4e`](https://github.com/ShamanicArts/manifold/commit/3465ea4ec4e84292bb89bfd35311c2e3512f191b))
- **dsp:** resolve 8 Tier-1 physical model and analog filter accuracy bugs (O01, O09, O11-O13, F01, F02, F04) ([`3ee02762`](https://github.com/ShamanicArts/manifold/commit/3ee0276280dd34e80ed184e6f15223548be9d4f4))
- Fix Tier-1 timing and composition bugs (N08, N09, N13, N15, N20, N23, N24) ([`f210d093`](https://github.com/ShamanicArts/manifold/commit/f210d093e35cbe24b5f1dd2784ccdf66fbb61da9))
- Fix recording overrun timeline, freeze cache leases, and bounce tail guard ([`2b77c8b8`](https://github.com/ShamanicArts/manifold/commit/2b77c8b8cc51e8538e9a755f8f75bbf63366fdeb))
- **packs:** resolve D03, D11, O14, N16, S01, and V02 DSP and contract bugs ([`c644aa36`](https://github.com/ShamanicArts/manifold/commit/c644aa36ab6b30654c8d938b91019492d585e2a8))
- **clap, vst3, plugin-host:** handle pruned host parameter slots while active (PC-027) and apply preset modRoutes on preset switch (PC-028) ([`660124ba`](https://github.com/ShamanicArts/manifold/commit/660124bae2b8c3d1827e5f8528ac6201e2fd69a3))
- **modulation:** unwrap forwarded poly() controls to per-voice stereo targets (PC-026) ([`81eddeb5`](https://github.com/ShamanicArts/manifold/commit/81eddeb50a8d90c85cd445eb0a5d7951e293213a))
- **cli:** keep manifold export --check in memory and ignore local export/tmp dirs ([`abe2f7e8`](https://github.com/ShamanicArts/manifold/commit/abe2f7e8677760040dcdcdbee9aeeba81cbcac09))
- **core, spectral:** fix LinkClock host beat boundaries, SineBank gliding norm step, and Vocoder dry-bypass/tail ([`5e5404c6`](https://github.com/ShamanicArts/manifold/commit/5e5404c63e27b8064b4b43bc6a60134a6bdeb104))
- **core, compose, daw:** preserve fractional Ramp wrap debt and satisfy Rust 1.101 clippy ([`8ed949c6`](https://github.com/ShamanicArts/manifold/commit/8ed949c60c97ef198347c4ba31631d1c16f3c78e))
- **core, clap, fx, blood, ui:** fix Blood lowering, CLAP vel-0 NoteOnId, f64 Ramp/Slew, Chorus/Phaser first stereo split, and PC-021/PC-022 UI fixes ([`438439a8`](https://github.com/ShamanicArts/manifold/commit/438439a8c6c9045a8ebda83eb5b254966e806901))
- **stream, io, compose, daw, native, clap:** fix warp, MIDI align/ping, compose/DAW note tracking, punch-merge curve, and CLAP vel-0 bugs ([`9ddfaf88`](https://github.com/ShamanicArts/manifold/commit/9ddfaf8806f6193c0c929b905e404020cf0ff845))
- Fix P1/P2 DSP, state, timing, and spatial bugs in synth, fx, and spatial packs ([`0586ff3b`](https://github.com/ShamanicArts/manifold/commit/0586ff3b56a8338bab30c956cf583719eb21260a))
- **spectral, sampler, looper:** resolve P0/P1 DSP, DC, default, and ring-boundary bugs ([`51679699`](https://github.com/ShamanicArts/manifold/commit/51679699ffca6ce1712a1fe3f1d4f55b1c0ec029))
- **pkg, ui, headless:** fix worklet mod telemetry, live mod route toProjectJson sync, widget listener cleanup, scope narrow header, and NaN ABI guard ([`89691d6c`](https://github.com/ShamanicArts/manifold/commit/89691d6c861002ee97c870e283b611433b7b042d))
- **core, vst3:** track note_id in VoiceAllocator, update post-wire mod telemetry, sum DAG tails, and fix VST3 IoLayout bypass ([`b96bfbec`](https://github.com/ShamanicArts/manifold/commit/b96bfbec8bf5651a8e556371fa4bfce9e845b9f1))
- **core, pkg:** fix ModulationTable commutativity & 32-sample latch cadence, idle_sleep scratch leak, SignalAnalysis underflow, and tarball packaging ([`3d1c0740`](https://github.com/ShamanicArts/manifold/commit/3d1c0740a403c0863a627679f54378e632f51a21))
- **synth:** move ModMatrix config and opaque-state helpers to pack.rs so Blood lowering stays green ([`0ee61c6a`](https://github.com/ShamanicArts/manifold/commit/0ee61c6aae13dd898f5be950accf0d8e5805369e))
- **core, synth:** fix idle_sleep CV-only ADSR & CV-modulated branches (PC-013) and WavetableOsc Flip DC rectification (PC-014) ([`a5db8cfc`](https://github.com/ShamanicArts/manifold/commit/a5db8cfcffcc835cb025b61f8fee5ea197528951))
- **sdk, synth, ui:** resolve SDK, synth, and UI paper cuts (preview UI map, keyboard MIDI velocity, limiter bool config, ModMatrix OPAQUE_STATE, poly CV inputs/broadcast, describe meters, ui-perception tabs) ([`b56288c4`](https://github.com/ShamanicArts/manifold/commit/b56288c4847d9650f4abfeedada54964bafca83c))
- **stream:** de-click Varispeed loop wraps, mode switches, and edge reads in WarpEngine ([`32ff4179`](https://github.com/ShamanicArts/manifold/commit/32ff417943067b54b7f1d6036a2282ed8a8bbed0))
- **io:** resolve Round 77 cpal lifecycle, input formats, direction matching, and midir lookup findings ([`865767d7`](https://github.com/ShamanicArts/manifold/commit/865767d71c6b00c81b4c538dce0215dfea585fa6))
- **core, stream, blood:** resolve Round 75 sub-span FeedbackSend/Ambisonics, stream transfer/seek, and MIDI clamp findings ([`a556200f`](https://github.com/ShamanicArts/manifold/commit/a556200fa9180633cc9e386fc4a0c067c19ab38e))
- **blood, stream:** lower timeline::fade_gain in manifold-blood and satisfy clippy::manual_contains ([`e1f30cd9`](https://github.com/ShamanicArts/manifold/commit/e1f30cd9d1b3a633cdbe9caacdd436513f7b5956))
- **core:** remove VoiceSynth unsmoothed 1/sqrt(count) step and add RT audio priority + spin-then-yield to AudioWorkerPool ([`4718b21a`](https://github.com/ShamanicArts/manifold/commit/4718b21a419244fdd08be575b609edb637c1ba7a))
- **io:** satisfy Rust 1.100 needless_range_loop clippy lint in LoopbackAudioBackend ([`b6142bb7`](https://github.com/ShamanicArts/manifold/commit/b6142bb7274be4df131632d8a31eacf5e7944fbf))
- **pack-daw:** satisfy Rust 1.100 needless_range_loop clippy lint in MidiClip::fire_note_at ([`cf8d71db`](https://github.com/ShamanicArts/manifold/commit/cf8d71db6f76f997d0d4403a7272a8b191203fbb))
- **core, browser:** transactional live-route rollback, SVF non-finite recovery, and browser lifecycle diagnostics (fixes #7) ([`3c7e4c32`](https://github.com/ShamanicArts/manifold/commit/3c7e4c328510c729770d875137f32cc5d7eda577))
- **ui, synth:** snap discrete ProjectView controls and align bowed-string freqHz catalog max to 4200 Hz ([`45472400`](https://github.com/ShamanicArts/manifold/commit/45472400bf964007f194165be9dab0a02f9b951f))
- **ui, catalog:** fix non-dB mountFader scaling and sync generated port catalog ([`893a2298`](https://github.com/ShamanicArts/manifold/commit/893a229829e501e22d3d3a411753610ed7f209d4))
- **packs:** deterministic reset/seek across ring, fdn-tank, bowed-string, sine-bank, and voice-bank ([`68b98162`](https://github.com/ShamanicArts/manifold/commit/68b98162d7badd08299ca25109d4a58f958f2803))
- **core:** MPE Master Channel sustain/CC120/CC123 and reset_processing state hygiene ([`7fb1d6f1`](https://github.com/ShamanicArts/manifold/commit/7fb1d6f1173ad5c9f92618c8d6e6706c49ecfe75))
- **core:** preserve custom MIDI drain FIFO order and monotonic split-block offsets ([`93fe86e3`](https://github.com/ShamanicArts/manifold/commit/93fe86e3fcc683b77bf459bde8a500fc8262e0eb))
- **manifold-blood:** resolve Round 21 P1s (unconditional receive_resource writeback, data.len()/2 deinterleave, slice null guard) ([`86ae270b`](https://github.com/ShamanicArts/manifold/commit/86ae270bb0ceeb0b4348ee0b6efebfcbeec15234))
- **manifold-blood:** resolve Round 17 audit findings and lower pitch-sync-mangler + pitch-detector (7/17 pack-spectral) ([`6c1d4777`](https://github.com/ShamanicArts/manifold/commit/6c1d47775d4664af6476dc12d79478eb59964cfb))
- **manifold-blood:** resolve Round 15 audit findings and lower manifold/midi-clip (6/7 pack-daw) ([`13aa8825`](https://github.com/ShamanicArts/manifold/commit/13aa88252efbac45d0f5af52e5582b42df8af329))
- **blood:** gate Unix-only saturator fixture path in promotion pack test ([`7a28a64e`](https://github.com/ShamanicArts/manifold/commit/7a28a64e739497d706bb1bc9e7e35c3ec4fbc8b6))
- **rt:** replace ArrayQueue retirement with wait-free reverse-SPSC ring in ParameterMailbox and GraphHost ([`e97d56af`](https://github.com/ShamanicArts/manifold/commit/e97d56af9a6e498881214de068963fc016d7e32a))
- **blood:** resolve Trammel round-2 blockers (OS-owned 64 KiB TLS scratch, nested closure guard, shadowed input/key, __ prefix) ([`f03e33af`](https://github.com/ShamanicArts/manifold/commit/f03e33afced79f7b3c1762c6d18820876c7c1a99))
- **blood:** address Round 3 findings (thread-private scratch, lexical scoping, opaque promotion, Drop-free RT TLS) ([`c2c16e3c`](https://github.com/ShamanicArts/manifold/commit/c2c16e3c70cbfd4dc489e10c84f61921b6517cdb))
- **blood:** address Round 2 review findings (port bounds, off-thread prime, semantics, tails, promotion binding) ([`30e0ad87`](https://github.com/ShamanicArts/manifold/commit/30e0ad87bdc38383e75475b5380c05bd43ae611c))
- **blood:** address adversarial review findings across adapter, SDK, lowerer, oracle, and verify ([`9703f3ed`](https://github.com/ShamanicArts/manifold/commit/9703f3eda99d2b75149a9aee253d3ad5f6ec7d6c))
- **packaging:** add env/compile-time overrides for editor binary and assets, symlink canonicalization, and aarch64 VST3 layout ([`3340f752`](https://github.com/ShamanicArts/manifold/commit/3340f752474629a049b32ae9d35a452a73b290c2))
- isolate latency seqlock from clear churn, eliminate two-atomic fallback tearing, and close stamp reservation gap ([`b9e59f45`](https://github.com/ShamanicArts/manifold/commit/b9e59f4550ada420af06ffd3040414dfba5d29ea))
- double-buffer per-slot latency banks for wait-free scalar reads and unify snapshot latency resolution ([`1badd4df`](https://github.com/ShamanicArts/manifold/commit/1badd4dfdb793457a86a562f565e2b570c9c1f52))
- use full 64-bit per-slot latency stamps and strictly wait-free audio metadata publication ([`82587b15`](https://github.com/ShamanicArts/manifold/commit/82587b154b5469e429fed6b5a6b8fc47c0b0197e))
- enforce stamped latency ordering, shared batch preflight, and zero-delay disconnected PDC aligners ([`e61dd4f6`](https://github.com/ShamanicArts/manifold/commit/e61dd4f6f7c3356d27fd4bef33236057f1e5e1e7))
- harden seqlock ownership, wait-free SPSC retirement, PDC disconnect/handoff, atomic batches, VST3 MIDI, and replay bounds ([`42ef41f8`](https://github.com/ShamanicArts/manifold/commit/42ef41f83d7bf0a01f4260c10aa7671c1b34f769))
- **clap:** gate Unix dlopen example with cfg(unix) for Windows CI ([`4139413f`](https://github.com/ShamanicArts/manifold/commit/4139413fd50f9a1f923630df40362cdcdc36d555))
- **ui:** rewrite remaining .d.ts imports in packages/manifold/ui to relative parent paths ([`1d9618fb`](https://github.com/ShamanicArts/manifold/commit/1d9618fbb0f3a6f6499e7f53b0348ce345cf21b2))
- **jsr:** support JSR ./manifold_ext & ./env Wasm imports and fix manifold-ui-web jsr: subpath rewriting (v0.2.21) ([`49717885`](https://github.com/ShamanicArts/manifold/commit/49717885b642adc6ac1f3e4b075ea5ea67350543))
- **jsr:** add parameter-names.generated.js stub for Deno/JSR type resolution ([`f83b908d`](https://github.com/ShamanicArts/manifold/commit/f83b908d6a2a5cab8665c199ce827181aade0842))
- **jsr:** include dom + dom.iterable in deno.json compilerOptions.lib for Web Audio / DOM types ([`00afa276`](https://github.com/ShamanicArts/manifold/commit/00afa276442f2cd9d127419aef86901ab54f90a1))
- **a11y:** lock slider arrow focus, set slider orientation, and wire VST3 keyboard/focus forwarding ([`701f55bc`](https://github.com/ShamanicArts/manifold/commit/701f55bc764beaf1641dc35244d1785e0929874f))
- **cli, ui-perception:** scan imported local JS modules for UI emoji while ignoring comments and console logs ([`1bd527af`](https://github.com/ShamanicArts/manifold/commit/1bd527af13f2fc6f97ca1311e10bc0f85631c0d1))
- **dsp-bench:** read engine version dynamically from packages/manifold/package.json ([`a2c1b859`](https://github.com/ShamanicArts/manifold/commit/a2c1b859fd69ce23df98cc0ce76a954740a637c9))
- **ui-web:** gate standard scrollbar rules via -moz-appearance so Chromium/Electron always renders slim scrollbars ([`1e984e67`](https://github.com/ShamanicArts/manifold/commit/1e984e676332a7ecdc306e096b8bf369f973caa1))
- **dsl:** preserve audio signal ports colliding with parameter names (compressor/noiseGate sidechain, sineBank sync) and exempt connected terminal sinks in inspect ([`c8ddca9b`](https://github.com/ShamanicArts/manifold/commit/c8ddca9b0e0a78e36371d9039d23126dbe2df713))
- **device:** recursively expose controls nested inside ui.group/row/tabs on BrowserDeviceHost, headless, and inspect ([`ca187f6f`](https://github.com/ShamanicArts/manifold/commit/ca187f6fd6153909035f8705196e749ecfc0e2c4))
- **ui-web:** scale keyboard black-key width proportionally (~60% of white keys) via container query ([`2bda6f9a`](https://github.com/ShamanicArts/manifold/commit/2bda6f9a7981af980a5946ecdb47e90f56e2799d))
- **ui-web, browser:** guard palette aliases against black canvas fallback, clip timeline subtitles, and wire prepared exportNodeResource ([`d664bc74`](https://github.com/ShamanicArts/manifold/commit/d664bc7453e73724d7d464caf6fb8b6c30a239d9))
- **dx:** fix cold-start friction found by blank-slate DeepSeek run (init resonance range, compact-slider .mf-slider, keyboard-panic CSS, scope compareSamples: null, SKILL §5 count) ([`7a9edc71`](https://github.com/ShamanicArts/manifold/commit/7a9edc714044eb4e640347fb841fcf6c8bc29055))
- **daw-ui:** use canonical theme.surfaces/ink tokens and --mf-* CSS vars so DAW widgets obey Daylight-Lab and all themes ([`fc70c323`](https://github.com/ShamanicArts/manifold/commit/fc70c323fb2cdfc612e168b2b2336ce767d094d5))
- **fx:** satisfy Rust 1.100 clippy needless_range_loop in convolver and refresh v0.2.0 Wasm binaries ([`97d95ed4`](https://github.com/ShamanicArts/manifold/commit/97d95ed4c96f798cf4101f786a77e697e400a1fd))
- snap f32 range-drift on parameter validation, enable global QWERTY on mountKeyboard, and add DC/ceiling protection to Shimmer feedback ([`65b0d81c`](https://github.com/ShamanicArts/manifold/commit/65b0d81c99a6b06e273796cd20cf4242225b361a))
- Fix feedback bus retention across process_io_buffers_range and propagate FeedbackReturn liveness in set_route ([`3e852d2b`](https://github.com/ShamanicArts/manifold/commit/3e852d2b98651160f07317c3ac2534c13b631109))
- Fix CLAP discrete parameter rounding and bounded automation burst handling for clap-validator compliance ([`08869e5d`](https://github.com/ShamanicArts/manifold/commit/08869e5dd6df4124e59d444a80ee621ccdb63e7a))
- Fix VST3 MPE noteId lookup, INoteExpressionController, kIsProgramChange, IMidiMapping bounds, PDC-aligned clickless bypass, and full MIDI out ([`ab881282`](https://github.com/ShamanicArts/manifold/commit/ab8812828ba210fcbd4e95c0806bc5a76ecf37e9))
- Fix native-gui feature gate fallback, CLAP/VST3 HiDPI scaling, initial X11 sizing, and zero-alloc X11 paint ([`4e2932a4`](https://github.com/ShamanicArts/manifold/commit/4e2932a43fbc14c369518a5bc3ef16e3d07684e7))
- Fix FeedbackZone CV, MPE modulation, Ports-and-Adapters tail_samples, state transfer, midi_stack cap, and O(1) Limiter deque ([`46f3bfb7`](https://github.com/ShamanicArts/manifold/commit/46f3bfb754a204696374414b5ef6669f10c065b2))
- Fix AudioWorklet SAB MIDI export, auto-attach, wraparound, package files, and Partials multi-memory OOB ([`639cac8e`](https://github.com/ShamanicArts/manifold/commit/639cac8e67cb1f16b55ec8303d6ac96c0637e5eb))
- Fix native egui preset bar layout so ProjectView renders inside CentralPanel ([`26869c41`](https://github.com/ShamanicArts/manifold/commit/26869c418e13a93490990486ac11dc3f5254db57))
- Fix manifold/tape-deck capture-strip export to pass bins-per-strip to fill_capture_strips ([`adae7460`](https://github.com/ShamanicArts/manifold/commit/adae74600d909ab34c5ed4dc22a5fc0978518bc9))
- Fix SVF/waveShaper/mixer9 warts, clean prepared ABI, and add capability-driven node extensibility ([`020a548b`](https://github.com/ShamanicArts/manifold/commit/020a548b17a5113666b67d8c9b77ffd839a93315))
- Fix compact-slider fill dimming glaze and clarify UI-agnostic style guidance in SKILL.md ([`f93e0f34`](https://github.com/ShamanicArts/manifold/commit/f93e0f34d206eaa2472ccfcfba09949c13334d24))
- Fix CLI choiceValues display, add pitch analysis, and polish browser/slider ergonomics ([`537e59ea`](https://github.com/ShamanicArts/manifold/commit/537e59ea6b3b9bd406ad240cbc711e2d5da0aa68))

### Changed

- Publish the selector with the runtime's own control snapshot after successful processing ([`043c94de`](https://github.com/ShamanicArts/manifold/commit/043c94de5b6a0d19ed55ba35e33aaf50e59d5e1d))
- Persist the VST3 program selector alongside the edited parameter state ([`be63fe17`](https://github.com/ShamanicArts/manifold/commit/be63fe1770f6eefe8424b83a1e360da69b89897f))
- Rebuild combined FX and spectral from a clean target after the Blood changes ([`7fd790f7`](https://github.com/ShamanicArts/manifold/commit/7fd790f72825ce967195e1a7b7da8c11d2b17af3))
- Lower sample-based wake and wander in Blood and honor the optional insert ([`a343610c`](https://github.com/ShamanicArts/manifold/commit/a343610c9d2e7c1b7ccfd5fde238f87e2c34fb0b))
- Preserve the modal bank glide interval across callback boundaries ([`cd2d05c3`](https://github.com/ShamanicArts/manifold/commit/cd2d05c36fbba2cf399803185ef27eedc701b71d))
- Clock delay modulation in samples and align effect wake-up to the first active frame ([`106d05e0`](https://github.com/ShamanicArts/manifold/commit/106d05e081d2f935f2a1eb4c1e922f44928e4f21))
- Include terminal sample peaks in the loudness hold before FIR catch-up ([`29ff00f5`](https://github.com/ShamanicArts/manifold/commit/29ff00f5c3908901bb3112a153b51c54c077495b))
- **native:** compare the mono bounce with stereo sample pairs ([`2280c2cc`](https://github.com/ShamanicArts/manifold/commit/2280c2cc396a4f88435ed614334aa37452e4e463))
- Let the bowed string decay to silence instead of truncating offline bounces ([`941609e5`](https://github.com/ShamanicArts/manifold/commit/941609e554fce7f92ebc37efdd36b4b77e5fbbf2))
- Regenerate integrated packs and catalog through #112 on 5e4130ae ([`766ec2cf`](https://github.com/ShamanicArts/manifold/commit/766ec2cf90e0a2b5147df5e8d09e726a0ca48ce5))
- Keep the bowed string waveguide at the requested bass pitch ([`484509e5`](https://github.com/ShamanicArts/manifold/commit/484509e5976d8cb94ba1094d8d6b87190f8cc807))
- Expose calibrated independent and linked stereo envelopes to the gain computer ([`6fcd34bd`](https://github.com/ShamanicArts/manifold/commit/6fcd34bd37febf17424822676fb3e104ba67f6cc))
- Count allocations only on the DAG caller and every registered pool worker ([`c2e3c6bd`](https://github.com/ShamanicArts/manifold/commit/c2e3c6bd87d9ad29669ce5ee7d26efe33caa97cb))
- Include rotary cabinet in confined authoring ([`66699f09`](https://github.com/ShamanicArts/manifold/commit/66699f090f9a5d1062ea0692cbb5f810d2f30788))
- Regenerate the integrated authoring bundle for audio-rate voiced crossfades ([`b7918f67`](https://github.com/ShamanicArts/manifold/commit/b7918f678ba2fbba0f39c996f274552091aa896b))
- Refresh integrated catalog, spectral and synth packs, and both browser hosts ([`7acb9304`](https://github.com/ShamanicArts/manifold/commit/7acb930450b4aac09b888eb3b976fa25d072fc30))
- Crossfade voiced and dry signals at audio rate through callback splits ([`351350c4`](https://github.com/ShamanicArts/manifold/commit/351350c4f99aab65432e7813dae291b67504b881))
- Rebuild the prepared host with the through-zero oscillator catalog ([`3f2e6eba`](https://github.com/ShamanicArts/manifold/commit/3f2e6eba0b97622bd16ab09a51ba0180e421dbd5))
- Apply a stereo-linked ratio mask from a separate spectral key ([`a54c00ac`](https://github.com/ShamanicArts/manifold/commit/a54c00ac4ad2cef10db00a26036c1e78dfb366e4))
- Expose stereo spectral descriptors, hop ticks and novelty as control signals ([`a0fe64e1`](https://github.com/ShamanicArts/manifold/commit/a0fe64e1eb165b4c3887dd5d4986833c4714e0d2))
- Fade to unshifted input when pitch tracking drops out ([`272f0d35`](https://github.com/ShamanicArts/manifold/commit/272f0d35ba51d861e8cf61b6c615ccc573a9fe82))
- Format key port type assertions ([`c274d99e`](https://github.com/ShamanicArts/manifold/commit/c274d99e8e80945ac758bdd04f45333c475a07a3))
- Format note focus declarations ([`017a1ccf`](https://github.com/ShamanicArts/manifold/commit/017a1ccf7c67f3fe71a165e794565c64cae36d92))
- Normalize note focus and dynamic EQ declaration formatting ([`44f1287d`](https://github.com/ShamanicArts/manifold/commit/44f1287d319bfb745f53b31c84102091460b042c))
- Refresh the confined bundle after the sequencer, vocoder and dynamic EQ updates ([`e465642e`](https://github.com/ShamanicArts/manifold/commit/e465642e6fc51b96192420425f7eaa744fb38e7f))
- Preserve MIDI Clip projects saved before the pattern selector ([`d5147522`](https://github.com/ShamanicArts/manifold/commit/d514752237fb9c412df2ca9b03f7cc2f4eb18c8f))
- Retune dynamic EQ detectors and allow an external stereo key ([`d79fd869`](https://github.com/ShamanicArts/manifold/commit/d79fd869e9ae64e3100f2b91b3ea1a58a4df5849))
- Reopen Euclidean and Turing projects predating replay controls ([`8634f86a`](https://github.com/ShamanicArts/manifold/commit/8634f86a7dc30138feaf21275796222a8abdfe21))
- Refresh SIMD packs for convolver restore, tape reset and inertia, and main wavetable changes ([`1460f730`](https://github.com/ShamanicArts/manifold/commit/1460f730f266f0063299468feb66e5c804dcf3a0))
- Apply vocoder controls to every analysis and carrier lane ([`0a35ebd4`](https://github.com/ShamanicArts/manifold/commit/0a35ebd40ff2c22450e573b79bc89bda34d9d091))
- Resolve pack constructor fields from the shared manifest before iframe worklet startup ([`b593e53b`](https://github.com/ShamanicArts/manifold/commit/b593e53b8a2afa55ebfdd6eb8758456247985afa))
- **fx:** refresh the dynamic SIMD Wasm convolver module ([`0642f076`](https://github.com/ShamanicArts/manifold/commit/0642f07620080d1e96a1383193e66e5bbb589734))
- Regenerate 178-node authoring catalog and matching SIMD, prepared and dynamic pack runtimes ([`352161cb`](https://github.com/ShamanicArts/manifold/commit/352161cb76e70f020cfc7a7ac113368c2d314c4a))
- Read unseeded granular projects unchanged and reject partial or fractional arguments ([`e87f9fe4`](https://github.com/ShamanicArts/manifold/commit/e87f9fe418caea674b4393ee96338018ca95624a))
- Keep omitted defaults editable without mutating legacy rack projects on export ([`19a7bc89`](https://github.com/ShamanicArts/manifold/commit/19a7bc89a5a2da0e4eba59ea8e07ff2c655efd3a))
- Attribute CLAP allocation checks to the full render thread and individual callbacks ([`cbe4cfa8`](https://github.com/ShamanicArts/manifold/commit/cbe4cfa8b19490b8ab3e4fa47a5fdc6ed668992f))
- Expose repeatable granulator resets and first-grain scheduling to graph authors ([`3a4f1f9b`](https://github.com/ShamanicArts/manifold/commit/3a4f1f9b0666c1e621cec317d3c7b33b33ab1b0a))
- Offer numeric envelope points and patch cable pickers without dragging ([`0d73422f`](https://github.com/ShamanicArts/manifold/commit/0d73422f1302c712796e9e67d68ce54e1eaeedea))
- Reopen projects predating ping-pong, wavetable extensions and detector floor ([`48282120`](https://github.com/ShamanicArts/manifold/commit/4828212071f3c2e790153e5dd5f5e107db721ef2))
- Follow newest polyphonic onset and expose generation-safe voice telemetry ([`66bec323`](https://github.com/ShamanicArts/manifold/commit/66bec323750c65827b30f7378a71d1bbd32f141d))
- Expose prepared delay bounds and reject unsupported time edits on request ([`3a648a89`](https://github.com/ShamanicArts/manifold/commit/3a648a892cbda8773c1d3ec6aacdf7fd5a3fb97e))
- Render temporal sine banks on a 16-frame scan grid across callbacks ([`978b3ace`](https://github.com/ShamanicArts/manifold/commit/978b3ace00f4e0b7472b327365283615682c4295))
- Share sample-offset release logic with the Blood-compatible constant tempo path ([`6e8f5fae`](https://github.com/ShamanicArts/manifold/commit/6e8f5faee02a733d57d74cb1e4e5506dc0ddf1f6))
- **compose:** use release script SIMD settings for replay artifact ([`38d4defb`](https://github.com/ShamanicArts/manifold/commit/38d4defb2ce993c87b3ae41987cd0c4f2b0ecede))
- Refresh partial revisions on scan movement and upstream changes ([`e64c826c`](https://github.com/ShamanicArts/manifold/commit/e64c826c1ba79e63854e7e9d4964baa96487b33e))
- Retain source-frame landmark edits across offline reanalysis ([`5a03a922`](https://github.com/ShamanicArts/manifold/commit/5a03a922044893c749533be83b1f25de51840789))
- **catalog, wasm:** wire PC-035 WavetableOsc spectral/Squeeze and PC-036 SampleRegion pingPong metadata and rebuild Wasm ([`8629e88b`](https://github.com/ShamanicArts/manifold/commit/8629e88b5615e78ba56f593907e46cb0ee4512e0))
- Track channel-aware monophonic occurrences and preserve repeat attacks ([`749a3158`](https://github.com/ShamanicArts/manifold/commit/749a3158d1e85b757dae74b4fd6c4f02e5ecebad))
- Carry sample offsets alongside dynamic MIDI records in all three Wasm bridges ([`e74a93cb`](https://github.com/ShamanicArts/manifold/commit/e74a93cb17b5a4161592dc1762a1355d54d8b857))
- Schedule local MIDI Clip notes and releases within callbacks ([`0c037e4e`](https://github.com/ShamanicArts/manifold/commit/0c037e4e754079d46bb6fd20180387c37ee8eb75))
- Carry AUv3 automation duration through unequal native callbacks ([`38c81c6a`](https://github.com/ShamanicArts/manifold/commit/38c81c6a3b8181fe328b30816f4194fd6c00f4d7))
- Preserve fractional clock meters and release grid and play ownership independently ([`5183f31b`](https://github.com/ShamanicArts/manifold/commit/5183f31bc98b4c595d8a25f212f84d8c6b44f16b))
- Do not advertise AUv3 ramping on indexed controls ([`80274fc5`](https://github.com/ShamanicArts/manifold/commit/80274fc590faf0ceabc497419c76491b037bafe2))
- Refresh both core runtimes with explicit output alignment ([`71cc1ad0`](https://github.com/ShamanicArts/manifold/commit/71cc1ad04c89141069768faf4bfea9ad9450da80))
- Align explicit host output lanes within declared latency groups ([`9e77312c`](https://github.com/ShamanicArts/manifold/commit/9e77312c9c732b9d58c88e2f35f521d2d4ee29cf))
- Route linked round-robin hits and key-up layers through a shared take ([`cb5ce115`](https://github.com/ShamanicArts/manifold/commit/cb5ce11530750fe23083c8c9b8eb4c5aacbb7188))
- Select a single round-robin take per accepted performance ([`0a4dc2d2`](https://github.com/ShamanicArts/manifold/commit/0a4dc2d298071e3fe83cec88f2c62a4eefe8c95f))
- Register the performance primitives and verify combined graphs ([`b7eba45f`](https://github.com/ShamanicArts/manifold/commit/b7eba45f3c430c77fa8510832e44a205c6ddca01))
- Verify both browser queues, refresh Wasm and document performance limits ([`180d62b4`](https://github.com/ShamanicArts/manifold/commit/180d62b4de2810c4bc9b7c9cd283deb9eb4e9068))
- **catalog, wasm, docs:** regenerate catalogs, confined bundle, SKILL.md, and Wasm runtimes for PC-023/024/025 & LinkClock/Spectral fixes ([`9eee11b4`](https://github.com/ShamanicArts/manifold/commit/9eee11b477632473e678345b59ad7241fda8cced))
- Keep stereo-split pack wrappers continuous on parameter reconvergence ([`c9606104`](https://github.com/ShamanicArts/manifold/commit/c960610404282b10560f1e3111e56f2e7b73a7c2))
- **stream:** give short-loop Windows NTFS stream tests realistic block cadence ([`5ab42c72`](https://github.com/ShamanicArts/manifold/commit/5ab42c728c9f9234440b6421f0cd4f8ce879951f))
- **ci:** wire manifold-{stream,io,host-clap} into CI/publish waves, restore Blood lowerer parity, add 16-stream parallel proof, and rebuild Wasm ([`be263877`](https://github.com/ShamanicArts/manifold/commit/be26387789defbe705833a74e41ef9c5e1164899))
- install packages/manifold dependencies before cargo test ([`1e7b4cd0`](https://github.com/ShamanicArts/manifold/commit/1e7b4cd00a800a0f16b153b7c91d0947d3eeda97))
- Wave L lowering (extra_sources, slice free-fn monomorphization, mut-slice closures: pitch-shifter, shimmer) ([`4f3bf763`](https://github.com/ShamanicArts/manifold/commit/4f3bf763766a4d068351693e791c9754cca29aef))
- Round 11 audit fixes + Wave K lowering (time-shaper, stutter, mod-delay) ([`92b5b3ff`](https://github.com/ShamanicArts/manifold/commit/92b5b3ff563c5403f2988c12559d0e21ac7a8f6f))
- Wave J lowering (fixed Vec<Helper>, nested heap helpers, dynamic tail, in-place mut loops: diffuser, foa-reverb, foa-binaural) ([`df2d4438`](https://github.com/ShamanicArts/manifold/commit/df2d44388c86c90da90be2615a0c1c8a3352ebe6))
- fix Round 9 audit findings (loop-ctrl guards, get_mut else, typed disjoint rows, OptInputStereo lengths, heap copy guard) ([`ccef2937`](https://github.com/ShamanicArts/manifold/commit/ccef293727775f0526296d49ce2da3070a8006c5))
- fold Round 8 hygiene, add Box<[f32; N]> + disjoint rows + opt planar helpers, and lower Wave I (plucked-string + fdn-tank) ([`4dd80043`](https://github.com/ShamanicArts/manifold/commit/4dd80043f9a99dbf2d00b1d98e197a3d1b707b30))
- fix Round 7 heap-ownership, U64Buf, loop writeback, and OptU8 audit findings ([`c8f51785`](https://github.com/ShamanicArts/manifold/commit/c8f517856cf96475a3bcf44e79833db6ee7e5db0))
- fix Round 6 smells, add U64Buf + heap helper ownership + match EventKind, and lower Wave H ([`d9b86993`](https://github.com/ShamanicArts/manifold/commit/d9b86993cf4dfbf916c25b8fee32320b0336c258))
- fix Round 5 audit findings, unify OptF32, add EventKind MIDI lowering, and lower Wave G ([`067985f5`](https://github.com/ShamanicArts/manifold/commit/067985f55a6627ec8d07d69d1d22663b70af8c96))
- fix Round 4 audit findings, bundle FnScope, add F32Buf, and lower Wave F ([`9eb482fb`](https://github.com/ShamanicArts/manifold/commit/9eb482fbb7483075662e6f6ce9b87b35cdf86ab8))
- fix Round 3 audit findings, add O(1) state swap + receive_resource, and lower Wave E ([`46dbf88c`](https://github.com/ShamanicArts/manifold/commit/46dbf88c6e48a2e21fef847dd53f886011163ffc))
- fix Round 2 audit findings, atomic pack-fx handoff, and lower Wave D ([`9f2ee010`](https://github.com/ShamanicArts/manifold/commit/9f2ee01064f9db446bc0912181d6c4d74a0ff7df))
- fix Round 1 audit findings, split lowerer, and add Wave C2 ([`4bc1ab84`](https://github.com/ShamanicArts/manifold/commit/4bc1ab84021db591fe7f11edc8bb332fca800295))
- lower Wave C1b multiband-split, harmonic-fm-shifter, fm-operator, and eq8 ([`cd6f610f`](https://github.com/ShamanicArts/manifold/commit/cd6f610fb910cf4b1969348c2f5379725be41b47))
- expand lowerer for Wave C1 spectral, dynamics, and modulation nodes ([`c70cac0f`](https://github.com/ShamanicArts/manifold/commit/c70cac0fdb2a6f50667237b77a4b8a2679c6a002))
- **blood:** update Windows dynamic loader test for LoadLibraryW support ([`e33a8b9f`](https://github.com/ShamanicArts/manifold/commit/e33a8b9fbf46b77118f835c336d7eceff220a2a2))
- bump workspace rust-version to 1.99.1 to match psychoscript 0.9.0 ([`321d2079`](https://github.com/ShamanicArts/manifold/commit/321d207985b5fb35820fd0556c9adb4e923dbef6))
- resolve architectural smells across plugin-host, node presentation, project-js identity, compose, and confined bundle ([`1948a444`](https://github.com/ShamanicArts/manifold/commit/1948a4447a52c911c7121180c1789104d2690cac))
- **catalog:** sync generated JS/TS port catalog with MainVoiceBank supportsPanic capability ([`2a85c015`](https://github.com/ShamanicArts/manifold/commit/2a85c01568cd062330a318f27f399287448fc07d))
- **P14a/P14b:** add Shimmer & Multiband presentation v1 providers and read-only effective_crossover_hz vectors ([`f50db14b`](https://github.com/ShamanicArts/manifold/commit/f50db14bee592bea65d41c0802572b1ea4565a8c))
- **P13b:** verify MidiArpeggiator::timing_snapshot against emitted boundaries, tempo jumps, and partitions ([`c2cd480f`](https://github.com/ShamanicArts/manifold/commit/c2cd480fd7a3e652d60db01d52b23ebb80882272))
- **P13a:** add read-only GUI-independent MidiArpeggiator::timing_snapshot ([`8ffc9312`](https://github.com/ShamanicArts/manifold/commit/8ffc93122cb33f56d3bb3de21f9d3aa3854ac351))
- **P12:** add MidiArpeggiator repeated-note, Panic vs AllNotesOff, tempo-sync, and short-block edge tests ([`7bfc3677`](https://github.com/ShamanicArts/manifold/commit/7bfc3677d0ee3162aefe11e52052649eb284029e))
- **P11a/P11b:** add Shimmer parameter-law and Multiband crossover/sample-rate evidence tests ([`c462d313`](https://github.com/ShamanicArts/manifold/commit/c462d313f63f9d4c4935a67f5c95e93904854efc))
- **P10c:** add optional manifold/wavefolder DevicePresentationSpec v1 provider and fallback tests ([`c979e3b2`](https://github.com/ShamanicArts/manifold/commit/c979e3b2f8d2cb0a4dfa129502c6b1dd459feaea))
- **P10b:** add 65-point analytical wavefolder static transfer golden vectors ([`285f6280`](https://github.com/ShamanicArts/manifold/commit/285f62803bbde39784acff279120327b4b0dcf08))
- **P10a:** add zero-alloc static transfer curve helpers to Wavefolder reusing fold_raw ([`cb12667c`](https://github.com/ShamanicArts/manifold/commit/cb12667c6e8316c97553fde405ceeec2c3fc4229))
- **P9:** add manifold/eq8 dry/wet, cut, bypass, and low-rate Nyquist response golden fixtures ([`58159dcf`](https://github.com/ShamanicArts/manifold/commit/58159dcfc2aead5ee47f7168bf4433afb7b8cf77))
- **P8:** add MidiArpeggiator note-order, swing, hold/release, and partition-invariance vector tests ([`2857726e`](https://github.com/ShamanicArts/manifold/commit/2857726eceffe23fe8adf75b24f57a82b368cc6a))
- **P4a:** add manifold/plucked-string DevicePresentationSpec v1 and golden fixture ([`a3194d61`](https://github.com/ShamanicArts/manifold/commit/a3194d6118bb962960d5a7b4330c98dbb4f80d91))
- **P6a:** add GUI-free ParamScale norm/step helpers and fixed log_freq_bin_hz grid ([`26c678d8`](https://github.com/ShamanicArts/manifold/commit/26c678d868efbfd0e1292174198c040805012176))
- spectral/fx(P5a): add EQ8 64-bin/Nyquist and 5-processor dynamics GR contract tests ([`d9c249ea`](https://github.com/ShamanicArts/manifold/commit/d9c249eaf70c580ee631b423a3e55f25b05ab151))
- **P7a:** add downbeat-anchored compute_euclidean_downbeat and dual-orientation vector tests ([`2aa800d1`](https://github.com/ShamanicArts/manifold/commit/2aa800d1a49b5476e3db88b2746eaa540be1bdbc))
- **UP-P3:** add presentation validation suite, fallback cases, bounded no-load check, and golden JSON fixture ([`861eb8d9`](https://github.com/ShamanicArts/manifold/commit/861eb8d9480239438c8d2f43c0fce133f5874f00))
- **UP-P2:** add static manifold/granulator DevicePresentationSpec v1 provider ([`8f70d004`](https://github.com/ShamanicArts/manifold/commit/8f70d0045b9f67b9a427b4737c7049c29b00adfb))
- **UP-P1:** add standalone GUI-free DevicePresentationSpec v1 contract and validator ([`990167b6`](https://github.com/ShamanicArts/manifold/commit/990167b6cad7fdc6f7205cde8ac67830ce03f34f))
- fx/spectral(UP24): fix Wavefolder oversampled bypass PDC alignment and verify units + impulse latency for wavefolder, smear, shimmer, multiband ([`2efc6700`](https://github.com/ShamanicArts/manifold/commit/2efc67003a69dc1916a505c20574380bc4bdb835))
- **UP23:** add bounded zero-allocation GrainSnapshot with full-buffer i/N coordinates ([`0787c318`](https://github.com/ShamanicArts/manifold/commit/0787c318ec78cdc190fdc2ea9f91bd2e2a8a98d1))
- **UP22:** enforce strict crop containment at +-24st, empty/reversed silence, stale-grain shrink safety, and try_install_shared_source ([`b088441e`](https://github.com/ShamanicArts/manifold/commit/b088441e80b6629b8afa49ea4ea0e98cb596a191))
- **UP21:** add opt-in GranulatorBehavior seeded reset, immediate first grain, and block-partition invariance ([`713ffe2b`](https://github.com/ShamanicArts/manifold/commit/713ffe2b734aafc85320492e01fde055e4d7fe9d))
- **UP20:** add SharedStereoSource and zero-ring source-only Granulator with off-thread retirement ([`47acdea4`](https://github.com/ShamanicArts/manifold/commit/47acdea4824112cbcfcb7a987f31335baa8c616b))
- **UP-F:** verify inactive-branch exclusion and mixed Panic fan-out route negotiation ([`a7cc0dd3`](https://github.com/ShamanicArts/manifold/commit/a7cc0dd3e79d7cf53e91bf59e26cfd6e96e96852))
- **UP-E:** enforce temporal delivery-window precedence over emission saturation ([`7ad5de10`](https://github.com/ShamanicArts/manifold/commit/7ad5de107a31a5c7791fbb699e64a00d62c5fa22))
- **UP10 follow-up:** reject expired delivery_window < current_window without consuming capacity ([`f453ee8f`](https://github.com/ShamanicArts/manifold/commit/f453ee8f77c5d13858063ee0ef6e4eac9ced7711))
- **UP10:** bounded long-horizon delivery windows, reclaim, and saturation telemetry ([`e027193c`](https://github.com/ShamanicArts/manifold/commit/e027193c5307a546217d3ebe1a410322d2ad1037))
- node+core(UP09,UP11): MIDI route capability propagation and separate per-note expression negotiation ([`eda6f255`](https://github.com/ShamanicArts/manifold/commit/eda6f255f2c3c368d5ad971ece4193240fec052c))
- **UP12:** PluckedString pre-level waveguide activity & per-sample idle/denormal invariance ([`df05d200`](https://github.com/ShamanicArts/manifold/commit/df05d2004a24c7254d8b892fe90aaefd197cd5f7))
- **UP08:** fail closed for external path consumers and custom CARGO_HOME VM identity ([`d55ec6ec`](https://github.com/ShamanicArts/manifold/commit/d55ec6ec1adaa8fd27f557e41f0e9498e90c2692))
- UP06 + UP05 follow-up: signed-occurrence/Panic capability negotiation, MainVoiceBank Panic fix, PluckedString full-output tail contract, !Sync migration docs ([`001d89e3`](https://github.com/ShamanicArts/manifold/commit/001d89e34c47aed77e7791e498e42e8c5b06e11b))
- UP03/UP04/UP05: PluckedString deterministic reset, full live transfer_state_from, 48/96kHz 8192-sample domain ([`4f2f3e49`](https://github.com/ShamanicArts/manifold/commit/4f2f3e49c637f3445b693874117f7bf6e02b4812))
- command-owned delivery reservation expiry/audit drain and fail-closed external VM identity ([`4f8265a1`](https://github.com/ShamanicArts/manifold/commit/4f8265a169a88f8a85df98a37ba2b46d181790a4))
- G2/G7: aggregate retirement reservation, delivery-window/generation replay fencing, build identity ([`333b0915`](https://github.com/ShamanicArts/manifold/commit/333b091523867d72c9fca110d59eb7116159ee56))
- Harden G2 claim-to-staged fence and G7 scope/budget/replay/ingress/catalog contracts ([`21c42ece`](https://github.com/ShamanicArts/manifold/commit/21c42ece7a8208ec48f9ccf3cb5944ec34586b37))
- synchronously reject unrepresentable/duplicate-live sequences and define exhaustion ([`135fc3b1`](https://github.com/ShamanicArts/manifold/commit/135fc3b14e6615b858d4e2cdc55bb6130944b16b))
- Harden ParameterTransactionRing SPSC ownership, receipt reservation, block-bound expiry, and atomic cancel ([`0bbbcba7`](https://github.com/ShamanicArts/manifold/commit/0bbbcba7f40892ad7a7d23e0a5632bcf40196e3f))
- core/node/native/plugin-host: DAW substrate prep (Send CustomNode, FOA PDC, aligner transfer, PDC budget, ParameterTransactionRing, atomic CLAP/VST3 metadata) ([`cae1dc8b`](https://github.com/ShamanicArts/manifold/commit/cae1dc8be6fff5485543340340e69ed5a6c603e9))
- Gate releases on full CI, parallelize crates.io waves, and add one-command release helper ([`350e59ab`](https://github.com/ShamanicArts/manifold/commit/350e59abcfd844377f705b92677bf62522a92f51))
- Unify AUv3 onto shared MacosEditor, harden host bridge, deduplicate plugin audio loops, and decouple JS/crate versioning (v0.2.32) ([`88869c3a`](https://github.com/ShamanicArts/manifold/commit/88869c3a9fd70b8275f13feaf26a9628b111311b))
- **v0.2.31:** unblock Rust 1.88+ pure-DSP exports, wire AUv3 host/UI/scripting parity, kill Node 22 JSON warning, and harden path/body bounds ([`a480ca6b`](https://github.com/ShamanicArts/manifold/commit/a480ca6b2b47b37413d66d9e6fa11c2065a85e9f))
- **v0.2.30:** fix Node 20/22 self-resolve loader, Windows CLI upgrade/PowerShell formats, standalone Linux webview export, and init scripts ([`8f44641d`](https://github.com/ShamanicArts/manifold/commit/8f44641d819b79b0f1df80209ba4ec066295213f))
- **v0.2.29:** fix AUv3 declared-I/O rendering and AUv2 CMake ObjC++ build ([`42a8afcc`](https://github.com/ShamanicArts/manifold/commit/42a8afcc066c2a224744948c53de353f23d71b9d))
- **v0.2.28:** fix manifold-audio full features, standalone AUv2/AUv3 export, cross-platform CI, and automated lockstep releases ([`dc39938b`](https://github.com/ShamanicArts/manifold/commit/dc39938bcd10654b7ca5d6a2ffdcb21ed632018e))
- **v0.2.27:** add manifold upgrade self-updater and plain npm JSR install docs ([`19b5675d`](https://github.com/ShamanicArts/manifold/commit/19b5675d5077698da83d0474d7138456557a3b58))
- **v0.2.26:** self-contained manifold CLI installer, zero-node_modules import fallback, and streamlined Quick Start ([`600813a6`](https://github.com/ShamanicArts/manifold/commit/600813a641b43436ef9ade38b03644ec3b47e653))
- **v0.2.25:** fix JSR preview /node_modules fallback, init package.json module merge, and replace stale .bin/manifold doc commands ([`613426eb`](https://github.com/ShamanicArts/manifold/commit/613426ebe7f17463696c91d0416c9e161e7e3c0c))
- **v0.2.24:** add JSR @module headers across all 49 entrypoints and JSDoc across 781 exported symbols ([`574fbe92`](https://github.com/ShamanicArts/manifold/commit/574fbe92489a1a64598bab7d44099985c49a34ac))
- **v0.2.23:** standalone crates.io CLAP/VST3 export, self-contained manifold-editor web UI, complete manifold-audio features, and unified lockstep distribution ([`37de0468`](https://github.com/ShamanicArts/manifold/commit/37de04689ff88fb09a784fa1c3be4382de3dfd5b))
- **packages:** unify manifold-ui-web into @shamanicarts/manifold/ui* (single JSR package v0.2.22) ([`448c800d`](https://github.com/ShamanicArts/manifold/commit/448c800d29bff5ff3a11859dbc5343b9f9040aa9))
- **jsr:** install nightly + rust-src for manifold-prepared.wasm build ([`6ef96b24`](https://github.com/ShamanicArts/manifold/commit/6ef96b243eae69940b19e7d99905879095b709fa))
- **v0.2.20:** rich-widget keyboard accessibility, symmetric macOS/Windows VST3 key forwarding, and quantized AccessKit values ([`9c033c39`](https://github.com/ShamanicArts/manifold/commit/9c033c393b62364dc7780a29aa98a81118fa3612))
- **v0.2.19:** native OS AccessKit screen-reader adapters, mobile continuous touch and focus traps, WSOLA pitchShifter, Fold ADAA2, Simd4 hot loops, and manifest hygiene ([`e341790f`](https://github.com/ShamanicArts/manifold/commit/e341790fd770e4b73e1dae39c81513f56855d582))
- **v0.2.18:** portable Simd4 Wasm/SSE hot paths, Mystran analogFilter saturation, ADAA2 wavefolder, true-stereo 4-IR convolver, phaseVocoder peak-locking & True-Envelope formantPreserve, pitchSyncMangler LP epoch tracking, and gapless CMOS Blind A/B bench server ([`c1061505`](https://github.com/ShamanicArts/manifold/commit/c1061505446b8a134c38d996be48429b829fcc31))
- **v0.2.17:** Round-3 & Round-4 DSP upgrades (shimmer FDN, foaReverb/foaBinaural SN3D, analogFilter ZDF, wavetableOsc/fmOperator/bowedString/pluckedString anti-aliasing & tuning, phaseVocoder & granulator, 2x default saturators + 8x OS, 2ms true-peak limiter default, and 6-family DSP bench) ([`b30cafab`](https://github.com/ShamanicArts/manifold/commit/b30cafab57e1f9838845d35762827a08de731b0d))
- **dsp:** add 6-family acoustic & psychoacoustic audit bench with standalone HTML report ([`34c09287`](https://github.com/ShamanicArts/manifold/commit/34c092874c7707499c51b91517dc8d9ed0167dad))
- **v0.2.16:** 8-way cvSelect, full Tier-2 DSP & Wasm warm-up, batched telemetry, studio canvas accessibility, and authoring guide ([`4c40d055`](https://github.com/ShamanicArts/manifold/commit/4c40d055c937cfb7bc8adb466826bc06fda18174))
- **v0.2.15:** major FX/spectral/synth Wasm DSP optimizations, silence/bypass sleep, and API parity fixes ([`ef990a35`](https://github.com/ShamanicArts/manifold/commit/ef990a35305713bf30ad374d17154463d6b27d25))
- v0.2.13: lock-free SAB meter/tap telemetry, default playback latencyHint, contrast-safe accentText/wellAccent ([`f6409ca7`](https://github.com/ShamanicArts/manifold/commit/f6409ca762e5b3a3e9e216d3d590e7d677965d5f))
- v0.2.12: use wellText/wellMuted on well-backed segmented, toggle, radio, and numberbox controls ([`96e4fc99`](https://github.com/ShamanicArts/manifold/commit/96e4fc99b324266ae4138f33e1ae5b0c68caeeb0))
- v0.2.11: 28 contrast-audited themes, expanded general theme tokens, surface-aware well/slider ink ([`dd0a1a17`](https://github.com/ShamanicArts/manifold/commit/dd0a1a176825b87f7174f2e618fa0786b6d3c2b6))
- **compressor:** expose live tunable attackMs and releaseMs parameters and update envelope coefficients on set_parameter ([`6aca937e`](https://github.com/ShamanicArts/manifold/commit/6aca937ea37e31598a6073ac16e953be85385f80))
- decay sampleSlicer release tail past slice end instead of pre-fading inside slice ([`554b472a`](https://github.com/ShamanicArts/manifold/commit/554b472ab9fd4032dfabb7fcadb80c9015af2fde))
- add 5 per-voice stretch modes (Akai, Beats, WSOLA, Texture, Tape) to sampleSlicer ([`4170a8a2`](https://github.com/ShamanicArts/manifold/commit/4170a8a26ca8c6946f45fcdee1b77fa0d765e18c))
- Expose generic captureWindow on BrowserDeviceHost for retrospectiveCapture ([`0835e25b`](https://github.com/ShamanicArts/manifold/commit/0835e25bee47df491eb6f8f7599438ba4e50c3b6))
- Expose generic exportResource and snapshotLoop on BrowserDeviceHost ([`c8b45005`](https://github.com/ShamanicArts/manifold/commit/c8b45005af3647da1ec0c161128f0d7079e72adc))
- add per-slice filter/envelope/stretch and through-zero scratch to sampleSlicer ([`f64e80a5`](https://github.com/ShamanicArts/manifold/commit/f64e80a56a47cefa0a5dc428b8eb31a23f684096))
- add sampleSlicer primitive with choke/live cues and fast control path ([`07512970`](https://github.com/ShamanicArts/manifold/commit/0751297018571ca36001ff40b507567924a9be87))
- **scripts:** front-load core SDK crates and add --no-verify to publish-crates.sh ([`984a161e`](https://github.com/ShamanicArts/manifold/commit/984a161edf89fcc16451f35d9f5a189d469134ce))
- **crates:** eliminate manifold-core prod unwraps, add manifold-audio umbrella crate, and prepare workspace for crates.io ([`0e4163ae`](https://github.com/ShamanicArts/manifold/commit/0e4163ae706a10bbd5d704a7e6f0251ad00bb9ec))
- bump workspace, packages, README, and SKILL to v0.2.0 ([`53fb1727`](https://github.com/ShamanicArts/manifold/commit/53fb17273977781b41cf2565064201efc8fa0895))
- add zero-alloc CustomNode::drain_midi_output across manifold-node-v1, core, and JS bridges ([`22c0af46`](https://github.com/ShamanicArts/manifold/commit/22c0af46b7d5a9abb65e7d053a1a2c7b42564c43))
- add SignalKind::Ambisonics 4-channel FOA (ACN/SN3D) typed wire across node, core, and JS bridges ([`c3789528`](https://github.com/ShamanicArts/manifold/commit/c3789528adb4af8e60904833208cb10af314e775))
- bump workspace, packages, README, and SKILL to v0.1.6 ([`9ac03fe9`](https://github.com/ShamanicArts/manifold/commit/9ac03fe99e19aa6c88fb9142a513ec60324102f6))
- **pack-fx:** split 2574-line pack.rs into 6 focused submodules ([`0382fa75`](https://github.com/ShamanicArts/manifold/commit/0382fa751cda92931991802c9992daaea1e908ba))
- native-gui+export: add zero-WebView Win32 HWND presenter and make WebView optional on macOS/Windows ([`078efd7f`](https://github.com/ShamanicArts/manifold/commit/078efd7f97864f630699ff7593697053ebf30983))
- native-gui+plugin-host: wire zero-WebView Cocoa NSView egui presenter into macOS CLAP and VST3 ([`451d7f46`](https://github.com/ShamanicArts/manifold/commit/451d7f4688c981b7f274418c9b69e0ff223941d2))
- move shared looper/partial wire types to manifold-node::protocol so all 7 packs in manifold-native are 100% optional ([`0c526ec7`](https://github.com/ShamanicArts/manifold/commit/0c526ec74da3bc311b77fe4c45cba20259e14ce4))
- clean remaining public-hygiene references and add manifold-auv3 to CI matrix ([`b51e4980`](https://github.com/ShamanicArts/manifold/commit/b51e4980a6bc55428457c47149bc72fe7be8afe2))
- bump packages and skill install URLs to v0.1.5 (with vectorscope clearance fix) ([`59fa9fb9`](https://github.com/ShamanicArts/manifold/commit/59fa9fb91358f3d007bba8d88bb5ded5bcae5208))
- auv3+native-gui: add MIT macOS AUv3 App Extension, zero-WebView NSView CGContext bridge, and auval-verified build script ([`5f3c6611`](https://github.com/ShamanicArts/manifold/commit/5f3c6611bd91b927340c4934a4bad8297b160f88))
- cli+skills: add init --rack, House theme init --web shell, multi-theme reference PNGs, and export --format auv2/auv3 ([`94e8990c`](https://github.com/ShamanicArts/manifold/commit/94e8990c42a4aeacf734f79b0bacd48b41af254b))
- collapse nested if in MidiArpeggiator transport sync for clippy ([`3e2f9dd3`](https://github.com/ShamanicArts/manifold/commit/3e2f9dd33ccf51226a286dcf08dba1433123aaab))
- ui+native-gui: bring zero-WebView egui plug-in editor to full 5-theme parity with manifold-ui-web ([`713a6d62`](https://github.com/ShamanicArts/manifold/commit/713a6d62b278328c2505f94dec5f45c754386683))
- pack-synth+wasm: add plucked-string waveguide & host-synced MSEG primitives, rebuild Wasm, and verify MPE+synth end-to-end ([`0604d4dc`](https://github.com/ShamanicArts/manifold/commit/0604d4dc4c86a711fa523100371dcb41dba1bb69))
- core+js: add full MPE Lower/Upper zone routing and per-voice pressure/slide lanes on VoiceAllocator and poly() ([`d34a6e8a`](https://github.com/ShamanicArts/manifold/commit/d34a6e8a3d57fa3b128b0cec8d1195ac017810a7))
- add host PPQ phase-lock to Lfo/Clock and host tempo-sync + swing to Clock/MidiArpeggiator ([`ec814021`](https://github.com/ShamanicArts/manifold/commit/ec814021d87b23c5b1fd2809aa19181d0699071b))
- bump packages and skill install URLs to v0.1.4 ([`a9837c8e`](https://github.com/ShamanicArts/manifold/commit/a9837c8e6b9ba2d5ac9bab65a3a207983207c75c))
- rack+ui-web: wire mountRack Patchbay to real module ports and rack.setPatches, fix workflow-widgets height lock ([`c8dacac2`](https://github.com/ShamanicArts/manifold/commit/c8dacac2509eca98c2df351c10f34093e73dcd10))
- fix undefined --mf-panel/--mf-well/--mf-font-* CSS tokens causing transparent preset drawer and add token parity test ([`6ff2455d`](https://github.com/ShamanicArts/manifold/commit/6ff2455d8f0095d73cb917c37713bc124d4c9a1c))
- ui-web+rack: fix Push cascade/pointercancel, Strip card & right-drag reorder, Strict swap, and Grid probe picker ([`eb0ce1a5`](https://github.com/ShamanicArts/manifold/commit/eb0ce1a5df2b8b1f83c7eb9a193aafd094531ac0))
- manifold+ui-web: add composable createRack, mountRack (Strip/Euro Grid), tests, and skill docs ([`18113f45`](https://github.com/ShamanicArts/manifold/commit/18113f45019fafbf4cb7a209117f29ff50028356))
- add reusable mountGridSurface Euro Grid with push and strict packing modes ([`7901778d`](https://github.com/ShamanicArts/manifold/commit/7901778d99125eb5e2aff63316aa041cf3e8a0fd))
- add createBindings(player) reactive bind/tap layer and widget onMount hooks ([`d380f9a5`](https://github.com/ShamanicArts/manifold/commit/d380f9a57b665e8323a61dcfe5327385ebaf592b))
- core+wasm: add zero-latency lock-free audioTap probe node, device.tap(), and player.readTap() ([`b5b0231d`](https://github.com/ShamanicArts/manifold/commit/b5b0231d7bbadf83854ea77646dcb0b0254a0649))
- ui-web+docs: export sampler, scope, and generative widget crates, add tests, and update skills ([`0f06f257`](https://github.com/ShamanicArts/manifold/commit/0f06f2573f3efdf42b1871450bcf954961da002a))
- add generative and rack widgets (harmonic drawbars, Euclidean rings, isomorphic lattice, chain rack) ([`75eba1e4`](https://github.com/ShamanicArts/manifold/commit/75eba1e43a0843bc4dad843cd3c19ab2a7c9d742))
- add precision inspection widgets (triggered oscilloscope, LUFS meter, Bode/RT60 plot) ([`7d15d572`](https://github.com/ShamanicArts/manifold/commit/7d15d57276ce6c262b4477fdd020ddbcf671c5be))
- add sampling crate widgets (sample slicer, keyzone map, drum rack) ([`cb5b7f9d`](https://github.com/ShamanicArts/manifold/commit/cb5b7f9d5fa4a238a69680e350efa60f3c4bc51c))
- Bump version to 0.1.3 ([`564af6ba`](https://github.com/ShamanicArts/manifold/commit/564af6bae579c1e7a86417e6ac91fdf25f2f3837))
- add piano roll, modular patchbay, preset bar, and standalone keyboard CSS ([`236a2d92`](https://github.com/ShamanicArts/manifold/commit/236a2d92f4022d811a4badf2eed1cfce46e59430))
- add mod matrix, modulation range rings, MSEG, 3D wavetable, and granular cloud widgets ([`d5ce6924`](https://github.com/ShamanicArts/manifold/commit/d5ce6924f5d9f600bbb4ca04b45ad0a08f166d70))
- add vertical console fader and 2D acoustic spatial panner widgets ([`84b7c8ea`](https://github.com/ShamanicArts/manifold/commit/84b7c8ea37693917ddc386f8cd2c0e1ec53b7f2b))
- add real-time metering and spectral analysis widgets (spectrum, vectorscope, dynamics history) ([`607d3e37`](https://github.com/ShamanicArts/manifold/commit/607d3e3768a5509369a959bee2d91579e2158938))
- Bump version to 0.1.2 ([`0f7def20`](https://github.com/ShamanicArts/manifold/commit/0f7def209a2c440a2b0b0ee9e42d652b3084b1e6))
- port radio, donut, tabs, DSP visualizers (adsr/eq/lfo/waveform/curve), and playable pad/step grids ([`cb8789b5`](https://github.com/ShamanicArts/manifold/commit/cb8789b5d65a0bf93e708a4852c76d321499560d))
- wire lock-free SAB ring for MIDI and eliminate per-note GraphWorkspace.fromProject() stall ([`51a89f0c`](https://github.com/ShamanicArts/manifold/commit/51a89f0c7ad4b150987b005f8208e51561fb9ea6))
- tests+ui-web: observe dropdown/panel resize and test all ported Manifold widgets + zero-acorn graph ([`3c91aa90`](https://github.com/ShamanicArts/manifold/commit/3c91aa90f70160e8238b3d0e18b8a035091288b5))
- add egui ports of toggle, segmented, numberbox, knob, xypad, meter, and button primitives ([`09f10c03`](https://github.com/ShamanicArts/manifold/commit/09f10c030fc775863a32d49c9f467304ae99b141))
- port original Manifold widget primitives (dropdown, toggle, segmented, numberbox, button, knob, xypad, meter) ([`ddb1338b`](https://github.com/ShamanicArts/manifold/commit/ddb1338b908e6690b7c12ac312ac8676ca9a5f5f))
- graph+ui-web: export WORKSPACE_TYPES from graph.js to stop ui-web pulling in acorn ([`e44949ba`](https://github.com/ShamanicArts/manifold/commit/e44949ba98200f256fe2d46b90a65f0116974952))
- Bump version to 0.1.1 and sync SKILL.md ([`733c565e`](https://github.com/ShamanicArts/manifold/commit/733c565e38d409981cf63c9c5552a88fe8624038))
- Preserve exact authored initial parameter values in encode_state ([`c92ba86e`](https://github.com/ShamanicArts/manifold/commit/c92ba86ebc149149e17289ec3eb8161d20fd084a))
- Enforce monotonic coalesced control sync directly in BrowserDeviceHost ([`db37991d`](https://github.com/ShamanicArts/manifold/commit/db37991d6ae360cd1f46e84d8f03738d93ab91d9))
- Eliminate per-tick graph reparsing and redundant forks on parameter hot path ([`77b976df`](https://github.com/ShamanicArts/manifold/commit/77b976dff59d4e425a6a6bb430efaafd8be7db0d))
- Overlay active drag gesture values over stale host state echoes in manifold-native-gui ([`9b835d40`](https://github.com/ShamanicArts/manifold/commit/9b835d4021027de145b67d2f4bf1ebb037f04cc9))
- Enforce ParameterGesture at mountProjectView, mountDeviceView, and presentationControls ([`74cb6faa`](https://github.com/ShamanicArts/manifold/commit/74cb6faa1e8dd5d5f5345080ec16579a634e9da9))
- Send raw Wasm bytes over prepared AudioWorklet load-modules port and hook onmessageerror ([`1945987c`](https://github.com/ShamanicArts/manifold/commit/1945987cf790611053eff1aa167f6483d670e935))
- Keep exported CLAP value_to_text and text_to_value round-trips in f64 ([`06d3d1a4`](https://github.com/ShamanicArts/manifold/commit/06d3d1a4315530019ac16fd66dccd72d181ace18))
- Rebuild SIMD128 Wasm runtimes (with manifold-synth.wasm), update Vite/CI, and sync SKILL.md ([`a9250c0c`](https://github.com/ShamanicArts/manifold/commit/a9250c0c83f42b1802bb233d34e59cddfb481756))
- Register Track B synth & FX primitives in catalog and add composable synth engines ([`4c368dde`](https://github.com/ShamanicArts/manifold/commit/4c368dded7c75d25825305dd6d65c56b0b1dd30e))
- Use f64 intermediates in HostParameter::to_normalized/from_normalized for exact binary state reproducibility ([`39effd62`](https://github.com/ShamanicArts/manifold/commit/39effd623cca7cd2675cd92132c98138eca51474))
- Rebuild Wasm SIMD128 runtimes, confined bundle, and sync SKILL.md for deepened space/time primitives ([`f7bf03fd`](https://github.com/ShamanicArts/manifold/commit/f7bf03fdc41e72e3d3c8e6a32aec4f058a9164e8))
- Wire upgraded space/time parameters, ModDelay Tape+Insert, and ER tapTable into catalog, engines, and tests ([`f828948b`](https://github.com/ShamanicArts/manifold/commit/f828948bb1ad2e08e9913573267abfc7111bf339))
- Snap smoothed controls on EarlyReflections and FdnTank reset for sample-accurate cold starts ([`45806d28`](https://github.com/ShamanicArts/manifold/commit/45806d28ad97d5cdada45de21e21a8033a025b36))
- Deepen FdnTank, Diffuser, EarlyReflections, and ModDelay with warp, tankDiffuse, drift, width, ducking, shape, custom tap tables, and ModDelay send/insert ([`08546719`](https://github.com/ShamanicArts/manifold/commit/08546719f2d7ce343c07cf1c0c002ceffd9e8796))
- Rebuild Wasm SIMD128 runtimes, confined bundle, and sync SKILL.md for space/time engines ([`bc474869`](https://github.com/ShamanicArts/manifold/commit/bc474869b4733f9b7997525ddb12df23f99a8a5c))
- Wire space/time primitives into port catalog, JS/TS definitions, scoped feedback buses, and device.feedbackLoop ([`cf6adf35`](https://github.com/ShamanicArts/manifold/commit/cf6adf35dfe05c135ace54ab98ceab04a08ea433))
- Write stateVersion on save, fix export --install platform paths, sync SKILL.md, and rebuild Wasm runtimes ([`ead48848`](https://github.com/ShamanicArts/manifold/commit/ead48848e1fc1f71a4a50735058b9e2c8b9f4b73))
- Regenerate confined-bundle.generated.js for Pass 2 package updates ([`7c848bc9`](https://github.com/ShamanicArts/manifold/commit/7c848bc9ee73210540ca3e48afb12ed4fced6585))
- Rebuild Wasm SIMD128 runtimes with PolyBLEP Oscillator, 16-voice de-click, and True-Peak Limiter ([`78e61641`](https://github.com/ShamanicArts/manifold/commit/78e61641a885e3fb0ec0a906fe195224bb832a8d))
- Gate native-gui behind optional feature, add stateVersion guard, and add export --install and fail-early checks ([`2458fd12`](https://github.com/ShamanicArts/manifold/commit/2458fd12ba69f36828b83ac14ff6957b45ff2398))
- Expose authored factory presets in NativeProject, VST3 IUnitInfo, CLAP preset-load, and native egui preset bar ([`ac014940`](https://github.com/ShamanicArts/manifold/commit/ac01494046cdea6855e4da5e1a37ff28f378fb5b))
- Use opt-level=3 for native release builds and add wasm-release profile with Wasm SIMD128 ([`7c38b443`](https://github.com/ShamanicArts/manifold/commit/7c38b443f50af98f6228b30f92099983299fa6fa))
- Accept and preserve optional presentation block in Rust ProjectPackage parser ([`8b19a885`](https://github.com/ShamanicArts/manifold/commit/8b19a885411a511e30dc6362e1f885e560c6def4))
- Restore exported packages without spawning PsychoScript worker when scripting feature is disabled ([`5fd8cb71`](https://github.com/ShamanicArts/manifold/commit/5fd8cb719692f589c8055e2167ff186d68791cef))
- Expose wave-shaper oversample and limiter lookaheadMs in catalog and JS Device DSL ([`45b10092`](https://github.com/ShamanicArts/manifold/commit/45b1009277a5a6347350cfc568fcd43546f72dc2))
- Rebuild Wasm runtimes with PolyBLEP VoiceSynth and lookahead Limiter ([`b612067d`](https://github.com/ShamanicArts/manifold/commit/b612067df6e45f351b0bf8488a73f417ec5dfb39))
- Gate PsychoScript runtime behind optional scripting feature and add export --scripting and --check ([`0cadf36d`](https://github.com/ShamanicArts/manifold/commit/0cadf36dd7517b9183c0f7bb88769d1667e0fd85))
- Implement non-destructive CLAP_EVENT_PARAM_MOD modulation and advertise CLAP_PARAM_IS_MODULATABLE ([`48ef2877`](https://github.com/ShamanicArts/manifold/commit/48ef2877fa69a972d51a82b8bf52b53a4ca4dc66))
- Implement VST3 IMidiMapping (CC, pitch bend, channel pressure) and full transport context requests ([`48ac75e8`](https://github.com/ShamanicArts/manifold/commit/48ac75e8ef425531be70223c5fcae4e0a82dfede))
- Expose multi-MIDI in/out, feedback-zone, stable export parameter slots and synced SKILL.md in JS/TS packages ([`948c43ea`](https://github.com/ShamanicArts/manifold/commit/948c43eab777d0f345c434de309ef8e3886e94c3))
- Wire CLAP/VST3 PDC, transport, multi-MIDI, MPE expressions, native egui editor, pack gating and AUv2 script ([`4655ffd8`](https://github.com/ShamanicArts/manifold/commit/4655ffd88e99c4c5c620d25f7dcce508e54d2467))
- Schedule timed controls and MIDI scores in headless renders ([`aceebebc`](https://github.com/ShamanicArts/manifold/commit/aceebebc010aeb80e90fa825ee3fdaee8b13b488))
- Carry authored Device WebViews through packaging and native CLAP and VST3 export ([`543b3d5e`](https://github.com/ShamanicArts/manifold/commit/543b3d5ef09d5cff543ee3b81ab932f4929dcd45))
- Route named browser inputs, load samples offline and save accepted device edits ([`7e84476c`](https://github.com/ShamanicArts/manifold/commit/7e84476c7fcb6ab46a793aa5c0ed5aa2bbf602e9))
- Run CI on Node 24 so PsychoScript can build Float16Array globals ([`3f2d430b`](https://github.com/ShamanicArts/manifold/commit/3f2d430b3d28d378c6265c73906269e11387f48f))
- Iterate partial slots when encoding temporal-frame resources ([`9ca3169a`](https://github.com/ShamanicArts/manifold/commit/9ca3169a424f49eaff727ac346529f0b2fc6a088))
- Iterate partial slots when packing and unpacking PartialSet blocks ([`c9511888`](https://github.com/ShamanicArts/manifold/commit/c951188829214314bd0b2231241a405ceb28047c))
- Rewrite chorus, phaser, and pitch-shifter index loops for needless_range_loop ([`f36f11da`](https://github.com/ShamanicArts/manifold/commit/f36f11da0a2b05986791a4a44c4c5cb9c66737f9))
- Complete manifold/tape-deck M-201 parity, expose generic BrowserGraphHost node RPCs, and modernize Device examples ([`5b9dbd90`](https://github.com/ShamanicArts/manifold/commit/5b9dbd902a74e1c50cd030a86a286e4a37306d75))
- Default extended-oscillator level to 0.4, suppress dead wired child controls, and warn on wire-overridden root controls ([`a00e21f6`](https://github.com/ShamanicArts/manifold/commit/a00e21f693b98b39fc94727f594056a60c5a7969))
- Remove rquickjs and quickjs_adapter, commit fully to pure-Rust PsychoScript, and add encodePcmBase64 browser/confined parity ([`2f00b39b`](https://github.com/ShamanicArts/manifold/commit/2f00b39b15da5251e1f191a44348fe99768f701d))
- Make PsychoScript the default controller engine, with sandbox limits, TS, bytecode reuse, PCM and resumable sessions ([`940f62fa`](https://github.com/ShamanicArts/manifold/commit/940f62fac333a4991dfe8d5a23ffb3cc98ffe3a8))
- Extract ScriptEngine port in manifold-project-js and add pure-Rust PsychoScript 0.9 adapter ([`321d9144`](https://github.com/ShamanicArts/manifold/commit/321d9144117ce67d491ccfae60d36c9d1c56eaba))
- Compose macro() with poly() controls, allow optional node IDs, add canonical parameter aliases, fuzzy diagnostics, and native .ts CLI support ([`7c09ec3a`](https://github.com/ShamanicArts/manifold/commit/7c09ec3afc33c7594bc13e21a77a43ad8daf3db8))
- Remove dead tape ABI and native-project, decouple pack parameters from core, and drive JS/Rust checks from NodeCapabilities ([`3bcaa189`](https://github.com/ShamanicArts/manifold/commit/3bcaa189947eb28d2fb9f7dad1e70542a7a13183))
- Rebuild Wasm runtimes and fix clippy lints in GUI crates ([`5b68dc31`](https://github.com/ShamanicArts/manifold/commit/5b68dc31621e961982ab49789e8ddbb35625793b))
- Format Rust workspace, fix clippy lints, upgrade CI, and document coding style ([`c8d9d6ef`](https://github.com/ShamanicArts/manifold/commit/c8d9d6ef5e06eb765056536923ab4affd2dfa5fd))
- Trim npm subpath exports, split JS monoliths, and format packages with Prettier ([`7681edde`](https://github.com/ShamanicArts/manifold/commit/7681edde467ac1d9480da612aa1322e8cff57861))
- Accept choice names and booleans in headless renderDevice and CLI --set/--compare ([`ab387e86`](https://github.com/ShamanicArts/manifold/commit/ab387e86bb3db10a7fbb1e5d8682dbde1146f4bf))
- Rebuild Wasm runtimes and sync docs/skills for unified Ports & Adapters architecture ([`c0024665`](https://github.com/ShamanicArts/manifold/commit/c0024665e94253afac800e641a1647d1a5a6229d))
- Unify all DSP packs onto CustomNode everywhere and remove pack dependencies from manifold-core ([`a10888c0`](https://github.com/ShamanicArts/manifold/commit/a10888c05ad085ce54348f0489a0535cb50f44b4))
- Regenerate catalog, author definitions, and Wasm runtimes for Wave A ([`acff169e`](https://github.com/ShamanicArts/manifold/commit/acff169e6c4c871bcdbcdfd5fed95ed1e79bf788))
- Unify public Device/UI scripting API, single worklet-processor, and package surface ([`19374349`](https://github.com/ShamanicArts/manifold/commit/193743499d6509061e187df985510ba33e49f75a))
- Remove legacyFilter, dead Linux editor surfaces, v1 Wasm shims, and move voice_bank into manifold-pack-main ([`e98a5660`](https://github.com/ShamanicArts/manifold/commit/e98a5660b153eba0c9b89477dccc5a02b9082743))
- Wave 4: Update docs and skill for modular Ports & Adapters pack architecture ([`3385d86a`](https://github.com/ShamanicArts/manifold/commit/3385d86a282150e117ef3ec97c34f140e1eb2c12))
- Wave 3: Detach sampler & looper packs, remove all 29 remaining bespoke sample/capture exports ([`00816ce1`](https://github.com/ShamanicArts/manifold/commit/00816ce1d7b3802a9dad63816d3d7b4b3768e6bb))
- Wave 2: Add SignalKind::Partials wire, detach spectral & main packs, remove 18 bespoke exports ([`25eb456c`](https://github.com/ShamanicArts/manifold/commit/25eb456cbd16b0754d34ea295bd18bd82d5274b2))
- Wave 1: Extend manifold-node-v1 port (export_resource + transfer_state_from), carve manifold-pack-analysis, rip legacy EffectSlot, rename ManifoldFX -> Manifold ([`a3053e92`](https://github.com/ShamanicArts/manifold/commit/a3053e92e2191e1b5e83e897f8f1ac427c43ea2a))
- Prepared mode loads manifold-node-v1 packs and user modules dynamically; add manifold packs CLI ([`787f99c4`](https://github.com/ShamanicArts/manifold/commit/787f99c415864f92d9f65f47ce48a5e576ea3e70))
- Carve tape, spectral, sampler and looper packs out of core; add typed resource/command port ([`4ffb8cec`](https://github.com/ShamanicArts/manifold/commit/4ffb8cec0f5fae6a41740b15f01bc4e96d6ad43a))
- Remove legacy hardcoded Standalone FX plug-in from CLAP and VST3 ([`cb9e24ee`](https://github.com/ShamanicArts/manifold/commit/cb9e24eef282d9f84b8afe656a2e30004527dd89))
- Modular dynamic Wasm architecture: manifold.wasm core, manifold-node SDK, manifold-pack-fx dynamic pack, and parse.rs boundary fix ([`3d463523`](https://github.com/ShamanicArts/manifold/commit/3d463523a96a1e90081c9c55aa2b7e745d11028f))
- Expose SVF drive parameter (default 0), resolve describe aliases, and rewrite custom-rust-nodes reference ([`6cb1e75b`](https://github.com/ShamanicArts/manifold/commit/6cb1e75b886cc5f5f2835021f17e14b19c9df6e7))
- Restore original slider.lua text scrim in compact-slider.js and document graph-routing enable/disable in SKILL.md ([`970b77f5`](https://github.com/ShamanicArts/manifold/commit/970b77f5d9a64b3e39f242c2af20bb206653552a))
- Support repeatable --compare in manifold CLI, default slider styles, preserve inspect order, and clarify SKILL.md ([`a847355d`](https://github.com/ShamanicArts/manifold/commit/a847355df96ac2901a699b837c11864b3bbaa95e))
- Make Manifold self-describing, validate Device control ranges clearly, fix slider CSS, and update SKILL.md ([`aff4f99e`](https://github.com/ShamanicArts/manifold/commit/aff4f99eb26859caa8992f1445ab1c6e61c94e00))
- Remove broken legacy prebuilt-bundle tests in CLAP, VST3, and QuickJS crates ([`03e1e9d1`](https://github.com/ShamanicArts/manifold/commit/03e1e9d1565cfb2d4b96c0d124320d5f1127ac9f))
- Remove legacy worker mode, Main/Rack example wrappers, dead scripts, and obsolete tests ([`1a689687`](https://github.com/ShamanicArts/manifold/commit/1a6896876e4b8118b401e660f037c11c968bcab2))
- Support declared Device I/O buses in AudioWorklet mode and update SKILL.md ([`8cf7badc`](https://github.com/ShamanicArts/manifold/commit/8cf7badc2bc691037d00da394ac43c467b4295a0))

### Documentation

- **native:** keep parameter_transactions module docs library-generic ([`8c0b7989`](https://github.com/ShamanicArts/manifold/commit/8c0b79891882c068c03c844be75f478f3e589ebc))
- move UI showcase section below Why Manifold and comparison table ([`3c71caa7`](https://github.com/ShamanicArts/manifold/commit/3c71caa74d81afc015c540bd9ef676fb361f3dd8))
- showcase Manifold house default sliders (Synth Slate) alongside Crate (Eurorack) and Mod (Daylight Lab) ([`18f323f0`](https://github.com/ShamanicArts/manifold/commit/18f323f0cd4fbe56c2cebc9fd30be015230fcc41))
- add 3-theme Manifold UI showcase grid (Crate, Mod & WT, Flow) to README ([`a4a780f5`](https://github.com/ShamanicArts/manifold/commit/a4a780f5079c86595fc3b89760339c3810ebd87e))
- remove eurorack screenshot from README ([`332456fc`](https://github.com/ShamanicArts/manifold/commit/332456fc955ea4a0c6985c7eaa85f45b80c72898))
- remove stale top screenshot from README and caption example UI lower down ([`9f102392`](https://github.com/ShamanicArts/manifold/commit/9f102392ef743b04433c5ee7ff4a0e21caa10c93))
- move Quick Start and install paths to the top of README ([`b5daed8b`](https://github.com/ShamanicArts/manifold/commit/b5daed8b73d26529b8ce612aabc24fa3dfed0101))
- make JSR + crates.io primary install paths across README, authoring guide, package READMEs, SKILL.md, and AGENTS.md ([`637bcbc8`](https://github.com/ShamanicArts/manifold/commit/637bcbc84da0cf7af3bf84e17c321b0100daced2))
- fix Cargo/crates.io & GitHub-tarball install docs, remove npmjs/npx lies, add manifold-ui README ([`0554f80e`](https://github.com/ShamanicArts/manifold/commit/0554f80ef35a445de9d345cc21b6cca7046ad4a3))
- add human-focused plug-in authoring guide ([`baa115e0`](https://github.com/ShamanicArts/manifold/commit/baa115e042df61651268a68dd5bbbc33f5371620))
- docs+cargo: refresh root/package READMEs for v0.1.5 and sync Cargo workspace versions ([`a48cf009`](https://github.com/ShamanicArts/manifold/commit/a48cf0095d33975fd24e4e6ce905f767614152f5))
- document metering, mixing, modulation, and workflow UI widgets in SKILL.md and browser-ui.md ([`795bf326`](https://github.com/ShamanicArts/manifold/commit/795bf32662f02e42ee37bc0a49329900a3353825))
- docs+tests: surface full theme, widget, DSP visualizer, and diegetic UI kit in skills and tests ([`d9ba9f22`](https://github.com/ShamanicArts/manifold/commit/d9ba9f22e0ec3666febf86f32a1f4504c5a0887f))
- docs+cli: point skills, init --web, and preview to real Manifold House UI widgets ([`d4d93103`](https://github.com/ShamanicArts/manifold/commit/d4d931032a939250c80a67929f1e860e023f2247))

**Full Changelog:** [`v0.2.50...v0.2.51`](https://github.com/ShamanicArts/manifold/compare/v0.2.50...v0.2.51)

## [v0.2.50] - 2026-12-25

> JS/JSR: `0.2.50` · Rust crates: `0.2.50` (lockstep Rust crates + JSR)

### Added

- **ui:** add themed openContextMenu and attachContextMenu primitives + knob/fader hooks (PC-016) ([`206c652b`](https://github.com/ShamanicArts/manifold/commit/206c652b241b2475fbb27b6dc1f002e166593493))

### Performance

- **synth:** optimize WavetableOsc with 2x OS for smooth warps, hoisted frame/mip/phase math, and linear 1024-pt mip lookup (PC-015) ([`db354347`](https://github.com/ShamanicArts/manifold/commit/db35434702a153d2730f34b2a6d5da78c485d4f7))

### Fixed

- **synth:** move ModMatrix config and opaque-state helpers to pack.rs so Blood lowering stays green ([`b04a27b0`](https://github.com/ShamanicArts/manifold/commit/b04a27b0a30f35ce2f18014612ce8492bfa9597e))
- **core, synth:** fix idle_sleep CV-only ADSR & CV-modulated branches (PC-013) and WavetableOsc Flip DC rectification (PC-014) ([`594b7ed9`](https://github.com/ShamanicArts/manifold/commit/594b7ed9a220c05771914bf18533062ec143d71a))
- **sdk, synth, ui:** resolve SERUM-M paper cuts (preview UI map, keyboard MIDI velocity, limiter bool config, ModMatrix OPAQUE_STATE, poly CV inputs/broadcast, describe meters, ui-perception tabs) ([`84901715`](https://github.com/ShamanicArts/manifold/commit/84901715addc06c242adcd3721ce095d7cdbb648))

**Full Changelog:** [`v0.2.49...v0.2.50`](https://github.com/ShamanicArts/manifold/compare/v0.2.49...v0.2.50)
