# Editable amplitude landmarks

Use `analyzeLandmarks` from `@shamanicarts/manifold/analysis` on decoded, planar PCM outside the callback. Give it a source ID and revision. Keep the returned edits with the project. A slice edit moves a cut from originalFrame to frame. Reject hides a nearby detection, and downbeat records a timing anchor independently of slicing. Use a fresh ID per edit and replace an edit by ID before calling the function again. Mismatched source revisions fail explicitly.

The detector finds a peak increase in a short window across physical channels. Score is dB above a decaying baseline with a floor. The selected frame is the first significant sample in that window on the strongest channel. This detects impulses even on opposite-polarity channels. It will miss timbre-only changes at a steady level. The downbeats are manual anchors, not a tempo estimate.

Pass the result through `slicerCuts` for `host.sendCommand(slicer, 10, cuts)` after the PCM is prepared. The result starts at zero and ends at one. More than 32 slices or cuts indistinguishable at the sampler's floating-point resolution produce an error. The raw candidates and the stored edits remain intact.
