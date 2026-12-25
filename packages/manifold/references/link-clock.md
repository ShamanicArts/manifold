# Clock ownership

A Link clock measures beats in quarter notes. Its continuous quantum ranges from 0.25 to 64. A host 7/8 bar spans 3.5 beats, so at 120 BPM and 48 kHz its period is 84,000 samples. Valid host bar origins shift the phase. A manual phase change does not count as a played bar.

Explicit beat snapshots claim the grid. The play signal can follow another source independently. When feeding controls directly, indices 0–3 are tempo, beat, playing and quantum. Index 4 releases the corresponding overrides. Use 1 for grid, 2 for playing or 3 for both. The next valid host span can take over. A node reset releases both overrides. A free-running external beat grid can continue while its playing flag is false. Gate the sequencer separately when stop should suppress events.

Live projects respect both the declared settings and received Link flags. Disabling tempo sync releases beat, tempo and quantum. Disabling start/stop sync releases playing. Turning the service off through network.configure sends the release while the host is available. Rejected commands are retried on a subsequent snapshot. A lost peer without a new observation or configuration change does not cause an automatic timeout.
