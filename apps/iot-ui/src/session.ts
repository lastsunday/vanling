import { useSyncExternalStore } from 'react';
import {
  DeviceConnection,
  REQUEST_TIMEOUT_MS,
  type ConnectionStatus,
  type MediaBus,
  type MediaOptions,
  type VideoAsk,
} from './connection';
import type { DeviceEntry } from './devices';
import type { FilesEvent } from './fileProtocol';
import {
  localPermissionFor,
  watchLocalPermission,
  type LocalAccess,
  type LocalPermission,
  type LocalPermissionName,
  type LocalPermissionWatch,
} from './localNetwork';
import { DeviceHistory, type HistorySample } from './ring';
import type { Action, DeviceInfo, DeviceState, Manifest } from './schemas';
import { nextServerPauseDeadline } from './serverInfo';

export type SessionStatus = ConnectionStatus | 'disconnected';

export interface DeviceSnapshot {
  status: SessionStatus;
  device: DeviceInfo | null;
  manifest: Manifest | null;
  state: DeviceState | null;
  error: string | null;
  /** Bumps on every state/telemetry update so charts can redraw. */
  revision: number;
  updatedAt: number;
  /** Local Network Access state when the page is more public than the device. */
  localPermission: LocalAccess | null;
  /** Wall-clock deadline for a server pause; null unless the device is paused. */
  serverPauseUntil: number | null;
}

interface Lease {
  tab: string;
  expires: number;
}

interface SyncSnapshot {
  status: SessionStatus;
  device: DeviceInfo | null;
  manifest: Manifest | null;
  state: DeviceState | null;
  error: string | null;
  updatedAt: number;
  localPermission: LocalAccess | null;
  serverPauseUntil: number | null;
}

type ChannelMessage =
  | { type: 'probe'; tab: string }
  | { type: 'claim'; tab: string }
  | { type: 'leader'; tab: string; snapshot: SyncSnapshot }
  | { type: 'sync'; tab: string; snapshot: SyncSnapshot }
  | { type: 'bye'; tab: string }
  | { type: 'op'; tab: string; action: Action }
  | { type: 'media'; tab: string; options: MediaOptions }
  | { type: 'refresh'; tab: string }
  | { type: 'files-request'; tab: string; requestId: number; body: Record<string, unknown> }
  | {
      type: 'files-response';
      tab: string;
      to: string;
      requestId: number;
      ok: boolean;
      value?: Record<string, unknown>;
      error?: string;
    }
  | { type: 'files-event'; tab: string; event: FilesEvent }
  | { type: 'files-abort'; tab: string }
  | { type: 'binary'; tab: string; data: ArrayBuffer }
  | { type: 'video-binary'; tab: string; data: ArrayBuffer }
  | { type: 'video-open'; tab: string; ask: VideoAsk }
  | { type: 'video-close'; tab: string }
  | { type: 'speaker'; tab: string }
  | { type: 'sub'; tab: string; owner?: string; fields: string[] | null }
  | { type: 'gone'; tab: string }
  | { type: 'key'; tab: string; key: string; addresses: string[] }
  | { type: 'pause'; tab: string }
  | { type: 'resume'; tab: string };

const LEASE_TTL_MS = 3_000;
const LEASE_TICK_MS = 800;

function permissionGateFor(
  sourceOrigin: string,
  addresses: readonly string[],
): LocalPermissionName | null {
  for (const address of addresses) {
    const gate = localPermissionFor(sourceOrigin, address);
    if (gate) {
      return gate;
    }
  }
  return null;
}

function sameAddresses(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((address, index) => address === right[index]);
}

function sampleOf(state: DeviceState): HistorySample {
  const axis = (values: number[], at: number) => (Number.isFinite(values[at]) ? values[at] : 0);
  const tilt = state.motion.tilt.length >= 3 ? state.motion.tilt : [0, 0, 0];
  return {
    t: Date.now(),
    heapFree: state.health.heapFree,
    heapMin: state.health.heapMin,
    level: state.level,
    rssi: state.link.rssi,
    accel: [axis(state.motion.accel, 0), axis(state.motion.accel, 1), axis(state.motion.accel, 2)],
    gyro: [axis(state.motion.gyro, 0), axis(state.motion.gyro, 1), axis(state.motion.gyro, 2)],
    tilt: [tilt[0], tilt[1], tilt[2]],
    dropped: state.dropped,
    served: state.health.served,
    actions: state.health.actions,
    rxBytes: state.health.rxBytes ?? null,
    txBytes: state.health.txBytes ?? null,
    wsSessions: state.health.wsSessions ?? null,
    wsRxBytes: state.health.wsRxBytes ?? null,
    wsTxBytes: state.health.wsTxBytes ?? null,
    wsRxMessages: state.health.wsRxMessages ?? null,
    wsTxMessages: state.health.wsTxMessages ?? null,
    temperatureC10: state.health.temperatureC10 ?? null,
    cpuLoad: state.health.cpuLoad ?? null,
  };
}

function sameFields(a: string[] | null, b: string[] | null): boolean {
  if (a === null || b === null) {
    return a === b;
  }
  return a.length === b.length && a.every((field, index) => field === b[index]);
}

function fieldKey(tab: string, owner: string): string {
  return owner === 'page' ? tab : `${tab}\u0000${owner}`;
}

/**
 * One device's client-side session. A single WebSocket per device is shared by all tabs of the
 * browser through BroadcastChannel: one tab holds the lease and the connection, the others relay
 * commands and receive snapshots. State history stays in the browser ring.
 */
export class DeviceSession implements MediaBus {
  private entry: DeviceEntry;
  readonly history = new DeviceHistory();
  private readonly listeners = new Set<() => void>();
  private readonly tab =
    typeof crypto !== 'undefined' && 'randomUUID' in crypto
      ? crypto.randomUUID()
      : `${Math.random().toString(36).slice(2)}-${Date.now()}`;
  private readonly channel: BroadcastChannel | null;
  private leader = false;
  private closed = false;
  private paused = false;
  private connection: DeviceConnection | null = null;
  private timer: number | undefined;
  private claimTimer: number | undefined;
  private readonly gate: LocalPermissionName | null;
  private permissionWatch: LocalPermissionWatch | null = null;
  private browserPermission: LocalPermission | null = null;
  private authorized = false;
  private leaseStarted = false;
  private readonly fieldRequests = new Map<string, string[] | null>();
  private fieldsRequested = false;
  private sentFields: string[] | null | undefined = undefined;
  private readonly binaryHandlers = new Set<(payload: ArrayBuffer) => void>();
  private readonly videoHandlers = new Set<(payload: ArrayBuffer) => void>();
  private readonly filesEventHandlers = new Set<(event: FilesEvent) => void>();
  private readonly pendingFileRequests = new Map<
    number,
    {
      resolve: (body: Record<string, unknown>) => void;
      reject: (error: Error) => void;
      timer: number;
    }
  >();
  private nextFileRequest = 1;
  private snapshot: DeviceSnapshot = {
    status: 'connecting',
    device: null,
    manifest: null,
    state: null,
    error: null,
    revision: 0,
    updatedAt: Date.now(),
    localPermission: null,
    serverPauseUntil: null,
  };

  constructor(entry: DeviceEntry, sourceOrigin = window.location.origin) {
    this.entry = entry;
    this.paused = this.readPaused();
    if (this.paused) {
      this.snapshot = { ...this.snapshot, status: 'disconnected' };
    }
    this.gate = permissionGateFor(sourceOrigin, entry.addresses);
    if (this.gate) {
      this.snapshot = { ...this.snapshot, localPermission: 'prompt' };
    }
    this.fieldRequests.set(this.tab, []);
    this.channel = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel(`vanling.device.${entry.id}`);
    if (this.channel) {
      this.channel.onmessage = (event: MessageEvent) => this.onChannel(event.data as ChannelMessage);
    }
    if (this.gate) {
      this.permissionWatch = watchLocalPermission(this.gate, (state) => this.onPermission(state));
    } else {
      this.beginLease();
    }
    window.addEventListener('pagehide', this.onPageHide);
  }

  /** Pauses the console connection on every tab until {@link reconnect} is called. */
  disconnect(): void {
    if (this.closed || this.paused) {
      return;
    }
    this.applyPaused();
    this.post({ type: 'pause', tab: this.tab });
  }

  /** Clears the pause and elects a leader to reopen the console connection. */
  reconnect(): void {
    if (this.closed || !this.paused) {
      return;
    }
    this.applyResumed();
    this.post({ type: 'resume', tab: this.tab });
  }

  /** User gesture entry point: lets the browser prompt for local network access. */
  authorize(): void {
    if (this.closed || !this.gate || this.browserPermission === 'denied') {
      return;
    }
    if (this.snapshot.localPermission === 'granted') {
      return;
    }
    if (this.snapshot.localPermission === 'prompt') {
      this.patch({ localPermission: 'requesting' });
    }
    this.authorized = true;
    if (!this.leaseStarted) {
      this.beginLease();
    } else if (this.leader) {
      if (this.snapshot.status !== 'open') {
        this.restartConnection();
      }
    } else {
      const lease = this.readLease();
      if (!lease || lease.expires <= Date.now()) {
        this.claim();
      }
    }
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): DeviceSnapshot => this.snapshot;

  getEntry(): DeviceEntry {
    return this.entry;
  }

  get isLeader(): boolean {
    return this.leader;
  }

  updateEntry(entry: DeviceEntry): void {
    const changed =
      entry.key !== this.entry.key || !sameAddresses(entry.addresses, this.entry.addresses);
    this.entry = entry;
    if (!changed) {
      return;
    }
    if (this.leader) {
      this.restartConnection();
    } else {
      this.post({
        type: 'key',
        tab: this.tab,
        key: entry.key,
        addresses: [...entry.addresses],
      });
    }
  }

  sendAction(action: Action): boolean {
    if (this.leader) {
      return this.connection?.sendAction(action) ?? false;
    }
    return this.post({ type: 'op', tab: this.tab, action });
  }

  sendMedia(options: MediaOptions): boolean {
    if (this.leader) {
      return this.connection?.sendMedia(options) ?? false;
    }
    return this.post({ type: 'media', tab: this.tab, options });
  }

  /** Sends one correlated `files` request, relaying through the leader tab when needed. */
  requestFiles(body: Record<string, unknown>): Promise<Record<string, unknown>> {
    if (this.closed) {
      return Promise.reject(new Error('session closed'));
    }
    if (this.leader) {
      const connection = this.connection;
      return connection
        ? connection.requestFiles(body)
        : Promise.reject(new Error('not connected'));
    }
    if (!this.channel) {
      return Promise.reject(new Error('session unavailable'));
    }
    const requestId = this.nextFileRequest++;
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        this.pendingFileRequests.delete(requestId);
        reject(new Error('request timed out'));
      }, REQUEST_TIMEOUT_MS);
      this.pendingFileRequests.set(requestId, { resolve, reject, timer });
      const sent = this.post({
        type: 'files-request',
        tab: this.tab,
        requestId,
        body,
      });
      if (!sent) {
        window.clearTimeout(timer);
        this.pendingFileRequests.delete(requestId);
        reject(new Error('session unavailable'));
      }
    });
  }

  onFilesEvent(handler: (event: FilesEvent) => void): () => void {
    this.filesEventHandlers.add(handler);
    return () => this.filesEventHandlers.delete(handler);
  }

  private rejectFileRequests(reason: string): void {
    for (const request of this.pendingFileRequests.values()) {
      window.clearTimeout(request.timer);
      request.reject(new Error(reason));
    }
    this.pendingFileRequests.clear();
  }

  /** Requests a fresh full state snapshot; followers relay through the leader tab. */
  refresh(): boolean {
    if (this.closed || this.snapshot.status !== 'open') {
      return false;
    }
    if (this.leader) {
      return this.connection?.requestState() ?? false;
    }
    return this.post({ type: 'refresh', tab: this.tab });
  }

  flushSpeaker(): boolean {
    if (this.leader) {
      return this.connection?.flushSpeaker() ?? false;
    }
    return this.post({ type: 'speaker', tab: this.tab });
  }

  sendBinary(frame: Uint8Array): boolean {
    if (this.leader) {
      return this.connection?.sendBinary(frame) ?? false;
    }
    const copy = frame.slice();
    return this.post({ type: 'binary', tab: this.tab, data: copy.buffer });
  }

  sendVideo(frame: Uint8Array): boolean {
    if (this.leader) {
      return this.connection?.sendVideo(frame) ?? false;
    }
    const copy = frame.slice();
    return this.post({ type: 'video-binary', tab: this.tab, data: copy.buffer });
  }

  onBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.binaryHandlers.add(handler);
    return () => this.binaryHandlers.delete(handler);
  }

  onVideoBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.videoHandlers.add(handler);
    return () => this.videoHandlers.delete(handler);
  }

  openVideo(ask: VideoAsk): void {
    if (this.leader) {
      this.connection?.openVideo(ask);
    } else {
      this.post({ type: 'video-open', tab: this.tab, ask });
    }
  }

  closeVideo(): void {
    if (this.leader) {
      this.connection?.closeVideo();
    } else {
      this.post({ type: 'video-close', tab: this.tab });
    }
  }

  /** Narrows the state diffs requested by this tab+owner; the leader unions every request. */
  setFields(fields: string[] | null, owner = 'page'): void {
    this.fieldsRequested = true;
    const key = fieldKey(this.tab, owner);
    const previous = this.fieldRequests.get(key);
    if (previous !== undefined && sameFields(previous, fields)) {
      return;
    }
    this.setFieldRequest(this.tab, owner, fields);
    this.sendFields(owner);
  }

  /** Removes one owner's request (a resident task ended) instead of subscribing to all fields. */
  clearFields(owner = 'page'): void {
    const key = fieldKey(this.tab, owner);
    if (!this.fieldRequests.delete(key)) {
      return;
    }
    this.sendFields(owner, true);
  }

  private sendFields(owner: string, force = false): void {
    if (this.leader) {
      this.applyFields();
      return;
    }
    if (owner === 'page') {
      this.post({ type: 'sub', tab: this.tab, fields: this.fieldRequests.get(this.tab) ?? null });
      return;
    }
    const fields = this.fieldRequests.get(fieldKey(this.tab, owner));
    if (fields === undefined) {
      if (!force) {
        return;
      }
      this.post({ type: 'sub', tab: this.tab, owner, fields: [] });
      return;
    }
    this.post({ type: 'sub', tab: this.tab, owner, fields });
  }

  private sendOwnFieldRequests(): void {
    this.post({ type: 'sub', tab: this.tab, fields: this.fieldRequests.get(this.tab) ?? null });
    const prefix = `${this.tab}\u0000`;
    for (const [key, fields] of this.fieldRequests) {
      if (!key.startsWith(prefix)) {
        continue;
      }
      this.post({
        type: 'sub',
        tab: this.tab,
        owner: key.slice(prefix.length),
        fields: fields ?? [],
      });
    }
  }

  close(): void {
    if (this.closed) {
      return;
    }
    this.closed = true;
    this.writePaused(false);
    window.clearInterval(this.timer);
    window.clearTimeout(this.claimTimer);
    window.removeEventListener('pagehide', this.onPageHide);
    this.permissionWatch?.cancel();
    this.permissionWatch = null;
    if (this.leader) {
      this.releaseLease();
      this.post({ type: 'bye', tab: this.tab });
    } else if (this.channel) {
      this.post({ type: 'gone', tab: this.tab });
    }
    this.connection?.close();
    this.connection = null;
    this.rejectFileRequests('session closed');
    const channel = this.channel;
    if (channel) {
      channel.onmessage = null;
      // Let the leave/bye message leave the channel before closing it.
      window.setTimeout(() => channel.close(), 0);
    }
    this.fieldRequests.clear();
    this.filesEventHandlers.clear();
    this.listeners.clear();
  }

  private onPageHide = () => {
    if (this.closed || !this.channel) {
      return;
    }
    if (this.leader) {
      this.releaseLease();
      this.post({ type: 'bye', tab: this.tab });
    } else {
      this.post({ type: 'gone', tab: this.tab });
    }
  };

  private leaseKey(): string {
    return `vanling.session.${this.entry.id}`;
  }

  private pausedKey(): string {
    return `vanling.paused.${this.entry.id}`;
  }

  private readPaused(): boolean {
    try {
      return localStorage.getItem(this.pausedKey()) === '1';
    } catch {
      return false;
    }
  }

  private writePaused(paused: boolean): void {
    try {
      if (paused) {
        localStorage.setItem(this.pausedKey(), '1');
      } else {
        localStorage.removeItem(this.pausedKey());
      }
    } catch {
      // Private mode keeps the in-memory pause for this tab only.
    }
  }

  private readLease(): Lease | null {
    try {
      const raw = localStorage.getItem(this.leaseKey());
      if (!raw) {
        return null;
      }
      const parsed = JSON.parse(raw) as Partial<Lease>;
      if (typeof parsed.tab !== 'string' || typeof parsed.expires !== 'number') {
        return null;
      }
      return { tab: parsed.tab, expires: parsed.expires };
    } catch {
      return null;
    }
  }

  private writeLease(): void {
    try {
      localStorage.setItem(this.leaseKey(), JSON.stringify({ tab: this.tab, expires: Date.now() + LEASE_TTL_MS }));
    } catch {
      // Private mode: the channel claim still elects one tab.
    }
  }

  private releaseLease(): void {
    try {
      const lease = this.readLease();
      if (!lease || lease.tab === this.tab) {
        localStorage.removeItem(this.leaseKey());
      }
    } catch {
      // ignore
    }
  }

  private post(message: ChannelMessage): boolean {
    if (!this.channel) {
      return false;
    }
    try {
      this.channel.postMessage(message);
      return true;
    } catch {
      return false;
    }
  }

  private canConnect(): boolean {
    if (!this.gate) {
      return true;
    }
    return this.snapshot.localPermission === 'granted' || this.authorized;
  }

  private beginLease(): void {
    if (this.closed || this.leaseStarted || this.paused || !this.canConnect()) {
      return;
    }
    this.leaseStarted = true;
    if (!this.channel) {
      this.becomeLeader();
      return;
    }
    const lease = this.readLease();
    if (lease && lease.tab !== this.tab && lease.expires > Date.now()) {
      this.follow(lease.tab);
    } else {
      this.claim();
    }
  }

  private onPermission(state: LocalPermission): void {
    if (this.closed) {
      return;
    }
    this.browserPermission = state;
    if (state === 'granted') {
      this.authorized = true;
      if (this.snapshot.localPermission !== 'granted') {
        this.patch({ localPermission: 'granted' });
      }
      if (!this.leaseStarted) {
        this.beginLease();
      } else if (this.leader) {
        if (this.snapshot.status !== 'open') {
          this.restartConnection();
        }
      } else {
        const lease = this.readLease();
        if (!lease || lease.expires <= Date.now()) {
          this.claim();
        }
      }
      return;
    }
    if (state === 'denied') {
      this.authorized = false;
      if (this.snapshot.localPermission !== 'denied') {
        this.patch({ localPermission: 'denied' });
      }
      this.stopForDenied();
      return;
    }
    if (this.snapshot.localPermission !== 'requesting' && this.snapshot.localPermission !== 'prompt') {
      this.patch({ localPermission: 'prompt' });
    }
  }

  private stopForDenied(): void {
    if (!this.leader) {
      return;
    }
    this.releaseLease();
    this.post({ type: 'bye', tab: this.tab });
    this.post({ type: 'files-abort', tab: this.tab });
    this.leader = false;
    this.connection?.close();
    this.connection = null;
    this.patch({ status: this.paused ? 'disconnected' : 'connecting' }, false);
  }

  private claim(): void {
    if (this.closed || this.paused || !this.canConnect()) {
      return;
    }
    const lease = this.readLease();
    if (lease && lease.tab !== this.tab && lease.expires > Date.now()) {
      this.follow(lease.tab);
      return;
    }
    this.becomeLeader();
  }

  private becomeLeader(): void {
    if (this.closed || this.paused || !this.canConnect()) {
      return;
    }
    this.rejectFileRequests('leader changed');
    this.leader = true;
    this.writeLease();
    this.post({ type: 'claim', tab: this.tab });
    this.startConnection();
    this.startTimer();
  }

  private follow(tab: string): void {
    if (this.closed || this.paused) {
      return;
    }
    this.leader = false;
    this.connection?.close();
    this.connection = null;
    this.post({ type: 'probe', tab: this.tab });
    this.sendOwnFieldRequests();
    if (tab !== this.tab) {
      this.patch({ status: 'connecting' }, false);
    }
    this.startTimer();
  }

  private demote(): void {
    if (this.closed || this.paused || !this.leader) {
      return;
    }
    this.leader = false;
    this.connection?.close();
    this.connection = null;
    this.post({ type: 'files-abort', tab: this.tab });
    this.post({ type: 'probe', tab: this.tab });
    this.sendOwnFieldRequests();
    this.patch({ status: 'connecting' }, false);
  }

  private startTimer(): void {
    window.clearInterval(this.timer);
    this.timer = window.setInterval(() => this.tick(), LEASE_TICK_MS);
  }

  private tick(): void {
    if (this.closed) {
      return;
    }
    if (this.paused) {
      if (this.leader) {
        this.writeLease();
      }
      return;
    }
    const lease = this.readLease();
    if (this.leader) {
      if (lease && lease.tab !== this.tab && lease.expires > Date.now()) {
        this.demote();
        return;
      }
      this.writeLease();
      return;
    }
    if (!lease || lease.expires <= Date.now()) {
      window.clearTimeout(this.claimTimer);
      this.claimTimer = window.setTimeout(() => this.claim(), 20 + Math.floor(Math.random() * 60));
    }
  }

  private onChannel(message: ChannelMessage): void {
    if (this.closed || !message || typeof message !== 'object') {
      return;
    }
    if (message.tab === this.tab) {
      return;
    }
    switch (message.type) {
      case 'probe':
        if (this.paused) {
          break;
        }
        if (this.leader) {
          this.post({ type: 'leader', tab: this.tab, snapshot: this.syncSnapshot() });
        } else {
          this.sendOwnFieldRequests();
        }
        break;
      case 'claim':
        if (this.paused) {
          break;
        }
        if (this.leader) {
          if (message.tab < this.tab) {
            this.demote();
          } else {
            this.writeLease();
            this.post({ type: 'leader', tab: this.tab, snapshot: this.syncSnapshot() });
          }
        } else if (!this.readLease() || this.readLease()!.expires <= Date.now()) {
          this.claim();
        }
        break;
      case 'leader':
        if (this.paused || message.tab === this.tab) {
          break;
        }
        if (this.leader) {
          if (message.tab < this.tab) {
            this.demote();
          }
        } else {
          this.applySync(message.snapshot);
        }
        break;
      case 'sync':
        if (!this.leader) {
          this.applySync(message.snapshot);
        }
        break;
      case 'bye':
        if (this.paused) {
          break;
        }
        if (!this.leader) {
          const lease = this.readLease();
          if (lease && lease.tab === message.tab) {
            try {
              localStorage.removeItem(this.leaseKey());
            } catch {
              // ignore
            }
          }
          window.clearTimeout(this.claimTimer);
          this.claimTimer = window.setTimeout(() => this.claim(), 20 + Math.floor(Math.random() * 80));
        }
        break;
      case 'op':
        if (this.leader) {
          this.connection?.sendAction(message.action);
        }
        break;
      case 'media':
        if (this.leader) {
          this.connection?.sendMedia(message.options);
        }
        break;
      case 'refresh':
        if (this.leader) {
          this.connection?.requestState();
        }
        break;
      case 'files-request':
        if (this.leader) {
          this.relayFileRequest(message.requestId, message.tab, message.body);
        }
        break;
      case 'files-response': {
        if (this.leader || message.to !== this.tab) {
          break;
        }
        const pending = this.pendingFileRequests.get(message.requestId);
        if (!pending) {
          break;
        }
        window.clearTimeout(pending.timer);
        this.pendingFileRequests.delete(message.requestId);
        if (message.ok) {
          pending.resolve(message.value ?? {});
        } else {
          pending.reject(new Error(message.error ?? 'request failed'));
        }
        break;
      }
      case 'files-event':
        if (!this.leader) {
          for (const handler of this.filesEventHandlers) {
            handler(message.event);
          }
        }
        break;
      case 'files-abort':
        if (!this.leader) {
          this.rejectFileRequests('connection lost');
        }
        break;
      case 'binary':
        if (this.leader) {
          this.connection?.sendBinary(new Uint8Array(message.data));
        } else {
          for (const handler of this.binaryHandlers) {
            handler(message.data);
          }
        }
        break;
      case 'video-binary':
        if (this.leader) {
          this.connection?.sendVideo(new Uint8Array(message.data));
        } else {
          for (const handler of this.videoHandlers) {
            handler(message.data);
          }
        }
        break;
      case 'video-open':
        if (this.leader) {
          this.connection?.openVideo(message.ask);
        }
        break;
      case 'video-close':
        if (this.leader) {
          this.connection?.closeVideo();
        }
        break;
      case 'speaker':
        if (this.leader) {
          this.connection?.flushSpeaker();
        }
        break;
      case 'sub': {
        const owner = message.owner ?? 'page';
        if (owner !== 'page' && message.fields !== null && message.fields.length === 0) {
          this.fieldRequests.delete(fieldKey(message.tab, owner));
        } else {
          this.setFieldRequest(message.tab, owner, message.fields);
        }
        if (this.leader) {
          this.applyFields();
        }
        break;
      }
      case 'gone':
        this.dropTab(message.tab);
        if (this.leader) {
          this.applyFields();
        }
        break;
      case 'key':
        if (
          this.leader &&
          (message.key !== this.entry.key || !sameAddresses(message.addresses, this.entry.addresses))
        ) {
          this.entry = {
            ...this.entry,
            key: message.key,
            addresses: [...message.addresses],
          };
          this.restartConnection();
        }
        break;
      case 'pause':
        this.applyPaused();
        break;
      case 'resume':
        this.applyResumed();
        break;
      default:
        break;
    }
  }

  private relayFileRequest(
    requestId: number,
    tab: string,
    body: Record<string, unknown>,
  ): void {
    const reply = (
      ok: boolean,
      value?: Record<string, unknown>,
      error?: string,
    ) => {
      this.post({
        type: 'files-response',
        tab: this.tab,
        to: tab,
        requestId,
        ok,
        ...(value !== undefined ? { value } : {}),
        ...(error !== undefined ? { error } : {}),
      });
    };
    const connection = this.connection;
    if (!connection) {
      reply(false, undefined, 'not connected');
      return;
    }
    connection.requestFiles(body).then(
      (value) => reply(true, value),
      (error: unknown) =>
        reply(false, undefined, error instanceof Error ? error.message : String(error)),
    );
  }

  private setFieldRequest(tab: string, owner: string, fields: string[] | null): void {
    const key = fieldKey(tab, owner);
    if (fields === null) {
      this.fieldRequests.set(key, null);
    } else {
      this.fieldRequests.set(key, [...fields]);
    }
  }

  private dropTab(tab: string): void {
    const prefix = `${tab}\u0000`;
    for (const key of this.fieldRequests.keys()) {
      if (key === tab || key.startsWith(prefix)) {
        this.fieldRequests.delete(key);
      }
    }
  }

  private applyFields(): void {
    let effective: string[] | null = null;
    const union: string[] = [];
    let all = this.fieldRequests.size === 0;
    for (const request of this.fieldRequests.values()) {
      if (request === null) {
        all = true;
        break;
      }
      for (const field of request) {
        if (!union.includes(field)) {
          union.push(field);
        }
      }
    }
    if (!all && (union.length > 0 || this.fieldsRequested)) {
      effective = union;
    }
    if (this.sentFields !== undefined && sameFields(effective, this.sentFields)) {
      return;
    }
    this.sentFields = effective;
    this.connection?.subscribeFields(effective);
  }

  private startConnection(): void {
    if (this.paused || !this.canConnect()) {
      return;
    }
    this.connection?.close();
    this.sentFields = undefined;
    const connection = new DeviceConnection(
      this.entry.addresses,
      this.entry.key,
      this.entry.id,
      {
      onStatus: (status) => {
        if (this.connection !== connection) {
          return;
        }
        if (status !== 'open' && this.channel) {
          this.post({ type: 'files-abort', tab: this.tab });
        }
        this.patch({ status, ...(status === 'open' ? { error: null } : {}) });
      },
      onState: (state) => {
        if (this.connection !== connection) {
          return;
        }
        this.applyState(state);
      },
      onDevice: (device) => {
        if (this.connection !== connection) {
          return;
        }
        this.patch({ device });
      },
      onManifest: (manifest) => {
        if (this.connection !== connection) {
          return;
        }
        this.patch({ manifest });
      },
      onError: (message) => {
        if (this.connection !== connection) {
          return;
        }
        this.patch({ error: message });
      },
      onFiles: (event) => {
        if (this.connection !== connection) {
          return;
        }
        for (const handler of this.filesEventHandlers) {
          handler(event);
        }
        if (this.channel) {
          this.post({ type: 'files-event', tab: this.tab, event });
        }
      },
    });
    connection.onBinary((payload) => {
      for (const handler of this.binaryHandlers) {
        handler(payload);
      }
      if (this.channel) {
        this.post({ type: 'binary', tab: this.tab, data: payload.slice(0) });
      }
    });
    connection.onVideoBinary((payload) => {
      for (const handler of this.videoHandlers) {
        handler(payload);
      }
      if (this.channel) {
        this.post({ type: 'video-binary', tab: this.tab, data: payload.slice(0) });
      }
    });
    connection.setServerPauseUntil(this.snapshot.serverPauseUntil);
    this.connection = connection;
    connection.connect();
    this.applyFields();
  }

  private restartConnection(): void {
    if (this.leader && !this.paused && this.canConnect()) {
      this.patch({ status: 'connecting', error: null });
      this.startConnection();
    }
  }

  private applyPaused(): void {
    this.paused = true;
    this.writePaused(true);
    window.clearTimeout(this.claimTimer);
    this.rejectFileRequests('session paused');
    this.connection?.close();
    this.connection = null;
    if (this.leader) {
      this.writeLease();
    }
    if (this.snapshot.status !== 'disconnected' || this.snapshot.error !== null) {
      this.patch({ status: 'disconnected', error: null });
    }
  }

  private applyResumed(): void {
    if (this.closed || !this.paused) {
      return;
    }
    this.paused = false;
    this.writePaused(false);
    if (this.snapshot.status === 'disconnected') {
      this.patch({ status: 'connecting', error: null });
    }
    if (!this.canConnect()) {
      return;
    }
    if (!this.leaseStarted) {
      this.beginLease();
      return;
    }
    const lease = this.readLease();
    if (this.leader) {
      if (lease && lease.tab !== this.tab && lease.expires > Date.now()) {
        this.demote();
        this.startTimer();
        return;
      }
      if (!lease || lease.tab === this.tab || lease.expires <= Date.now()) {
        this.writeLease();
      }
      this.startConnection();
      this.startTimer();
      return;
    }
    this.startTimer();
    if (lease && lease.tab !== this.tab && lease.expires > Date.now()) {
      return;
    }
    this.claim();
  }

  private applyState(state: DeviceState): void {
    const now = Date.now();
    const previousServer = this.snapshot.state?.server;
    const serverPauseUntil = nextServerPauseDeadline(
      state.server,
      previousServer,
      this.snapshot.serverPauseUntil,
      now,
    );
    this.connection?.setServerPauseUntil(serverPauseUntil);
    this.recordSample(state);
    this.patch({ state, error: null, serverPauseUntil });
  }

  private recordSample(state: DeviceState): void {
    this.history.push(sampleOf(state));
  }

  private syncSnapshot(): SyncSnapshot {
    return {
      status: this.snapshot.status,
      device: this.snapshot.device,
      manifest: this.snapshot.manifest,
      state: this.snapshot.state,
      error: this.snapshot.error,
      updatedAt: this.snapshot.updatedAt,
      localPermission: this.snapshot.localPermission,
      serverPauseUntil: this.snapshot.serverPauseUntil,
    };
  }

  private applySync(incoming: SyncSnapshot): void {
    const previous = this.snapshot;
    if (incoming.state) {
      this.recordSample(incoming.state);
    }
    const now = Date.now();
    const incomingServer = incoming.state?.server ?? null;
    const serverPauseUntil =
      !incomingServer || incomingServer.serving || incomingServer.resumeIn <= 0
        ? null
        : (incoming.serverPauseUntil ??
          nextServerPauseDeadline(
            incomingServer,
            previous.state?.server,
            previous.serverPauseUntil,
            now,
          ));
    this.snapshot = {
      status: this.paused ? 'disconnected' : incoming.status,
      device: incoming.device,
      manifest: incoming.manifest,
      state: incoming.state,
      error: this.paused ? null : incoming.error,
      revision: previous.revision + 1,
      updatedAt: incoming.updatedAt,
      localPermission: incoming.localPermission,
      serverPauseUntil,
    };
    for (const listener of this.listeners) {
      listener();
    }
  }

  private patch(partial: Partial<DeviceSnapshot>, broadcast = true): void {
    const previous = this.snapshot;
    this.snapshot = {
      ...previous,
      ...partial,
      revision: previous.revision + 1,
      updatedAt: Date.now(),
    };
    for (const listener of this.listeners) {
      listener();
    }
    if (broadcast && this.channel && this.leader) {
      this.post({ type: 'sync', tab: this.tab, snapshot: this.syncSnapshot() });
    }
  }
}

export function useDeviceSnapshot(session: DeviceSession): DeviceSnapshot {
  return useSyncExternalStore(session.subscribe, session.getSnapshot, session.getSnapshot);
}
