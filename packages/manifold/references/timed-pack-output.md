# Timed pack output

When a pack creates notes within a callback, implement `drain_midi_output_timed` in Rust. Return sorted output port, span-relative sample offset and event triples. Test the same absolute event frame across several callback widths. The first nonzero sample of an oscillator can follow its note by one sample.

To preserve these offsets in a browser, deploy the matched core, JS bridge and rebuilt pack. A legacy pack can still render with the new bridge but cannot communicate event offsets. An untimed producer will still fire at the beginning of the block. The adapter cannot reconstruct a timestamp the source did not supply.
