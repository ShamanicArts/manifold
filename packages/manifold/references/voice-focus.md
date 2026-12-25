# Note focus and polyphonic modulation

Inside a named `synth.poly('voices', 4, ...)` declare an allocator-owned voice
source and expose a parameter on each voice.

```js
v.modSource('hit', v.inputs.velocity, { reduction: 'newest' });
v.control('cutoff', filter.parameters.cutoffHz);
```

After connecting the voice bank, route the same source locally and globally.

```js
synth.control('cutoff', voices.controls.cutoff);
synth.modRoute('voices/hit', 'cutoff', { amount: 0.25, scale: 'log' });
synth.modRoute('voices/hit', chorus.parameters.depth, { amount: 0.35 });
```

Each filter follows its own voice. The chorus follows the most recently
triggered active voice, even when its current value is zero. This selection
travels with the existing 32-sample CV latch. Sustained notes remain active.
A voice wired with `v.level(...)` can remain active through its release tail.
If all voices are inactive the summary returns zero. The original `last`
reduction still scans for the highest-index nonzero lane.

Use up to 16 lanes from one allocator. Direct allocator outputs and processors
whose inputs establish one unambiguous voice owner are eligible. Independent
free-running sources and shared buses do not have an onset history.

## Browser display

```js
const snapshot = await player.exportVoiceTelemetry('voices/allocator');
const pinned = snapshot?.focus({ note: 64, channel: 0 });
const range = snapshot?.targetRange('cutoff');
const values = snapshot?.targetVoices('/cutoff');

const next = await player.exportVoiceTelemetry('voices/allocator');
const display = pinned ? next?.targetEffective('cutoff', pinned) : null;
```

`voices` lists active lanes newest first. `focus()` selects the newest.
`focus({noteId: 101})` selects a host occurrence ID when the input provides
one. Reuse a returned focus object to pin a specific onset. Once a lane is
reassigned, reset or retired, a fresh snapshot returns `null` for that token.
A new Device also invalidates previous tokens. Remove stale indicators.

The allocator snapshot contains applied modulation targets matched by
ownership and onset generation. A target may be absent until its first
control update. Each range contains a count and independent left/right
minima and maxima. The older `exportModTelemetry()` lookup retains its
first-target behavior. These are display APIs. The DSP reduction runs without
polling, including in native plug-ins.
