import type { LiveSnapshot, ProjectEvent } from './live-project.js';

/** Live control handle for Socket. */
export interface SocketHandle {
  id: number;
  address: string;
  peer?: string;
}
/** Two unsigned OSC/NTP words preserve precision. (0, 1) means immediate. */
export interface OscTimeTag {
  seconds: number;
  fractional: number;
}

/** Typed protocol payload for service event. */
export interface ServiceEvent {
  type: string;
  id?: number;
  peer?: string;
  data?: number[];
  path?: string;
  args?: unknown[];
  state?: LinkState;
  /** Events in a group arrive together, in zero-based wire order. */
  bundle?: OscTimeTag & { id: number; index: number; count: number; late: boolean };
}
/** State snapshot representing Link. */
export interface LinkState {
  enabled: boolean;
  peers: number;
  tempo: number;
  beat: number;
  phase: number;
  quantum: number;
  playing: boolean;
  tempoSync: boolean;
  startStopSync: boolean;
  clockMicros: number;
}
/** Manifold runtime class `HostServices` (host services). */
export class HostServices {
  constructor(options?: {
    session?: string;
    endpoint?: string;
    request?: (command: object) => Promise<any>;
  });
  request(operation: string, options?: object): Promise<any>;
  capabilities(): Promise<Record<string, boolean | number>>;
  bindUdp(address: string): Promise<SocketHandle>;
  listenTcp(address: string): Promise<SocketHandle>;
  connectTcp(address: string): Promise<SocketHandle>;
  sendUdp(id: number, address: string, data: Uint8Array): Promise<{ written: number }>;
  writeTcp(id: number, data: Uint8Array): Promise<{ queued: number }>;
  closeSocket(id: number): Promise<{ closed: number }>;
  poll(): Promise<{ events: ServiceEvent[]; dropped: number }>;
  bindOsc(address: string, options?: { latePolicy?: 'dispatch' | 'drop' }): Promise<SocketHandle>;
  sendOscBundle(
    id: number,
    address: string,
    timeTag: OscTimeTag,
    messages: readonly { path: string; args: readonly (number | string | boolean)[] }[],
  ): Promise<{ written: number }>;
  sendOsc(
    id: number,
    address: string,
    path: string,
    args: (number | string | boolean)[],
  ): Promise<{ written: number }>;
  publishEndpoints(endpoints: object[]): Promise<{ published: number }>;
  startOscQuery(address: string, oscPort: number): Promise<{ address: string }>;
  configureLink(settings: Partial<LinkState>): Promise<LinkState>;
  inspectLink(): Promise<LinkState>;
  close(): Promise<void>;
}
/** Manifold runtime class `JsonLineDecoder` (json line decoder). */
export class JsonLineDecoder {
  constructor(limit?: number);
  push(chunk: ArrayLike<number>): unknown[];
}
/** Manifold runtime class `ProjectServices` (project services). */
export class ProjectServices {
  constructor(runtime: any, services?: HostServices, onStatus?: (status: any) => void);
  start(): Promise<this>;
  close(): Promise<void>;
  receive(event: ServiceEvent): Promise<void>;
}

/** Type definition for Manifold network settings. */
export interface NetworkSettings {
  tcp?: string;
  udp?: string;
  osc?: string;
  oscQuery?: string;
  link?: Partial<
    Pick<LinkState, 'enabled' | 'tempo' | 'quantum' | 'playing' | 'tempoSync' | 'startStopSync'>
  >;
}
/** Type definition for Manifold network handler. */
export type NetworkHandler = (event: ProjectEvent, accepted: LiveSnapshot) => unknown;
/** Contract specification for Network. */
export interface NetworkDefinition {
  readonly settings: NetworkSettings;
  readonly handler: NetworkHandler | null;
  /** Register one synchronous event mapper. Replaces the previous mapper. */
  onEvent(handler: NetworkHandler): this;
}
/** Declare host services; connections are opened by the host's lifecycle. */
export function defineNetwork(settings: NetworkSettings): NetworkDefinition;
