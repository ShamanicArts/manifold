# Third-Party Notices

Manifold itself is licensed under the MIT License (see [`LICENSE`](LICENSE)).
This file summarizes third-party dependencies in the Manifold workspace whose
licenses require attribution or notice preservation, or that carry font,
Unicode, or weak-copyleft terms. The authoritative dependency graph is
[`Cargo.lock`](Cargo.lock) for Rust crates and
[`packages/manifold/package.json`](packages/manifold/package.json) /
[`web/package.json`](web/package.json) for JavaScript packages.

## License boundary

Manifold's dependency graph is MIT-clean: it contains no GPL, LGPL, or AGPL
dependencies. All bundled Rust crates and JavaScript packages are permissive
(MIT, Apache-2.0, BSD, Zlib, ISC, Unicode-3.0, OFL-1.1, or Ubuntu Font
License 1.0), with the single MPL-2.0 runtime dependency noted below.

## Font and Unicode notices

### `epaint_default_fonts` 0.36.2 (crate)

Declared crate license: `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`.

Used by `epaint` / `egui` for the optional `manifold-ui` editor shell. The
crate embeds these font files and ships their notices alongside them:

- **Ubuntu Light** — Ubuntu Font License 1.0 (Ubuntu Font Licence v1.0).
- **Noto Emoji** — SIL Open Font License 1.1.
- **Hack** — MIT License (`Copyright (c) 2018 Source Foundry Authors`),
  derived from DejaVu (public domain) and Bitstream Vera
  (`Copyright (c) 2003 Bitstream, Inc.`, Bitstream Vera License with Reserved
  Font Names "Bitstream" and "Vera").
- **emoji-icon-font** — MIT License (`Copyright (c) 2014 John Slegers`).

The full license texts are distributed inside the `epaint_default_fonts` crate
under `fonts/UFL.txt`, `fonts/OFL.txt`, `fonts/Hack-Regular.txt`, and
`fonts/emoji-icon-font-mit-license.txt`.

### Unicode-3.0 crates

The following crates present in `Cargo.lock` are licensed under the
Unicode License v3 (`Unicode-3.0`), a copy of which is included in each
crate's `LICENSE` file:

- `icu_collections` 2.4.0
- `icu_locale_core` 2.4.0
- `icu_locale_fallback` 2.4.0
- `icu_locale_fallback_data` 2.4.0
- `icu_normalizer` 2.4.0
- `icu_normalizer_data` 2.4.0
- `icu_properties` 2.4.0
- `icu_properties_data` 2.4.0
- `icu_provider` 2.4.0
- `icu_segmenter` 2.4.0
- `icu_segmenter_data` 2.4.0
- `litemap` 0.8.3
- `potential_utf` 0.1.6
- `tinystr` 0.8.5
- `writeable` 0.6.4
- `yoke` 0.8.4
- `yoke-derive` 0.8.4
- `zerofrom` 0.1.8
- `zerofrom-derive` 0.1.8
- `zerotrie` 0.2.5
- `zerovec` 0.11.9
- `zerovec-derive` 0.11.7

The following crates are dual/multi-licensed with `(MIT OR Apache-2.0) AND
Unicode-3.0`:

- `unicode-id-start` 1.5.0
- `unicode-ident` 1.0.26
- `unicode-normalization` 0.1.26

Additional Unicode-related crates in `Cargo.lock`:

- `unicode-general-category` 1.1.0 — Apache-2.0.
- `unicode-segmentation` 1.13.3 — MIT OR Apache-2.0.
- `unicode-width` 0.2.2 — MIT OR Apache-2.0.
- `tinyvec` 1.13.3 — Zlib OR Apache-2.0 OR MIT.

## Weak-copyleft dependency

- **`option-ext` 0.2.0** — Mozilla Public License 2.0 (MPL-2.0). Present in
  `Cargo.lock` as a transitive dependency of `dirs-sys` (native GUI/config
  directory resolution). MPL-2.0 is file-level copyleft; Manifold does not
  modify `option-ext`, and source for the crate is available from crates.io
  under its MPL-2.0 terms.

No `webpki-roots` crate is present in `Cargo.lock`.

## Dual-licensed crates (compatibility notes)

- `self_cell` 1.3.0 — `Apache-2.0 OR GPL-2.0-only`; consumed under Apache-2.0.
- `if-addrs` 0.15.0 — `MIT OR BSD-3-Clause`.
- `zerocopy` 0.8.59 — `BSD-2-Clause OR Apache-2.0 OR MIT`.
- `bytemuck` 1.25.2, `bytemuck_derive` 1.12.1 — `Zlib OR Apache-2.0 OR MIT`.
- `foldhash` 0.2.0 — Zlib.
- `byteorder` 1.5.0, `memchr` 2.8.3 — Unlicense OR MIT.

All other crates in `Cargo.lock` are licensed under MIT, Apache-2.0, or
`MIT OR Apache-2.0` as recorded in their crate metadata; full texts are
available from each upstream crate and `crates.io`.

## JavaScript packages

- **`acorn` 8.15.0** — MIT License. Listed in
  `packages/manifold/package.json` dependencies and bundled into the
  `@shamanicarts/manifold` release tarball for JavaScript parsing. Copyright
  (c) 2012-2025 Acorn contributors; full license text is shipped in
  `node_modules/acorn/LICENSE`.

The `web/` workbench also consumes the following font packages under the SIL
Open Font License 1.1:

- `@fontsource/ibm-plex-mono` 5.3.0 (IBM Plex Mono)
- `@fontsource-variable/ibm-plex-sans` 5.3.0 (IBM Plex Sans)
- `@fontsource-variable/space-grotesk` 5.3.0 (Space Grotesk)

Other `web/` dependencies (for example CodeMirror, `three`, Vite, TypeScript,
and `psychoscript`) are used under their respective MIT, Apache-2.0, BSD, or
ISC licenses.

## Optional YDSP live-JIT pack (`manifold-ydsp` / prebuilt shells / `manifold-ydsp.wasm`)

No YUP source code is vendored in the `ShamanicArts/manifold` Git repository.
When the opt-in `manifold-ydsp` live-JIT pack (`--features native-jit` /
`--features pack-ydsp`, official prebuilt CLAP/VST3 shells, or
`manifold-ydsp.wasm`) is built from `kunitoki/yup`
(`https://github.com/kunitoki/yup`, pinned commit
`9397caf2e231b005dd5a1fa79bd426a089fd0f03`), the resulting binaries link the
following permissive third-party components whose notices are reproduced below:

### YUP (`yup_core`, `yup_simd`, `yup_audio_basics`, `yup_audio_mpe`, `yup_yaml`, `yup_dsp`, `yup_dsp_jit`) — ISC License

```text
ISC License

YUP - Copyright (c) 2024-2026 kunitoki@gmail.com

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is
hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE
INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE
FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

### xsimd (`thirdparty/xsimd`, 14.2.0) — BSD-3-Clause License

```text
Copyright (c) 2016, Johan Mabille, Sylvain Corlay, Wolf Vollprecht and Martin Renou
Copyright (c) 2016, QuantStack
Copyright (c) 2018, Serge Guelton
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the copyright holder nor the names of its
  contributors may be used to endorse or promote products derived from
  this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### AsmJit (`thirdparty/asmjit_library`) — Zlib License

```text
Copyright (c) 2008-2025 Petr Kobalicek

This software is provided 'as-is', without any express or implied
warranty. In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not
   claim that you wrote the original software. If you use this software
   in a product, an acknowledgment in the product documentation would be
   appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.
```

### zlib (`thirdparty/zlib`) — Zlib License

```text
Copyright (C) 1995-2026 Jean-loup Gailly and Mark Adler

This software is provided 'as-is', without any express or implied
warranty. In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not
   claim that you wrote the original software. If you use this software
   in a product, an acknowledgment in the product documentation would be
   appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.
```

### SLEEF (`thirdparty/sleef_library`) — Boost Software License 1.0 (BSL-1.0)

```text
Boost Software License - Version 1.0 - August 17th, 2003

Permission is hereby granted, free of charge, to any person or organization
obtaining a copy of the software and accompanying documentation covered by
this license (the "Software") to use, reproduce, display, distribute,
execute, and transmit the Software, and to prepare derivative works of the
Software, and to permit third-parties to whom the Software is furnished to
do so, all subject to the following:

The copyright notices in the Software and this entire statement, including
the above license grant, this restriction and the following disclaimer,
must be included in all copies of the Software, in whole or in part, and
all derivative works of the Software, unless such copies or derivative
works are solely in the form of machine-executable object code generated by
a source language processor.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE, TITLE AND NON-INFRINGEMENT. IN NO EVENT
SHALL THE COPYRIGHT HOLDERS OR ANYONE DISTRIBUTING THE SOFTWARE BE LIABLE
FOR ANY DAMAGES OR OTHER LIABILITY, WHETHER IN CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS
SOFTWARE.
```
