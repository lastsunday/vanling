import {
  certSchema,
  helloSchema,
  scanSchema,
  sessionSchema,
  stateSchema,
  webConfigSchema,
  type Action,
  type Cert,
  type DeviceState,
  type Hello,
  type Scan,
  type WebConfig,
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

async function request(
  path: string,
  init: RequestInit = {},
  auth = true,
  keyOverride?: string,
): Promise<Response> {
  const headers = new Headers(init.headers);
  if (auth) {
    const key = keyOverride ?? getDeviceKey();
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

export async function fetchCert(key?: string): Promise<Cert> {
  const response = await request('/api/v1/cert', {}, true, key);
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

export async function fetchWeb(): Promise<WebConfig> {
  const response = await request('/api/v1/web');
  return webConfigSchema.parse(await response.json());
}

export async function saveWeb(
  web: Pick<WebConfig, 'http' | 'https' | 'redirect'>,
): Promise<void> {
  await request('/api/v1/web', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      http: web.http,
      https: web.https,
      redirect: web.redirect,
    }),
  });
}
