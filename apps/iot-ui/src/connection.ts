import { wsEndpoint } from './endpoint';
import { parseFilesEvent, type FilesEvent } from './fileProtocol';
import { deviceIdFromMac, normalizeMac, verifyDeviceIdentity } from './identity';
import { DEFAULT_RESOURCE_TIER, type ResourceTier } from './media';
import {
  deviceSchema,
  manifestSchema,
  stateSchema,
  type Action,
  type DeviceInfo,
  type DeviceState,
  type Manifest,
} from './schemas';

export type ConnectionStatus = 'connecting' | 'open' | 'lost' | 'refused';

/** Wait for the firmware's reboot grace before the first reconnect attempt. */
const REBOOT_RECONNECT_MS = 600;
/** Absorbs the firmware's one-second resume tick before redialing a known server pause. */
const PAUSE_RESUME_GRACE_MS = 500;
const PROBE_TIMEOUT_MS = 4_000;
/** How long one correlated `files` request may wait before the page gives up. */
export const REQUEST_TIMEOUT_MS = 15_000;

export interface MediaOptions {
  audio?: boolean;
  video?: boolean;
  remote?: boolean;
  videoTier?: ResourceTier;
  remoteTier?: ResourceTier;
  volume?: number;
}

/** What the camera lane streams; repeated on every open so a reconnect lands in the right state. */
export interface VideoAsk {
  video: boolean;
  remote: boolean;
  videoTier: ResourceTier;
  remoteTier: ResourceTier;
  cameraWidth?: number;
  cameraHeight?: number;
  cameraQuality?: number;
  cameraFormat?: 'color' | 'gray';
}

export interface ConnectionCallbacks {
  onStatus: (status: ConnectionStatus) => void;
  onState: (state: DeviceState) => void;
  onDevice: (device: DeviceInfo) => void;
  onManifest: (manifest: Manifest) => void;
  onError: (message: string) => void;
  onFiles?: (event: FilesEvent) => void;
}

/** The socket surface the media bench drives, independent of which session owns the wire. */
export interface MediaBus {
  sendBinary(frame: Uint8Array): boolean;
  sendVideo(frame: Uint8Array): boolean;
  onBinary(handler: (payload: ArrayBuffer) => void): () => void;
  onVideoBinary(handler: (payload: ArrayBuffer) => void): () => void;
  openVideo(ask: VideoAsk): void;
  closeVideo(): void;
  flushSpeaker(): boolean;
  sendMedia(options: MediaOptions): boolean;
}

export interface DeviceProbe {
  mac: string;
  id: string;
  info: DeviceInfo;
}

export type ProbeResult =
  | { ok: true; probe: DeviceProbe }
  | { ok: false; reason: 'refused' | 'unreachable' | 'identity' };

/** Authenticates and reads the device's canonical MAC over WS `hello` + `describe`. */
export function probeDevice(
  address: string,
  key: string,
  expectedId?: string,
): Promise<ProbeResult> {
  return new Promise((resolve) => {
    let settled = false;
    let socket: WebSocket | null = null;
    let describeSent = false;
    const timer = window.setTimeout(
      () => finish({ ok: false, reason: 'unreachable' }),
      PROBE_TIMEOUT_MS,
    );
    const finish = (result: ProbeResult) => {
      if (settled) {
        return;
      }
      settled = true;
      window.clearTimeout(timer);
      const closing = socket;
      socket = null;
      if (closing) {
        closing.onopen = null;
        closing.onmessage = null;
        closing.onclose = null;
        closing.onerror = null;
        try {
          closing.close();
        } catch {
          // already closed
        }
      }
      resolve(result);
    };
    try {
      socket = new WebSocket(wsEndpoint(address, 'control'));
    } catch {
      finish({ ok: false, reason: 'unreachable' });
      return;
    }
    const active = socket;
    active.binaryType = 'arraybuffer';
    active.onopen = () => {
      active.send(JSON.stringify({ t: 'hello', key }));
    };
    active.onmessage = (event) => {
      if (typeof event.data !== 'string') {
        return;
      }
      let message: { t?: string; id?: number; msg?: string; device?: unknown };
      try {
        message = JSON.parse(event.data) as typeof message;
      } catch {
        finish({ ok: false, reason: 'unreachable' });
        return;
      }
      if (message.t === 'err') {
        finish({ ok: false, reason: 'refused' });
        return;
      }
      if (message.t === 'ready') {
        if (!describeSent) {
          describeSent = true;
          active.send(JSON.stringify({ t: 'describe', id: 1 }));
        }
        return;
      }
      if (message.t === 'describe') {
        try {
          const parsed = deviceSchema.parse(message.device);
          const mac = normalizeMac(parsed.mac);
          const id = deviceIdFromMac(mac);
          if (expectedId !== undefined && id !== expectedId) {
            finish({ ok: false, reason: 'identity' });
            return;
          }
          finish({
            ok: true,
            probe: { mac, id, info: { ...parsed, mac } },
          });
        } catch {
          finish({ ok: false, reason: 'identity' });
        }
      }
    };
    active.onclose = (event) => {
      finish({
        ok: false,
        reason: event.code === 1008 ? 'refused' : 'unreachable',
      });
    };
    active.onerror = () => finish({ ok: false, reason: 'unreachable' });
  });
}

/**
 * One control socket to a device, wherever the console is hosted. State, diffs, actions,
 * media and the manifest all ride this lane; the camera gets its own socket so a picture
 * never queues in front of a sample. Addresses are always built from the device, not the page.
 * Every endpoint is checked against the expected MAC-derived id before any state or action
 * crosses the wire.
 */
export class DeviceConnection {
  private readonly addresses: string[];
  private endpointIndex = 0;
  private socket: WebSocket | null = null;
  private stopped = false;
  private attempt = 0;
  private timer: number | undefined;
  private serverPauseUntil: number | null = null;
  private nextId = 1;
  private latest: DeviceState | null = null;
  private pendingState: DeviceState | null = null;
  private verified = false;
  private ready = false;
  private fields: string[] | null = null;
  private readonly binary = new Set<(payload: ArrayBuffer) => void>();
  private readonly pending = new Map<
    number,
    {
      resolve: (body: Record<string, unknown>) => void;
      reject: (error: Error) => void;
      timer: number;
    }
  >();

  private video: WebSocket | null = null;
  private videoWanted = false;
  private videoAttempt = 0;
  private videoAsk: VideoAsk = {
    video: false,
    remote: false,
    videoTier: DEFAULT_RESOURCE_TIER,
    remoteTier: DEFAULT_RESOURCE_TIER,
  };
  private videoTimer: number | undefined;
  private readonly videoBinary = new Set<(payload: ArrayBuffer) => void>();

  constructor(
    addresses: string | readonly string[],
    private readonly key: string,
    private readonly expectedId: string,
    private readonly callbacks: ConnectionCallbacks,
  ) {
    this.addresses = typeof addresses === 'string' ? [addresses] : [...addresses];
  }

  connect() {
    this.stopped = false;
    if (this.holdForPause()) {
      this.callbacks.onStatus('lost');
      return;
    }
    this.open();
  }

  /** Remembers the device's server pause deadline so reconnects wait it out. */
  setServerPauseUntil(until: number | null): void {
    this.serverPauseUntil = until !== null && until > Date.now() ? until : null;
  }

  sendAction(action: Action): boolean {
    if (!this.verified) {
      return false;
    }
    const sent = this.sendJson({ t: 'op', id: this.nextId++, ...action });
    if (sent && action.op === 'system' && action.action === 'reboot') {
      this.restartAfterReboot();
    }
    return sent;
  }

  sendMedia(options: MediaOptions): boolean {
    if (!this.verified) {
      return false;
    }
    return this.sendJson({ t: 'media', id: this.nextId++, ...options });
  }

  /** Restricts the state diffs to the named groups; `null` subscribes to all of them. */
  subscribeFields(fields: string[] | null): boolean {
    this.fields = fields;
    return this.sendSubscription();
  }

  private sendSubscription(): boolean {
    const socket = this.controlSocket();
    if (!socket) {
      return false;
    }
    socket.send(
      JSON.stringify({
        t: 'sub',
        ...(this.fields === null ? {} : { fields: this.fields.join(',') }),
      }),
    );
    return true;
  }

  requestDescribe(): boolean {
    return this.sendJson({ t: 'describe', id: this.nextId++ });
  }

  requestManifest(): boolean {
    return this.sendJson({ t: 'manifest', id: this.nextId++ });
  }

  /** Asks the firmware for a complete state snapshot outside the regular diff stream. */
  requestState(): boolean {
    return this.sendJson({ t: 'state', id: this.nextId++ });
  }

  flushSpeaker(): boolean {
    if (!this.verified) {
      return false;
    }
    return this.sendJson({ t: 'speaker', id: this.nextId++ });
  }

  /** Sends one `files` verb and resolves with the matching `ack.files` body. */
  requestFiles(body: Record<string, unknown>): Promise<Record<string, unknown>> {
    if (!this.verified) {
      return Promise.reject(new Error('not connected'));
    }
    const socket = this.controlSocket();
    if (!socket) {
      return Promise.reject(new Error('not connected'));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        this.pending.delete(id);
        reject(new Error('request timed out'));
      }, REQUEST_TIMEOUT_MS);
      this.pending.set(id, { resolve, reject, timer });
      if (!this.sendJson({ t: 'op', id, op: 'files', ...body })) {
        window.clearTimeout(timer);
        this.pending.delete(id);
        reject(new Error('not connected'));
      }
    });
  }

  private rejectPending(reason: string): void {
    for (const entry of this.pending.values()) {
      window.clearTimeout(entry.timer);
      entry.reject(new Error(reason));
    }
    this.pending.clear();
  }

  sendBinary(frame: Uint8Array): boolean {
    if (!this.verified) {
      return false;
    }
    const socket = this.controlSocket();
    if (!socket) {
      return false;
    }
    socket.send(frame.slice());
    return true;
  }

  onBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.binary.add(handler);
    return () => this.binary.delete(handler);
  }

  openVideo(ask: VideoAsk) {
    this.videoAsk = ask;
    this.videoWanted = true;
    if (!this.verified) {
      return;
    }
    if (this.video === null) {
      this.openVideoSocket();
    } else {
      this.sendVideoMedia(ask);
    }
  }

  closeVideo() {
    this.videoWanted = false;
    window.clearTimeout(this.videoTimer);
    this.video?.close();
    this.video = null;
  }

  sendVideoMedia(ask: VideoAsk): boolean {
    this.videoAsk = ask;
    if (this.video?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.video.send(JSON.stringify({ t: 'media', ...ask }));
    return true;
  }

  sendVideo(frame: Uint8Array): boolean {
    if (!this.verified || this.video?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.video.send(frame.slice());
    return true;
  }

  onVideoBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.videoBinary.add(handler);
    return () => this.videoBinary.delete(handler);
  }

  private controlSocket(): WebSocket | null {
    const socket = this.socket;
    return socket?.readyState === WebSocket.OPEN ? socket : null;
  }

  private sendJson(payload: object): boolean {
    const socket = this.controlSocket();
    if (!socket) {
      return false;
    }
    socket.send(JSON.stringify(payload));
    return true;
  }

  /** Schedules one reconnect at the known pause deadline instead of retrying into a paused server. */
  private holdForPause(): boolean {
    if (this.serverPauseUntil === null) {
      return false;
    }
    const wait = this.serverPauseUntil + PAUSE_RESUME_GRACE_MS - Date.now();
    if (wait <= 0) {
      this.serverPauseUntil = null;
      return false;
    }
    window.clearTimeout(this.timer);
    this.attempt = 0;
    this.timer = window.setTimeout(() => {
      if (!this.stopped) {
        this.serverPauseUntil = null;
        this.open();
      }
    }, wait);
    return true;
  }

  private scheduleRetry(advance: boolean): void {
    if (this.stopped) {
      return;
    }
    if (this.holdForPause()) {
      this.suspendVideo();
      return;
    }
    if (advance) {
      this.advanceEndpoint();
    }
    const wait = Math.min(400 * 2 ** this.attempt++, 4_000);
    this.timer = window.setTimeout(() => {
      if (!this.stopped) {
        this.open();
      }
    }, wait);
  }

  /** Closes the video lane without clearing `videoWanted`, so the post-pause reconnect restores it. */
  private suspendVideo(): void {
    window.clearTimeout(this.videoTimer);
    const video = this.video;
    this.video = null;
    if (!video) {
      return;
    }
    video.onopen = null;
    video.onmessage = null;
    video.onclose = null;
    video.onerror = null;
    video.close();
  }

  private advanceEndpoint(): void {
    if (this.addresses.length > 1) {
      this.endpointIndex = (this.endpointIndex + 1) % this.addresses.length;
    }
  }

  private openVideoSocket() {
    if (!this.verified) {
      return;
    }
    const address = this.addresses[this.endpointIndex % this.addresses.length];
    if (!address) {
      return;
    }
    const socket = new WebSocket(wsEndpoint(address, 'video'));
    socket.binaryType = 'arraybuffer';
    this.video = socket;
    socket.onopen = () => {
      if (this.video !== socket) {
        socket.close();
        return;
      }
      this.videoAttempt = 0;
      socket.send(JSON.stringify({ t: 'hello', key: this.key }));
      socket.send(JSON.stringify({ t: 'media', ...this.videoAsk }));
    };
    socket.onmessage = (event) => {
      if (this.video !== socket || typeof event.data === 'string') {
        return;
      }
      for (const handler of this.videoBinary) {
        handler(event.data as ArrayBuffer);
      }
    };
    socket.onclose = (event) => {
      if (this.video !== socket) {
        return;
      }
      this.video = null;
      if (event.code === 1008) {
        this.videoWanted = false;
        return;
      }
      if (!this.videoWanted || this.stopped || !this.verified) {
        return;
      }
      const wait = Math.min(400 * 2 ** this.videoAttempt++, 4_000);
      this.videoTimer = window.setTimeout(() => this.openVideoSocket(), wait);
    };
    socket.onerror = () => socket.close();
  }

  close() {
    this.stopped = true;
    this.rejectPending('connection closed');
    window.clearTimeout(this.timer);
    this.closeVideo();
    this.socket?.close();
    this.socket = null;
    this.verified = false;
    this.ready = false;
    this.pendingState = null;
    this.serverPauseUntil = null;
  }

  /** Marks the device offline at once and redials once its reboot grace has passed. */
  private restartAfterReboot(): void {
    this.rejectPending('connection lost');
    const socket = this.socket;
    this.socket = null;
    this.verified = false;
    this.ready = false;
    this.pendingState = null;
    window.clearTimeout(this.timer);
    this.attempt = 0;
    this.callbacks.onStatus('lost');
    if (socket) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.onerror = null;
      socket.close();
    }
    this.timer = window.setTimeout(() => {
      if (!this.stopped) {
        this.open();
      }
    }, REBOOT_RECONNECT_MS);
  }

  private rejectIdentity(): void {
    const socket = this.socket;
    if (!socket) {
      return;
    }
    this.rejectPending('device identity mismatch');
    this.socket = null;
    this.verified = false;
    this.ready = false;
    this.pendingState = null;
    this.latest = null;
    socket.onopen = null;
    socket.onmessage = null;
    socket.onclose = null;
    socket.onerror = null;
    socket.close();
    this.callbacks.onError('the device identity does not match the saved ID');
    this.callbacks.onStatus('lost');
    this.scheduleRetry(true);
  }

  private open() {
    this.callbacks.onStatus('connecting');
    const address = this.addresses[this.endpointIndex % this.addresses.length];
    if (!address) {
      this.callbacks.onStatus('lost');
      return;
    }
    let socket: WebSocket;
    try {
      socket = new WebSocket(wsEndpoint(address, 'control'));
    } catch {
      this.callbacks.onStatus('lost');
      this.scheduleRetry(true);
      return;
    }
    socket.binaryType = 'arraybuffer';
    this.socket = socket;
    socket.onopen = () => {
      if (this.socket !== socket) {
        socket.close();
        return;
      }
      this.attempt = 0;
      this.latest = null;
      this.pendingState = null;
      this.verified = false;
      this.ready = false;
      socket.send(JSON.stringify({ t: 'hello', key: this.key }));
      socket.send(JSON.stringify({ t: 'describe', id: this.nextId++ }));
      if (this.fields !== null) {
        this.sendSubscription();
      }
    };
    socket.onmessage = (event) => {
      if (this.socket !== socket) {
        return;
      }
      if (typeof event.data !== 'string') {
        if (this.verified) {
          for (const handler of this.binary) {
            handler(event.data as ArrayBuffer);
          }
        }
        return;
      }
      this.handleText(event.data);
    };
    socket.onclose = (event) => {
      if (this.socket !== socket) {
        return;
      }
      this.rejectPending('connection lost');
      this.socket = null;
      this.verified = false;
      this.ready = false;
      this.pendingState = null;
      if (event.code === 1008) {
        this.stopped = true;
        this.callbacks.onStatus('refused');
        return;
      }
      if (this.stopped) {
        return;
      }
      this.callbacks.onStatus('lost');
      this.scheduleRetry(true);
    };
    socket.onerror = () => socket.close();
  }

  private handleText(text: string) {
    let message: {
      t?: string;
      id?: number;
      state?: unknown;
      d?: Record<string, unknown>;
      device?: unknown;
      manifest?: unknown;
      files?: unknown;
      msg?: string;
      transfer?: unknown;
      event?: unknown;
    };
    try {
      message = JSON.parse(text) as typeof message;
    } catch {
      return;
    }
    if (message.t === 'ready') {
      this.ready = true;
      if (this.verified) {
        this.callbacks.onStatus('open');
      }
      return;
    }
    if (message.t === 'err') {
      const pending =
        message.id !== undefined ? this.pending.get(message.id) : undefined;
      if (pending) {
        window.clearTimeout(pending.timer);
        this.pending.delete(message.id!);
        pending.reject(new Error(message.msg ?? 'request failed'));
        return;
      }
      this.callbacks.onError(message.msg ?? 'device refused the command');
      return;
    }
    if (message.t === 'ack') {
      const pending =
        message.id !== undefined ? this.pending.get(message.id) : undefined;
      if (pending) {
        window.clearTimeout(pending.timer);
        this.pending.delete(message.id!);
        const body = message.files;
        pending.resolve(
          body && typeof body === 'object'
            ? (body as Record<string, unknown>)
            : {},
        );
      }
      return;
    }
    if (message.t === 'files') {
      const event = parseFilesEvent(message);
      if (event) {
        this.callbacks.onFiles?.(event);
      }
      return;
    }
    if (message.t === 'describe' || message.t === 'manifest') {
      if (message.device !== undefined) {
        let device: DeviceInfo;
        try {
          const parsed = deviceSchema.parse(message.device);
          const mac = normalizeMac(parsed.mac);
          if (!verifyDeviceIdentity(mac, this.expectedId)) {
            this.rejectIdentity();
            return;
          }
          device = { ...parsed, mac };
        } catch {
          this.rejectIdentity();
          return;
        }
        this.verified = true;
        this.callbacks.onDevice(device);
        if (this.pendingState) {
          const pending = this.pendingState;
          this.pendingState = null;
          this.latest = pending;
          this.callbacks.onState(pending);
        }
        if (this.ready) {
          this.callbacks.onStatus('open');
        }
        if (this.videoWanted && this.video === null) {
          this.openVideoSocket();
        }
      }
      if (message.manifest !== undefined) {
        try {
          this.callbacks.onManifest(manifestSchema.parse(message.manifest));
        } catch {
          this.callbacks.onError('the device sent a manifest this console cannot read');
        }
      }
      return;
    }
    if (message.t === 'state') {
      let state: DeviceState;
      try {
        state = stateSchema.parse(message.state);
      } catch {
        return;
      }
      if (!this.verified) {
        this.pendingState = state;
        return;
      }
      this.latest = state;
      this.callbacks.onState(state);
      return;
    }
    if (message.t === 'diff' && this.latest !== null) {
      if (!this.verified) {
        return;
      }
      try {
        const state = stateSchema.parse({ ...this.latest, ...message.d });
        this.latest = state;
        this.callbacks.onState(state);
      } catch {
        // Keep the previous full state until the next one reconciles.
      }
    }
  }
}
