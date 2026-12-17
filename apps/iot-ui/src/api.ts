import {
  certSchema,
  helloSchema,
  scanSchema,
  sessionSchema,
  stateSchema,
  type Action,
  type Cert,
  type DeviceState,
  type Hello,
  type Scan,
} from './schemas';

const KEY_STORAGE = 'vanling.device-key';

export class Unauthorized extends Error {}
export class Unavailable extends Error {}
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export function getDeviceKey(): string | null {
  return localStorage.getItem(KEY_STORAGE);
}

export function setDeviceKey(key: string | null) {
  if (key) {
    localStorage.setItem(KEY_STORAGE, key);
  } else {
    localStorage.removeItem(KEY_STORAGE);
  }
}

async function request(path: string, init: RequestInit = {}, auth = true): Promise<Response> {
  const headers = new Headers(init.headers);
  if (auth) {
    const key = getDeviceKey();
    if (key) {
      headers.set('X-Device-Key', key);
    }
  }
  const response = await fetch(path, { ...init, headers, cache: 'no-store' });
  if (response.status === 401) {
    throw new Unauthorized('device key refused');
  }
  if (response.status === 503) {
    throw new Unavailable('not ready');
  }
  if (!response.ok) {
    const text = await response.text();
    throw new ApiError(response.status, text || response.statusText);
  }
  return response;
}

export async function hello(): Promise<Hello> {
  const response = await request('/api/v1/hello', {}, false);
  return helloSchema.parse(await response.json());
}

export async function openSession(): Promise<string> {
  const response = await request('/api/v1/session', { method: 'POST' }, false);
  return sessionSchema.parse(await response.json()).key;
}

export async function fetchState(): Promise<DeviceState> {
  const response = await request('/api/v1/state');
  return stateSchema.parse(await response.json());
}

export async function fetchCert(): Promise<Cert> {
  const response = await request('/api/v1/cert');
  return certSchema.parse(await response.json());
}

export async function fetchScan(): Promise<Scan> {
  const response = await request('/api/v1/scan');
  const generation = Number(response.headers.get('X-Scan-Generation') ?? 0);
  return scanSchema.parse({ generation, aps: await response.json() });
}

export async function sendAction(action: Action): Promise<void> {
  await request('/api/v1/action', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(action),
  });
}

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

/** The device's own state stream: one socket per tab, authenticated once. */
export class DeviceStream {
  private socket: WebSocket | null = null;
  private stopped = false;
  private attempt = 0;
  private timer: number | undefined;
  private nextId = 1;
  private latest: DeviceState | null = null;
  private fields: string | null = null;
  private readonly binary = new Set<(payload: ArrayBuffer) => void>();
  private video: WebSocket | null = null;
  private videoWanted = false;
  private videoAttempt = 0;
  private videoAsk: VideoAsk = { video: false, remote: false, fps: 1 };
  private videoTimer: number | undefined;
  private readonly videoBinary = new Set<(payload: ArrayBuffer) => void>();

  constructor(
    private readonly key: string,
    private readonly onState: (state: DeviceState) => void,
    private readonly onOpen: () => void,
    private readonly onRefused: () => void,
    private readonly onLost: () => void,
  ) {}

  connect() {
    this.stopped = false;
    this.open();
  }

  send(action: Action): boolean {
    if (this.socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.socket.send(JSON.stringify({ t: 'op', id: this.nextId++, ...action }));
    return true;
  }

  sendMedia(options: MediaOptions): boolean {
    if (this.socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.socket.send(JSON.stringify({ t: 'media', id: this.nextId++, ...options }));
    return true;
  }

  /** Restricts the state stream to the named groups; `null` subscribes to all of them. */
  subscribe(fields: string | null): boolean {
    this.fields = fields;
    return this.sendSubscription();
  }

  private sendSubscription(): boolean {
    const socket = this.socket;
    if (socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    socket.send(JSON.stringify({ t: 'sub', ...(this.fields === null ? {} : { fields: this.fields }) }));
    return true;
  }

  /** Drops what the device already holds: a pause, a seek, a stop of a file. */
  flushSpeaker(): boolean {
    if (this.socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.socket.send(JSON.stringify({ t: 'speaker', id: this.nextId++ }));
    return true;
  }

  sendBinary(frame: Uint8Array): boolean {
    if (this.socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    this.socket.send(Uint8Array.from(frame));
    return true;
  }

  /** Frames from the device's media lanes; returns the unsubscribe. */
  onBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.binary.add(handler);
    return () => this.binary.delete(handler);
  }

  /** The camera's own connection: a picture never queues in front of a sample. */
  openVideo(ask: VideoAsk) {
    this.videoAsk = ask;
    this.videoWanted = true;
    // A socket that is still connecting sends the freshest ask from `onopen`.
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
    this.video.send(Uint8Array.from(frame));
    return true;
  }

  /** Frames from the camera lane; returns the unsubscribe. */
  onVideoBinary(handler: (payload: ArrayBuffer) => void): () => void {
    this.videoBinary.add(handler);
    return () => this.videoBinary.delete(handler);
  }

  private openVideoSocket() {
    const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
    const socket = new WebSocket(`${scheme}://${window.location.host}/ws/video`);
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
      if (this.video !== socket) {
        return;
      }
      // The lane only acks; the camera itself arrives as binary.
      if (typeof event.data === 'string') {
        return;
      }
      for (const handler of this.videoBinary) {
        handler(event.data as ArrayBuffer);
      }
    };
    socket.onclose = () => {
      // A socket the page already replaced must not orphan its successor.
      if (this.video !== socket) {
        return;
      }
      this.video = null;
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

  private open() {
    const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
    const socket = new WebSocket(`${scheme}://${window.location.host}/ws`);
    socket.binaryType = 'arraybuffer';
    this.socket = socket;
    socket.onopen = () => {
      this.attempt = 0;
      this.latest = null;
      socket.send(JSON.stringify({ t: 'hello', key: this.key }));
      if (this.fields !== null) {
        this.sendSubscription();
      }
      this.onOpen();
    };
    socket.onmessage = (event) => {
      if (typeof event.data !== 'string') {
        for (const handler of this.binary) {
          handler(event.data as ArrayBuffer);
        }
        return;
      }
      try {
        const message = JSON.parse(event.data) as {
          t?: string;
          state?: unknown;
          d?: Record<string, unknown>;
        };
        if (message.t === 'state') {
          const state = stateSchema.parse(message.state);
          this.latest = state;
          this.onState(state);
        } else if (message.t === 'diff' && this.latest !== null) {
          // The device sends only the groups that changed; the page keeps the last full one.
          const state = stateSchema.parse({ ...this.latest, ...message.d });
          this.latest = state;
          this.onState(state);
        }
      } catch {
        // A frame the page does not understand is dropped; the next one is a whole state.
      }
    };
    socket.onclose = (event) => {
      this.socket = null;
      if (event.code === 1008) {
        this.stopped = true;
        this.onRefused();
        return;
      }
      if (this.stopped) {
        return;
      }
      this.onLost();
      const wait = Math.min(400 * 2 ** this.attempt++, 4000);
      this.timer = window.setTimeout(() => this.open(), wait);
    };
    socket.onerror = () => socket.close();
  }
}
