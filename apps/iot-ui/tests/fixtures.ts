import type { DeviceEntry } from '../src/devices';
import { deviceIdFromMac } from '../src/identity';
import type { DeviceInfo, DeviceState, Manifest } from '../src/schemas';

export const info: DeviceInfo = {
  name: 'vanling',
  mac: 'AA:BB:CC:DD:EE:FF',
  setup: false,
  fw: 'test',
  chip: 'esp32c6',
  heap: 1_024,
  heapTotal: 2_048,
};

export const state: DeviceState = {
  page: { code: 0, name: 'home' },
  link: {
    phase: 3,
    error: 0,
    ssid: 'lab',
    address: '192.168.1.20',
    mac: 'AA:BB:CC:DD:EE:FF',
    saved: true,
    setup: false,
    channel: 6,
    rssi: -55,
    secured: true,
  },
  roles: [1, 2],
  backed: 31,
  lights: [
    { mode: 0, brightness: 0, hue: 120, saturation: 200, effect: 0, period: 3_000 },
    { mode: 0, brightness: 0, hue: 120, saturation: 200, effect: 0, period: 3_000 },
  ],
  display: { policy: 0, panelPresent: true },
  backlight: 0,
  glow: { scope: 0, pattern: 0, period: 1_000, hue: 0, saturation: 160, peak: 0 },
  audio: 0,
  playback: 0,
  volume: 60,
  muted: false,
  dropped: 0,
  health: {
    heapFree: 1_024,
    heapMin: 1_024,
    clock: 160,
    uptime: 1,
    served: 1,
    actions: 3,
    rxBytes: 3_072,
    txBytes: 512,
    wsSessions: 2,
    wsRxBytes: 2_048,
    wsTxBytes: 1_024,
    wsRxMessages: 34,
    wsTxMessages: 21,
    temperatureC10: 427,
    cpuLoad: 37,
    resetReason: 1,
    crashedBoots: 0,
    stackUsed: 4_780,
    stackTotal: 8_192,
    chipRevisionMajor: 0,
    chipRevisionMinor: 2,
  },
  input: { down: false, x: 0, y: 0 },
  motion: { accel: [0, 0, 1_000], gyro: [0, 0, 0], tilt: [10, -20, 30], valid: true },
  level: 0,
  recordings: [],
  server: {
    serving: true,
    resumeIn: 0,
    http: true,
    https: true,
    redirect: true,
    tls: true,
  },
};

export const manifest: Manifest = {
  api: '/api/v1/manifest',
  version: 1,
  modules: [
    {
      type: 'system',
      instance: 0,
      version: '1.0',
      fields: ['health', 'dropped', 'page', 'server'],
      groups: ['system'],
      actions: ['page', 'settings', 'cert', 'reboot', 'web', 'web-config'],
      assets: [],
    },
    {
      type: 'network',
      instance: 0,
      version: '1.0',
      fields: ['link'],
      groups: ['network'],
      actions: ['network', 'cert'],
      assets: [],
    },
    {
      type: 'display',
      instance: 0,
      version: '1.0',
      fields: ['page', 'roles', 'display'],
      groups: ['display'],
      actions: ['page', 'display'],
      assets: [],
    },
    {
      type: 'lights',
      instance: 0,
      version: '1.0',
      fields: ['roles', 'lights', 'backlight', 'glow'],
      groups: ['rgb'],
      actions: ['light', 'lighting', 'lamp', 'glow'],
      assets: [],
    },
    {
      type: 'motion',
      instance: 0,
      version: '1.0',
      fields: ['motion'],
      groups: ['state'],
      actions: [],
      assets: [],
    },
    {
      type: 'audio',
      instance: 0,
      version: '1.0',
      fields: ['audio', 'level'],
      groups: ['media'],
      actions: ['audio'],
      assets: [],
    },
    {
      type: 'playback',
      instance: 0,
      version: '1.0',
      fields: ['playback', 'muted', 'volume'],
      groups: ['media'],
      actions: ['playback', 'media'],
      assets: [],
    },
    {
      type: 'camera',
      instance: 0,
      version: '1.0',
      fields: ['backed'],
      groups: ['media'],
      actions: ['media'],
      assets: ['/ws/video'],
    },
  ],
};


export const deviceMac = 'AA:BB:CC:DD:EE:FF';
export const deviceId = deviceIdFromMac(deviceMac);

export function makeEntry(overrides: Partial<DeviceEntry> = {}): DeviceEntry {
  const mac = overrides.mac ?? deviceMac;
  const id = overrides.id ?? deviceIdFromMac(mac);
  return {
    id,
    mac,
    addresses: ['http://192.168.1.20'],
    key: 'ABCD2345',
    addedAt: 1,
    ...overrides,
  };
}
