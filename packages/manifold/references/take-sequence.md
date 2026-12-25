# Choosing a linked take

Use `manifold_pack_sampler::take_sequence::TakeSequence` once per sequence group. Resolve key, velocity, articulation and available assets first. Reserve a voice and call `strike` once. Each of the eight mask bits represents an eligible performance. Fan the returned index out to every microphone and layer, retaining its release asset with the note. Preserve any intentional offsets between the recorded channels.

For example, mask `0b101` alternates takes 0 and 2. Separate keys and articulations have independent cursors. An unmatched strike consumes nothing. Stealing or releasing an existing voice leaves the cursors alone. Save the 257 snapshot bytes with your live state. Validate the snapshot with `restore` and save any held notes and asset references separately. Reset starts each domain at its first eligible take.

This is a Rust sampler utility. It does not decode PCM or allocate voices.
