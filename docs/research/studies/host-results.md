# Linux VST3 render matrix · 34 plug-ins, 102 rate runs

34 plug-ins ran through the VST3 processing API at 44.1, 48 and 96 kHz. At 48 kHz, all 279 edited controls and the parameter sets from 88 factory selections reloaded within 0.002 normalized units. The waveform checks compare the first second of default playback. The selected program index and ongoing DSP history were outside the recall check. The largest default-state reload difference across all rates was 2.831e-07 on Cirrus. The largest difference between fixed 128-frame and uneven callbacks was 0.004656 on Belfry.

Peak and RMS are linear amplitudes from the normal 48 kHz render. The two difference columns report maximum absolute differences across all three rates. The last column does not impose a pass threshold. Changes to timing, parameter initialization or DSP history can yield measurable waveform differences. A successful control readback establishes persistence. Some controls require special stimuli, prescribed key combinations or later events to affect a render.

The host uses the real-time process entry point with offline scheduling in separate Linux x86-64 processes. The instrument, effect, MIDI, transport and pressure tests vary by device, as described in each batch. These observations leave editor behaviour, audio deadlines, other platforms and DAW-specific compatibility untested.

| Device | Controls | Programs | Peak | RMS | Default reload Δ | Callback Δ |
|---|---:|---:|---:|---:|---:|---:|
| Arcflash | 6 | 3 | 0.11111 | 0.00768 | 0 | 0.0005406 |
| Belfry | 8 | 2 | 0.17435 | 0.00864 | 1.158e-08 | 0.004656 |
| Bridle | 8 | 2 | 0.11683 | 0.01779 | 1.863e-09 | 3.681e-06 |
| Calamus | 8 | 3 | 0.03869 | 0.00962 | 0 | 8.968e-08 |
| Causeway | 8 | 2 | 0.21080 | 0.00397 | 2.547e-10 | 0.001606 |
| Cirrus | 8 | 3 | 0.43170 | 0.04681 | 2.831e-07 | 0.0006873 |
| Dovetail | 8 | 3 | 0.56195 | 0.02369 | 3.027e-09 | 6.879e-05 |
| Driftwood | 10 | 3 | 0.29251 | 0.06217 | 0 | 1.49e-08 |
| Escapement | 8 | 2 | 0.18928 | 0.01044 | 0 | 8.712e-05 |
| Filament | 8 | 2 | 0.09295 | 0.01635 | 0 | 0 |
| Flywheel | 8 | 2 | 0.42507 | 0.04896 | 4.715e-09 | 0.0003392 |
| Fossil | 8 | 3 | 0.45087 | 0.02578 | 3.737e-08 | 0.003851 |
| Hidebound | 6 | 2 | 0.67322 | 0.02076 | 1.026e-09 | 6.819e-05 |
| Keel | 8 | 4 | 0.41913 | 0.07058 | 0 | 8.135e-08 |
| Kiln | 8 | 3 | 0.09890 | 0.01519 | 0 | 7.022e-06 |
| Lacuna | 14 | 3 | 0.17351 | 0.02137 | 8.009e-08 | 0.0006591 |
| Lilt | 8 | 3 | 0.21344 | 0.02810 | 6.519e-09 | 6.027e-05 |
| Palisade | 8 | 2 | 0.18339 | 0.02017 | 4.686e-09 | 0.0001647 |
| Parallax | 8 | 4 | 0.14419 | 0.01386 | 9.662e-09 | 0.0001242 |
| Prism | 8 | 3 | 0.37199 | 0.01711 | 8.964e-09 | 0.002754 |
| Quill | 8 | 2 | 0.20923 | 0.02528 | 3.958e-09 | 6.559e-05 |
| Reedglass | 9 | 3 | 0.09232 | 0.00816 | 0 | 0 |
| Relay | 8 | 3 | 0.76785 | 0.05685 | 1.956e-08 | 0.0004199 |
| Rookery | 8 | 2 | 0.17579 | 0.00524 | 0 | 0.004179 |
| Soundboard | 8 | 2 | 0.47829 | 0.06744 | 2.27e-09 | 6.888e-05 |
| Spindle | 8 | 2 | 0.34758 | 0.02142 | 4.147e-09 | 0.0001143 |
| Starling | 8 | 2 | 0.66160 | 0.03888 | 0 | 1.788e-06 |
| Syrinx | 12 | 3 | 0.40500 | 0.03313 | 6.077e-08 | 0.001406 |
| Ternion | 5 | 3 | 0.16154 | 0.02478 | 1.583e-08 | 9.339e-05 |
| Tessera | 8 | 3 | 0.23892 | 0.01593 | 2.314e-09 | 0.000124 |
| Turnstile | 9 | 3 | 0.12460 | 0.02268 | 0 | 2.692e-05 |
| Umbra | 8 | 2 | 0.14144 | 0.01656 | 1.7e-08 | 5.64e-06 |
| Undertow | 8 | 2 | 0.33983 | 0.04135 | 4.494e-08 | 0.0004696 |
| Weft | 8 | 2 | 0.33652 | 0.03757 | 2.719e-07 | 0.0005797 |
