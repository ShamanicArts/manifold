# @shamanicarts/manifold-ui-web

MIT-licensed, zero-dependency browser UI kit for Manifold audio devices — live Device faces (`mountDeviceView`, `mountProjectView`) and authentic browser ports of Manifold's studio widget primitives (`mountCompactSlider`, `mountDropdown`, `mountToggle`, `mountSegmented`, `mountNumberBox`, `mountButton`, `mountKnob`, `mountXYPad`, `mountMeter`, `mountSettingsPanel`, `mountKeyboard`, `mountControlPanel`).

Presentation reads the Manifold project model and dispatches edits back through the same named endpoints used by scripts and host automation. It never runs on the audio thread.

Full documentation and Rust/WASM engine live at [github.com/ShamanicArts/manifold](https://github.com/ShamanicArts/manifold).

## Main Entrypoints

| Import | Purpose |
| --- | --- |
| `@shamanicarts/manifold-ui-web` | Full zero-dependency House UI kit: `applyTheme`, `listThemes`, `mountDeviceView`, `mountProjectView`, `mountRack`, `mountGridSurface`, `createBindings`, `audioTap`, `mountCompactSlider`, `mountDropdown`, `mountToggle`, `mountSegmented`, `mountNumberBox`, `mountButton`, `mountKnob`, `mountXYPad`, `mountMeter`, `mountOscilloscope`, `mountSpectrum`, `mountVectorscope`, `mountKeyboard`, and all DSP/analysis/mixing/synth/workflow/sampler/scope/generative widget crates |
| `@shamanicarts/manifold-ui-web/theme` | 5 House themes (`manifold-slate`, `studio-charcoal`, `eurorack`, `daylight-lab`, `phosphor`), `applyTheme`, `listThemes`, custom theme tokens |
| `@shamanicarts/manifold-ui-web/bind` | `createBindings(player)` + `audioTap` — zero-snapback bidirectional control & live audio binding |
| `@shamanicarts/manifold-ui-web/rack` | `mountRack` — Strip, Euro Grid, and live Patchbay rack host |
| `@shamanicarts/manifold-ui-web/grid` | `mountGridSurface` — draggable/resizable modular grid surface (`free`, `push`, `strict`) |
| `@shamanicarts/manifold-ui-web/widgets` | Standalone zero-dependency core widget primitives (never imports `acorn` or `@shamanicarts/manifold`) |
| `@shamanicarts/manifold-ui-web/manifold-ui.css` | 5-theme Manifold House stylesheet (`[data-theme="..."]` CSS tokens, studio surfaces, cards, typography) |
| `@shamanicarts/manifold-ui-web/project-view` | `mountDeviceView(el, device, player)` — a started device's live face with no `LiveProjectRuntime`; `mountProjectView(el, runtime, { request })` — renders the full grouped control surface, live readouts, reactive curves, filter responses, and keyboard declared by `device.present(...)` |
| `@shamanicarts/manifold-ui-web/project-view.css` | Base styles for `mountProjectView` and `mountDeviceView` (imports `manifold-ui.css`) |
| `@shamanicarts/manifold-ui-web/slider` | `mountCompactSlider(el, options)` — high-DPI filled canvas slider ported from `slider.lua` with Shift fine-drag, keyboard arrows, log scaling, and double-click reset |
| `@shamanicarts/manifold-ui-web/dropdown` | `mountDropdown(el, options)` — canvas dropdown with floating listbox ported from `dropdown.lua` |
| `@shamanicarts/manifold-ui-web/control-panel` | `mountControlPanel(el, api, options)` — positioned control panel bound to a Manifold custom view API |
| `@shamanicarts/manifold-ui-web/chord-pads` | `mountChordPads`, `mountPerformanceDeck`, `buildScaleChordPads` — scale-aware color-coded chord pad grid & switchable Keyboard ↔ Chord Pads performance deck |
| `@shamanicarts/manifold-ui-web/custom-view` | Host adapter for custom HTML/Canvas/Three.js instrument faces |

## Example: Mount a Started Device's Face

```js
import '@shamanicarts/manifold-ui-web/project-view.css';
import { startInstrument } from '@shamanicarts/manifold/browser';
import { mountDeviceView } from '@shamanicarts/manifold-ui-web';

button.onclick = async () => {
  const player = await startInstrument(synth);
  // synth.present(ui, live) if declared, otherwise its controls by group, plus the keyboard.
  const view = mountDeviceView(containerEl, synth, player);
  // Later: view.dispose(); await player.close();
};
```

`mountProjectView(containerEl, liveProjectRuntime)` renders the same face for a `LiveProjectRuntime`; call `.destroy()` to unmount.

## Example: Authored Control Panel

```js
import { mountControlPanel } from '@shamanicarts/manifold-ui-web/control-panel';

export default function createView() {
  return {
    mount(element, api) {
      const controls = mountControlPanel(element, api, {
        accent: '#7aa2f7',
        background: '#1f2335',
        text: '#c0caf5',
        height: 44,
        scales: { '/synth/pitch': 'log', '/synth/cutoff': 'log' },
        formatters: { '/synth/pitch': (v) => `${Math.round(v)} Hz` },
      });
      return { dispose: () => controls.dispose() };
    },
  };
}
```

## License

MIT — see [LICENSE](LICENSE).
