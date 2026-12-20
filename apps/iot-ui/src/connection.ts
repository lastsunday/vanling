import { wsEndpoint } from './endpoint';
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

export interface MediaOptions {
  audio?: boolean;
  video?: boolean;
  remote?: boolean;
  fps?: number;
  volume?: number;
}

/** What the camera lane streams; repeated on every open so a reconnect lands in the right state. */
export interface VideoAsk {
  video: boolean;
  remote: boolean;
  fps: number;
}

export interface ConnectionCallbacks {
  onStatus: (status: ConnectionStatus) => void;
  onState: (state: DeviceState) => void;
  onDevice: (device: DeviceInfo) => void;
  onManifest: (manifest: Manifest) => void;
  onError: (message: string) => void;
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

/** Checks a key over the control socket in one short handshake; no REST call is involved. */
export function verifyKey(address: string, key: string): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    let socket: WebSocket;
    const timer = window.setTimeout(() => finish(false), 4_000);
    const finish = (ok: boolean) => {
      if (settled) {
        return;
      }
      settled = true;
      window.clearTimeout(timer);
      try {
        socket?.close();
      } catch {
        // already closed
      }
      resolve(ok);
    };
    try {
      socket = new WebSocket(wsEndpoint(address, 'control'));
    } catch {
      window.clearTimeout(timer);
      resolve(false);
      return;
    }
    socket.binaryType = 'arraybuffer';
    socket.onopen = () => socket.send(JSON.stringify({ t: 'hello', key }));
    socket.onmessage = (event) => {
      if (typeof event.data !== 'string') {
        return;
      }
      try {
        const message = JSON.parse(event.data) as { t?: string };
        if (message.t === 'ready') {
          finish(true);
        } else if (message.t === 'err') {
          finish(false);
        }
      } catch {
        finish(false);
      }
    };
    socket.onclose = () => finish(false);
    socket.onerror = () => finish(false);
  });
}

/**
 * One control socket to a device, wherever the console is hosted. State, diffs, actions,
 * media and the manifest all ride this lane; the camera gets its own socket so a picture
 * never queues in front of a sample. Addresses are always built from the device, not the page.
 */
export class DeviceConnection {
  private socket: WebSocket | null = null;
  private stopped = false;
  private attempt = 0;
  private timer: number | undefined;
  private nextId = 1;
  private latest: DeviceState | null = null;
  private fields: string[] | null = null;
  private readonly binary = new Set<(payload: ArrayBuffer) => void>();

  private video: WebSocket | null = null;
  private videoWanted = false;
  private videoAttempt = 0;
  private videoAsk: VideoAsk = { video: false, remote: false, fps: 1 };
  private videoTimer: number | undefined;
  private readonly videoBinary = new Set<(payload: ArrayBuffer) => void>();

  constructor(
    private readonly address: string,
    private readonly key: string,
    private readonly callbacks: ConnectionCallbacks,
  ) {}

  connect() {
    this.stopped = false;
    this.open();
  }

  sendAction(action: Action): boolean {
    const sent = this.sendJson({ t: 'op', id: this.nextId++, ...action });
    if (sent && action.op === 'system' && action.action === 'reboot') {
      this.restartAfterReboot();
    }
    return sent;
  }

  sendMedia(options: MediaOptions): boolean {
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

  flushSpeaker(): boolean {
    return this.sendJson({ t: 'speaker', id: this.nextId++ });
  }

  sendBinary(frame: Uint8Array): boolean {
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
    if (this.video?.readyState !== WebSocket.OPEN) {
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

  private openVideoSocket() {
    const socket = new WebSocket(wsEndpoint(this.address, 'video'));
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
      if (!this.videoWanted || this.stopped) {
        return;
      }
      const wait = Math.min(400 * 2 ** this.videoAttempt++, 4_000);
      this.videoTimer = window.setTimeout(() => this.openVideoSocket(), wait);
    };
    socket.onerror = () => socket.close();
  }

  close() {
    this.stopped = true;
    window.clearTimeout(this.timer);
    this.closeVideo();
    this.socket?.close();
    this.socket = null;
  }

  /** Marks the device offline at once and redials once its reboot grace has passed. */
  private restartAfterReboot(): void {
    const socket = this.socket;
    this.socket = null;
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

  private open() {
    this.callbacks.onStatus('connecting');
    const socket = new WebSocket(wsEndpoint(this.address, 'control'));
    socket.binaryType = 'arraybuffer';
    this.socket = socket;
    socket.onopen = () => {
      if (this.socket !== socket) {
        socket.close();
        return;
      }
      this.attempt = 0;
      this.latest = null;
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
        for (const handler of this.binary) {
          handler(event.data as ArrayBuffer);
        }
        return;
      }
      this.handleText(event.data);
    };
    socket.onclose = (event) => {
      if (this.socket !== socket) {
        return;
      }
      this.socket = null;
      if (event.code === 1008) {
        this.stopped = true;
        this.callbacks.onStatus('refused');
        return;
      }
      if (this.stopped) {
        return;
      }
      this.callbacks.onStatus('lost');
      const wait = Math.min(400 * 2 ** this.attempt++, 4_000);
      this.timer = window.setTimeout(() => this.open(), wait);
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
      msg?: string;
    };
    try {
      message = JSON.parse(text) as typeof message;
    } catch {
      return;
    }
    if (message.t === 'ready') {
      this.callbacks.onStatus('open');
      return;
    }
    if (message.t === 'err') {
      this.callbacks.onError(message.msg ?? 'device refused the command');
      return;
    }
    if (message.t === 'describe' || message.t === 'manifest') {
      try {
        if (message.device !== undefined) {
          this.callbacks.onDevice(deviceSchema.parse(message.device));
        }
        if (message.manifest !== undefined) {
          this.callbacks.onManifest(manifestSchema.parse(message.manifest));
        }
      } catch {
        this.callbacks.onError('the device sent a manifest this console cannot read');
      }
      return;
    }
    if (message.t === 'state') {
      try {
        const state = stateSchema.parse(message.state);
        this.latest = state;
        this.callbacks.onState(state);
      } catch {
        // A frame this console cannot read is dropped; the device sends a full state later.
      }
      return;
    }
    if (message.t === 'diff' && this.latest !== null) {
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
