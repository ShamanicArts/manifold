/**
 * Generated port, signal, configuration, and parameter catalog for all Manifold DSP primitives.
 * @module
 */
// Generated from manifold-core graph metadata. Run scripts/update-port-catalog.sh.
/** Canonical port, configuration, and parameter metadata keyed by DSP primitive type. */
export declare const PORT_CATALOG: {
  readonly "ad-envelope": {
    readonly code: 113;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "level"; readonly signal: "control" }, { readonly name: "endOfAttack"; readonly signal: "control" }, { readonly name: "endOfCycle"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "adsr": {
    readonly code: 12;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "level"; readonly signal: "control" }, { readonly name: "endOfAttack"; readonly signal: "control" }, { readonly name: "endOfCycle"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "allpass": {
    readonly code: 94;
    readonly args: { readonly a: 10; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 0.1; readonly max: 2000; readonly default: 10 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "analog-filter": {
    readonly code: 126;
    readonly args: { readonly a: 1; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "fm"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "attenuverter-bias": {
    readonly code: 31;
    readonly args: { readonly a: 1; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "audio-fm": {
    readonly code: 71;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "audio-switch": {
    readonly code: 87;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "audio" }, { readonly name: "in-2"; readonly signal: "audio" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "audio-sync": {
    readonly code: 72;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "audio-tap": {
    readonly code: 131;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "automation-lane": {
    readonly code: 145;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "cv"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "biquad": {
    readonly code: 169;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "bit-crusher": {
    readonly code: 44;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  readonly "bowed-string": {
    readonly code: 151;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "pressure"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsPanic: true };
  };
  readonly "bus-mixer": {
    readonly code: 142;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "ch1"; readonly signal: "audio" }, { readonly name: "ch2"; readonly signal: "audio" }, { readonly name: "ch3"; readonly signal: "audio" }, { readonly name: "ch4"; readonly signal: "audio" }, { readonly name: "ch5"; readonly signal: "audio" }, { readonly name: "ch6"; readonly signal: "audio" }, { readonly name: "ch7"; readonly signal: "audio" }, { readonly name: "ch8"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "channel-strip": {
    readonly code: 141;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "auxA"; readonly signal: "audio" }, { readonly name: "auxB"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "chaos-osc": {
    readonly code: 153;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "control" }, { readonly name: "excite"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "chord-engine": {
    readonly code: 157;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "chorus": {
    readonly code: 35;
    readonly args: { readonly a: 0.6; readonly b: 0.45; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "modCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  readonly "clip-player": {
    readonly code: 143;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true };
  };
  readonly "clock": {
    readonly code: 89;
    readonly args: { readonly a: 120; readonly b: 2; };
    readonly configuration: { readonly "division": { readonly argument: "b"; readonly min: 0; readonly max: 9; readonly default: 2 }; readonly "tempo": { readonly argument: "a"; readonly min: 20; readonly max: 300; readonly default: 120 }; };
    readonly inputs: readonly [{ readonly name: "reset"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "tick"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "comb": {
    readonly code: 93;
    readonly args: { readonly a: 50; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 0.1; readonly max: 2000; readonly default: 50 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "compressor": {
    readonly code: 24;
    readonly args: { readonly a: -12; readonly b: 4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "constant": {
    readonly code: 2;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "control-input": {
    readonly code: 107;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "control-value": {
    readonly code: 82;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "value": { readonly argument: "a"; readonly min: -1000000; readonly max: 1000000; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "convolver": {
    readonly code: 148;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true };
  };
  readonly "crossfade-router": {
    readonly code: 147;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "c"; readonly signal: "audio" }, { readonly name: "d"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "crossfader": {
    readonly code: 8;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-compare": {
    readonly code: 68;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "trig"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-convert": {
    readonly code: 88;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "mode": { readonly argument: "a"; readonly min: 0; readonly max: 9; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-curve": {
    readonly code: 85;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: { readonly "amount": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 1 }; readonly "shape": { readonly argument: "a"; readonly min: 0; readonly max: 4; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-feedback": {
    readonly code: 97;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-math": {
    readonly code: 84;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: { readonly "constant": { readonly argument: "b"; readonly min: -1000000; readonly max: 1000000; readonly default: 0 }; readonly "operation": { readonly argument: "a"; readonly min: 0; readonly max: 7; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "control" }, { readonly name: "b"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-mix": {
    readonly code: 33;
    readonly args: { readonly a: 1; readonly b: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "control" }, { readonly name: "in-2"; readonly signal: "control" }, { readonly name: "in-3"; readonly signal: "control" }, { readonly name: "in-4"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-quantizer": {
    readonly code: 163;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "changed"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-range": {
    readonly code: 69;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "cv-select": {
    readonly code: 86;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 7; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "control" }, { readonly name: "in-2"; readonly signal: "control" }, { readonly name: "in-3"; readonly signal: "control" }, { readonly name: "in-4"; readonly signal: "control" }, { readonly name: "in-5"; readonly signal: "control" }, { readonly name: "in-6"; readonly signal: "control" }, { readonly name: "in-7"; readonly signal: "control" }, { readonly name: "in-8"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "dc-blocker": {
    readonly code: 110;
    readonly args: { readonly a: 20; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "delay": {
    readonly code: 112;
    readonly args: { readonly a: 200; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 1; readonly max: 2000; readonly default: 200 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "delay-tap": {
    readonly code: 177;
    readonly args: { readonly a: 2000; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 10; readonly max: 8000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "diffuser": {
    readonly code: 123;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "distortion": {
    readonly code: 17;
    readonly args: { readonly a: 2; readonly b: 0.7; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "early-reflections": {
    readonly code: 124;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "edge-detector": {
    readonly code: 91;
    readonly args: { readonly a: 0.5; readonly b: 0; };
    readonly configuration: { readonly "holdMs": { readonly argument: "b"; readonly min: 0; readonly max: 1000; readonly default: 0 }; readonly "threshold": { readonly argument: "a"; readonly min: -1; readonly max: 1; readonly default: 0.5 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "rise"; readonly signal: "control" }, { readonly name: "fall"; readonly signal: "control" }, { readonly name: "state"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "envelope-control": {
    readonly code: 23;
    readonly args: { readonly a: 10; readonly b: 120; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "envelope-follower": {
    readonly code: 22;
    readonly args: { readonly a: 10; readonly b: 120; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "eq8": {
    readonly code: 36;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "euclidean-seq": {
    readonly code: 154;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "velocity"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "event-counter": {
    readonly code: 175;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "clock"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "index"; readonly signal: "control" }, { readonly name: "wrap"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "extended-oscillator": {
    readonly code: 73;
    readonly args: { readonly a: 220; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "fdn-tank": {
    readonly code: 125;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "insert"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "send"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "feedback-return": {
    readonly code: 121;
    readonly args: { readonly a: 0; readonly b: 2000; };
    readonly configuration: { readonly "busId": { readonly argument: "a"; readonly min: 0; readonly max: 63; readonly default: 0 }; readonly "maxDelayMs": { readonly argument: "b"; readonly min: 10; readonly max: 5000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "feedback-send": {
    readonly code: 120;
    readonly args: { readonly a: 0; readonly b: 2000; };
    readonly configuration: { readonly "busId": { readonly argument: "a"; readonly min: 0; readonly max: 63; readonly default: 0 }; readonly "maxDelayMs": { readonly argument: "b"; readonly min: 10; readonly max: 5000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "feedback-zone": {
    readonly code: 119;
    readonly args: { readonly a: 2048; };
    readonly configuration: { readonly "maxDelaySamples": { readonly argument: "a"; readonly min: 1; readonly max: 4096; readonly default: 2048 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "fft-spectrum": {
    readonly code: 28;
    readonly args: { readonly a: 0.45; readonly b: -72; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "fixed-gain": {
    readonly code: 67;
    readonly args: { readonly a: 4; };
    readonly configuration: { readonly "gain": { readonly argument: "a"; readonly min: -4; readonly max: 4; readonly default: 4 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "fm-operator": {
    readonly code: 130;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pm"; readonly signal: "audio" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "foa-binaural": {
    readonly code: 136;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "foa-decoder": {
    readonly code: 137;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "rear"; readonly signal: "audio" }, { readonly name: "centerLfe"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "foa-encoder": {
    readonly code: 134;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "foa-mixer": {
    readonly code: 138;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "ambisonics" }, { readonly name: "b"; readonly signal: "ambisonics" }, { readonly name: "c"; readonly signal: "ambisonics" }, { readonly name: "d"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "foa-reverb": {
    readonly code: 139;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "foa-rotator": {
    readonly code: 135;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "formant-filter": {
    readonly code: 46;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  readonly "forward-commit-scheduler": {
    readonly code: 81;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "arm"; readonly signal: "control" }, { readonly name: "clear"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "armed"; readonly signal: "control" }, { readonly name: "fire"; readonly signal: "control" }, { readonly name: "progress"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "frequency-shift": {
    readonly code: 95;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "gain": {
    readonly code: 3;
    readonly args: { readonly a: 0.7; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "gain-computer": {
    readonly code: 170;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "level"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "gain"; readonly signal: "control" }, { readonly name: "gainDb"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "granulator": {
    readonly code: 51;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: { readonly "immediateFirstGrain": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 0 }; readonly "resetSeed": { readonly argument: "a"; readonly min: 0; readonly max: 16777215; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "cloudActivity"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsAtomicParameterCommit: true; readonly transfersState: true };
  };
  readonly "hammer-bank": {
    readonly code: 191;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "pitchNote"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsNoteOccurrenceId: true; readonly supportsPanic: true; readonly transfersLiveState: true };
  };
  readonly "harmonic-fm-shifter": {
    readonly code: 166;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "harmonicsCv"; readonly signal: "control" }, { readonly name: "ratioCv"; readonly signal: "control" }, { readonly name: "fmCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "hilbert-transform": {
    readonly code: 171;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "inPhase"; readonly signal: "audio" }, { readonly name: "quadrature"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "input.raw": {
    readonly code: 0;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "input.sidechain": {
    readonly code: 65;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "keytrack": {
    readonly code: 103;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pitch"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "ratio"; readonly signal: "control" }, { readonly name: "semitones"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "lfo": {
    readonly code: 14;
    readonly args: { readonly a: 2; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "inv"; readonly signal: "control" }, { readonly name: "uni"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "limiter": {
    readonly code: 25;
    readonly args: { readonly a: 2; readonly b: 1; };
    readonly configuration: { readonly "lookaheadMs": { readonly argument: "a"; readonly min: 0; readonly max: 10; readonly default: 2 }; readonly "truePeak": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "linear-blend": {
    readonly code: 5;
    readonly args: { readonly a: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "link-clock": {
    readonly code: 108;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "beat"; readonly signal: "control" }, { readonly name: "bar"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "loop-capture": {
    readonly code: 20;
    readonly args: { readonly a: 2; readonly b: 1; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly captureRing: true; readonly transfersState: true };
  };
  readonly "loop-layer": {
    readonly code: 74;
    readonly args: { readonly a: 30; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 30 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "commit"; readonly signal: "control" }, { readonly name: "play"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }, { readonly name: "clear"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly loopLayer: true; readonly transfersState: true };
  };
  readonly "loudness-meter": {
    readonly code: 146;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "main-voice-bank": {
    readonly code: 64;
    readonly args: { readonly a: 9; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly partialTargetSlots: 2; readonly supportsPanic: true; readonly transfersState: true };
  };
  readonly "markov-melody": {
    readonly code: 158;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "membrane-drum": {
    readonly code: 152;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "micro-looper": {
    readonly code: 178;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "microtonal-mapper": {
    readonly code: 159;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "freqHz"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "mid-side": {
    readonly code: 83;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: { readonly "mode": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; readonly "width": { readonly argument: "b"; readonly min: 0; readonly max: 2; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-arpeggiator": {
    readonly code: 59;
    readonly args: { readonly a: 8; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-bend": {
    readonly code: 106;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-cc": {
    readonly code: 105;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-channel-split": {
    readonly code: 117;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "channel": { readonly argument: "a"; readonly min: 0; readonly max: 15; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "match"; readonly signal: "midi" }, { readonly name: "other"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-clip": {
    readonly code: 144;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-input": {
    readonly code: 54;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-merge": {
    readonly code: 116;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "midi" }, { readonly name: "in-2"; readonly signal: "midi" }, { readonly name: "in-3"; readonly signal: "midi" }, { readonly name: "in-4"; readonly signal: "midi" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-note-filter": {
    readonly code: 56;
    readonly args: { readonly a: 36; readonly b: 96; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-note-split": {
    readonly code: 118;
    readonly args: { readonly a: 60; };
    readonly configuration: { readonly "splitNote": { readonly argument: "a"; readonly min: 0; readonly max: 127; readonly default: 60 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "low"; readonly signal: "midi" }, { readonly name: "high"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-output": {
    readonly code: 115;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }];
    readonly outputs: readonly [];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-scale-quantizer": {
    readonly code: 57;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-switch": {
    readonly code: 109;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "midi" }, { readonly name: "in-2"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-transpose": {
    readonly code: 55;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "midi-velocity-mapper": {
    readonly code: 58;
    readonly args: { readonly a: 1; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "mixer": {
    readonly code: 9;
    readonly args: { readonly a: 32; readonly b: 1; };
    readonly configuration: { readonly "inputs": { readonly argument: "a"; readonly min: 1;  readonly default: 32 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "audio" }, { readonly name: "in-2"; readonly signal: "audio" }, { readonly name: "in-3"; readonly signal: "audio" }, { readonly name: "in-4"; readonly signal: "audio" }, { readonly name: "in-5"; readonly signal: "audio" }, { readonly name: "in-6"; readonly signal: "audio" }, { readonly name: "in-7"; readonly signal: "audio" }, { readonly name: "in-8"; readonly signal: "audio" }, { readonly name: "in-9"; readonly signal: "audio" }, { readonly name: "in-10"; readonly signal: "audio" }, { readonly name: "in-11"; readonly signal: "audio" }, { readonly name: "in-12"; readonly signal: "audio" }, { readonly name: "in-13"; readonly signal: "audio" }, { readonly name: "in-14"; readonly signal: "audio" }, { readonly name: "in-15"; readonly signal: "audio" }, { readonly name: "in-16"; readonly signal: "audio" }, { readonly name: "in-17"; readonly signal: "audio" }, { readonly name: "in-18"; readonly signal: "audio" }, { readonly name: "in-19"; readonly signal: "audio" }, { readonly name: "in-20"; readonly signal: "audio" }, { readonly name: "in-21"; readonly signal: "audio" }, { readonly name: "in-22"; readonly signal: "audio" }, { readonly name: "in-23"; readonly signal: "audio" }, { readonly name: "in-24"; readonly signal: "audio" }, { readonly name: "in-25"; readonly signal: "audio" }, { readonly name: "in-26"; readonly signal: "audio" }, { readonly name: "in-27"; readonly signal: "audio" }, { readonly name: "in-28"; readonly signal: "audio" }, { readonly name: "in-29"; readonly signal: "audio" }, { readonly name: "in-30"; readonly signal: "audio" }, { readonly name: "in-31"; readonly signal: "audio" }, { readonly name: "in-32"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }, { readonly name: "parameter:58"; readonly signal: "control"; readonly parameter: 58 }, { readonly name: "parameter:59"; readonly signal: "control"; readonly parameter: 59 }, { readonly name: "parameter:60"; readonly signal: "control"; readonly parameter: 60 }, { readonly name: "parameter:61"; readonly signal: "control"; readonly parameter: 61 }, { readonly name: "parameter:62"; readonly signal: "control"; readonly parameter: 62 }, { readonly name: "parameter:63"; readonly signal: "control"; readonly parameter: 63 }, { readonly name: "parameter:64"; readonly signal: "control"; readonly parameter: 64 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "mod-delay": {
    readonly code: 122;
    readonly args: { readonly a: 5000; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 10; readonly max: 5000; readonly default: 5000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "insert"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "send"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "mod-matrix": {
    readonly code: 168;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "src-1"; readonly signal: "control" }, { readonly name: "src-2"; readonly signal: "control" }, { readonly name: "src-3"; readonly signal: "control" }, { readonly name: "src-4"; readonly signal: "control" }, { readonly name: "src-5"; readonly signal: "control" }, { readonly name: "src-6"; readonly signal: "control" }, { readonly name: "src-7"; readonly signal: "control" }, { readonly name: "src-8"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out-1"; readonly signal: "control" }, { readonly name: "out-2"; readonly signal: "control" }, { readonly name: "out-3"; readonly signal: "control" }, { readonly name: "out-4"; readonly signal: "control" }, { readonly name: "out-5"; readonly signal: "control" }, { readonly name: "out-6"; readonly signal: "control" }, { readonly name: "out-7"; readonly signal: "control" }, { readonly name: "out-8"; readonly signal: "control" }, { readonly name: "out-9"; readonly signal: "control" }, { readonly name: "out-10"; readonly signal: "control" }, { readonly name: "out-11"; readonly signal: "control" }, { readonly name: "out-12"; readonly signal: "control" }, { readonly name: "out-13"; readonly signal: "control" }, { readonly name: "out-14"; readonly signal: "control" }, { readonly name: "out-15"; readonly signal: "control" }, { readonly name: "out-16"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "modal-bank": {
    readonly code: 128;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "modulated-gain": {
    readonly code: 15;
    readonly args: { readonly a: 0.5; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "modulated-svf": {
    readonly code: 16;
    readonly args: { readonly a: 2000; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "mseg": {
    readonly code: 133;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "multiband-dynamics": {
    readonly code: 149;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true };
  };
  readonly "multiband-split": {
    readonly code: 161;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "low"; readonly signal: "audio" }, { readonly name: "mid"; readonly signal: "audio" }, { readonly name: "high"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "multitap-delay": {
    readonly code: 41;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "musical-quantizer": {
    readonly code: 79;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "frames"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "frames"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "noise": {
    readonly code: 13;
    readonly args: { readonly a: 0.08; readonly b: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "noise-gate": {
    readonly code: 114;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "oscillator": {
    readonly code: 11;
    readonly args: { readonly a: 220; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "output": {
    readonly code: 7;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in"; readonly signal: "audio" }];
    readonly outputs: readonly [];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "panner": {
    readonly code: 111;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "partial-drive": {
    readonly code: 100;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "partial-morph": {
    readonly code: 101;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "partials" }, { readonly name: "b"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "partial-set": {
    readonly code: 98;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly partialTargetSlots: 1 };
  };
  readonly "partial-shape": {
    readonly code: 99;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "phase-vocoder": {
    readonly code: 62;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersState: true };
  };
  readonly "phaser": {
    readonly code: 34;
    readonly args: { readonly a: 0.4; readonly b: 0.7; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "modCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  readonly "phrase-gain": {
    readonly code: 63;
    readonly args: { readonly a: 1; readonly b: 0.2; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "pitch-detector": {
    readonly code: 164;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "freqHz"; readonly signal: "control" }, { readonly name: "midiNote"; readonly signal: "control" }, { readonly name: "confidence"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "pitch-motion": {
    readonly code: 104;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "sync"; readonly signal: "control" }, { readonly name: "retrigger"; readonly signal: "control" }, { readonly name: "play"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "pitch-shifter": {
    readonly code: 49;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "pitch-sync-mangler": {
    readonly code: 165;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "formantCv"; readonly signal: "control" }, { readonly name: "targetMidiCv"; readonly signal: "control" }, { readonly name: "midiLockCv"; readonly signal: "control" }, { readonly name: "altCv"; readonly signal: "control" }, { readonly name: "smearCv"; readonly signal: "control" }, { readonly name: "altRateCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "playback-gate": {
    readonly code: 75;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "playing"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "plucked-string": {
    readonly code: 132;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly transfersLiveState: true };
  };
  readonly "pulse-oscillator": {
    readonly code: 70;
    readonly args: { readonly a: 220; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "quadrature-osc": {
    readonly code: 172;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "sin"; readonly signal: "audio" }, { readonly name: "cos"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "ramp": {
    readonly code: 90;
    readonly args: { readonly a: 1000; readonly b: 0; };
    readonly configuration: { readonly "durationMs": { readonly argument: "a"; readonly min: 1; readonly max: 600000; readonly default: 1000 }; readonly "mode": { readonly argument: "b"; readonly min: 0; readonly max: 2; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "done"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "record-mode-policy": {
    readonly code: 78;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "tempo"; readonly signal: "control" }, { readonly name: "retrospective"; readonly signal: "control" }, { readonly name: "forward"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "record-state": {
    readonly code: 77;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "record"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "recording"; readonly signal: "control" }, { readonly name: "recorded"; readonly signal: "control" }, { readonly name: "take"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "region-selector": {
    readonly code: 176;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }, { readonly name: "parameter:58"; readonly signal: "control"; readonly parameter: 58 }];
    readonly outputs: readonly [{ readonly name: "region1"; readonly signal: "midi" }, { readonly name: "region2"; readonly signal: "midi" }, { readonly name: "region3"; readonly signal: "midi" }, { readonly name: "region4"; readonly signal: "midi" }, { readonly name: "region5"; readonly signal: "midi" }, { readonly name: "region6"; readonly signal: "midi" }, { readonly name: "region7"; readonly signal: "midi" }, { readonly name: "region8"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly supportsNoteExpression: true; readonly supportsNoteExpressionId: true; readonly supportsNoteOccurrenceId: true; readonly supportsPanic: true; readonly supportsPolyPressure: true; readonly transfersLiveState: true };
  };
  readonly "resonator": {
    readonly code: 60;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "retrospective-capture": {
    readonly code: 66;
    readonly args: { readonly a: 30; readonly b: 0; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 30 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly captureRing: true; readonly transfersState: true };
  };
  readonly "reverb": {
    readonly code: 40;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "reverse-delay": {
    readonly code: 47;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "ring-modulator": {
    readonly code: 42;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "sample-hold": {
    readonly code: 32;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "sample-instrument": {
    readonly code: 27;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly transfersState: true };
  };
  readonly "sample-region": {
    readonly code: 26;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsSampleSharing: true; readonly transfersState: true };
  };
  readonly "sample-slicer": {
    readonly code: 160;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "active-slice"; readonly signal: "control" }, { readonly name: "end-forward"; readonly signal: "control" }, { readonly name: "end-reverse"; readonly signal: "control" }, { readonly name: "wrap-forward"; readonly signal: "control" }, { readonly name: "wrap-reverse"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsSampleSharing: true; readonly transfersState: true };
  };
  readonly "scanned-bank": {
    readonly code: 192;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "position"; readonly signal: "control" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly partialTargetSlots: 128 };
  };
  readonly "schmitt-trigger": {
    readonly code: 173;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "rise"; readonly signal: "control" }, { readonly name: "fall"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "shimmer": {
    readonly code: 50;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly supportsStereoParams: true };
  };
  readonly "signal-analysis": {
    readonly code: 92;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "rms"; readonly signal: "control" }, { readonly name: "peak"; readonly signal: "control" }, { readonly name: "pitch"; readonly signal: "control" }, { readonly name: "clarity"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "sine-bank": {
    readonly code: 61;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly partialTargetSlots: 1; readonly transfersState: true };
  };
  readonly "slew-audio": {
    readonly code: 29;
    readonly args: { readonly a: 64; readonly b: 64; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "slew-control": {
    readonly code: 30;
    readonly args: { readonly a: 16; readonly b: 16; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spatial-panner": {
    readonly code: 140;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spectral-features": {
    readonly code: 194;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "centroidHz"; readonly signal: "control" }, { readonly name: "spreadHz"; readonly signal: "control" }, { readonly name: "rolloffHz"; readonly signal: "control" }, { readonly name: "flatness"; readonly signal: "control" }, { readonly name: "flux"; readonly signal: "control" }, { readonly name: "valid"; readonly signal: "control" }, { readonly name: "tick"; readonly signal: "control" }, { readonly name: "crest"; readonly signal: "control" }, { readonly name: "novelty"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spectral-freeze": {
    readonly code: 179;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spectral-mask": {
    readonly code: 195;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "key"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spectral-smear": {
    readonly code: 167;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "smearCv"; readonly signal: "control" }, { readonly name: "morphCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "spectrum-analyzer": {
    readonly code: 21;
    readonly args: { readonly a: 1; readonly b: 0.85; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "step-sequencer": {
    readonly code: 155;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "step-sequencer-v2": {
    readonly code: 174;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "stereo-delay": {
    readonly code: 18;
    readonly args: { readonly a: 250; readonly b: 375; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  readonly "stereo-detector": {
    readonly code: 196;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "left"; readonly signal: "control" }, { readonly name: "right"; readonly signal: "control" }, { readonly name: "linked"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "stereo-widener": {
    readonly code: 38;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "stutter": {
    readonly code: 48;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "sum2": {
    readonly code: 4;
    readonly args: { readonly a: 1; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "svf": {
    readonly code: 6;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "tempo-inference": {
    readonly code: 80;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "take"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "tempo"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "temporal-resynth": {
    readonly code: 102;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "position"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly partialTargetSlots: 128 };
  };
  readonly "three-band-eq": {
    readonly code: 45;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "through-zero-osc": {
    readonly code: 190;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "fm"; readonly signal: "audio" }, { readonly name: "pm"; readonly signal: "audio" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "am"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "time-shaper": {
    readonly code: 162;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "timeCv"; readonly signal: "control" }, { readonly name: "stopCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "transient-shaper": {
    readonly code: 43;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "transport-state": {
    readonly code: 76;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "play"; readonly signal: "control" }, { readonly name: "pause"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "playing"; readonly signal: "control" }, { readonly name: "state"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "turing-machine": {
    readonly code: 156;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "vented-reed": {
    readonly code: 193;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "blow"; readonly signal: "control" }, { readonly name: "register"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  readonly "vocoder": {
    readonly code: 150;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "voice-allocator": {
    readonly code: 96;
    readonly args: { readonly a: 8; };
    readonly configuration: { readonly "voices": { readonly argument: "a"; readonly min: 1;  readonly default: 8 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "level-1"; readonly signal: "control" }, { readonly name: "level-2"; readonly signal: "control" }, { readonly name: "level-3"; readonly signal: "control" }, { readonly name: "level-4"; readonly signal: "control" }, { readonly name: "level-5"; readonly signal: "control" }, { readonly name: "level-6"; readonly signal: "control" }, { readonly name: "level-7"; readonly signal: "control" }, { readonly name: "level-8"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "gate-1"; readonly signal: "control" }, { readonly name: "note-1"; readonly signal: "control" }, { readonly name: "pitch-1"; readonly signal: "control" }, { readonly name: "velocity-1"; readonly signal: "control" }, { readonly name: "gate-2"; readonly signal: "control" }, { readonly name: "note-2"; readonly signal: "control" }, { readonly name: "pitch-2"; readonly signal: "control" }, { readonly name: "velocity-2"; readonly signal: "control" }, { readonly name: "gate-3"; readonly signal: "control" }, { readonly name: "note-3"; readonly signal: "control" }, { readonly name: "pitch-3"; readonly signal: "control" }, { readonly name: "velocity-3"; readonly signal: "control" }, { readonly name: "gate-4"; readonly signal: "control" }, { readonly name: "note-4"; readonly signal: "control" }, { readonly name: "pitch-4"; readonly signal: "control" }, { readonly name: "velocity-4"; readonly signal: "control" }, { readonly name: "gate-5"; readonly signal: "control" }, { readonly name: "note-5"; readonly signal: "control" }, { readonly name: "pitch-5"; readonly signal: "control" }, { readonly name: "velocity-5"; readonly signal: "control" }, { readonly name: "gate-6"; readonly signal: "control" }, { readonly name: "note-6"; readonly signal: "control" }, { readonly name: "pitch-6"; readonly signal: "control" }, { readonly name: "velocity-6"; readonly signal: "control" }, { readonly name: "gate-7"; readonly signal: "control" }, { readonly name: "note-7"; readonly signal: "control" }, { readonly name: "pitch-7"; readonly signal: "control" }, { readonly name: "velocity-7"; readonly signal: "control" }, { readonly name: "gate-8"; readonly signal: "control" }, { readonly name: "note-8"; readonly signal: "control" }, { readonly name: "pitch-8"; readonly signal: "control" }, { readonly name: "velocity-8"; readonly signal: "control" }, { readonly name: "pressure-1"; readonly signal: "control" }, { readonly name: "slide-1"; readonly signal: "control" }, { readonly name: "pressure-2"; readonly signal: "control" }, { readonly name: "slide-2"; readonly signal: "control" }, { readonly name: "pressure-3"; readonly signal: "control" }, { readonly name: "slide-3"; readonly signal: "control" }, { readonly name: "pressure-4"; readonly signal: "control" }, { readonly name: "slide-4"; readonly signal: "control" }, { readonly name: "pressure-5"; readonly signal: "control" }, { readonly name: "slide-5"; readonly signal: "control" }, { readonly name: "pressure-6"; readonly signal: "control" }, { readonly name: "slide-6"; readonly signal: "control" }, { readonly name: "pressure-7"; readonly signal: "control" }, { readonly name: "slide-7"; readonly signal: "control" }, { readonly name: "pressure-8"; readonly signal: "control" }, { readonly name: "slide-8"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "voice-synth": {
    readonly code: 10;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
  };
  readonly "wave-shaper": {
    readonly code: 37;
    readonly args: { readonly a: 2; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  readonly "wavefolder": {
    readonly code: 127;
    readonly args: { readonly a: 2; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly transfersLiveState: true };
  };
  readonly "wavetable-osc": {
    readonly code: 129;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pm"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
};
/** Union of every built-in and official pack Manifold DSP primitive identifier. */
export type PrimitiveType = keyof typeof PORT_CATALOG;
/** Signal domain carried by a Manifold graph port. */
export type SignalType = "audio" | "control" | "midi" | "partials" | "ambisonics";
/** Static port contract descriptor emitted by `manifold-core`. */
export interface PortDescription { readonly name: string; readonly signal: SignalType; readonly parameter?: number; }
/** Full catalog contract entry for a Manifold DSP primitive. */
export type PrimitiveDescription = typeof PORT_CATALOG[PrimitiveType];
