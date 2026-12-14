# @shamanicarts/manifold-ui-web

MIT-licensed, zero-dependency browser UI kit for Manifold audio devices — live Device faces for a started player (`mountDeviceView`) or a live project (`mountProjectView`), two-tone canvas sliders (`mountCompactSlider`), playable keyboards (`mountKeyboard`), and positioned control panels (`mountControlPanel`).

Presentation reads the Manifold project model and dispatches edits back through the same named endpoints used by scripts and host automation. It never runs on the audio thread.

Full documentation and Rust/WASM engine live at [github.com/ShamanicArts/manifold](https://github.com/ShamanicArts/manifold).

## Main Entrypoints

| Import | Purpose |
| --- | --- |
| `@shamanicarts/manifold-ui-web` | `mountDeviceView`, `mountProjectView`, `mountCompactSlider`, `mountControlPanel` |
| `@shamanicarts/manifold-ui-web/project-view` | `mountDeviceView(el, device, player)` — a started device's live face with no `LiveProjectRuntime`; `mountProjectView(el, runtime, { request })` — renders the full grouped control surface, live readouts, reactive curves, filter responses, and keyboard declared by `device.present(...)` |
| `@shamanicarts/manifold-ui-web/project-view.css` | Base styles for `mountProjectView` |
| `@shamanicarts/manifold-ui-web/slider` | `mountCompactSlider(el, options)` — high-DPI filled canvas slider with Shift fine-drag, keyboard arrows, log scaling, and double-click reset (call `.paint()` after mount/resize) |
| `@shamanicarts/manifold-ui-web/control-panel` | `mountControlPanel(el, api, options)` — positioned control panel bound to a Manifold custom view API |
| `@shamanicarts/manifold-ui-web/custom-view` | Host adapter for custom HTML/Canvas/Three.js instrument faces |
| `@shamanicarts/manifold-ui-web/composition-view` | Multi-device composition view renderer |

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
