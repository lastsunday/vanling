import { z } from 'zod';

export const helloSchema = z.object({
  name: z.string(),
  mac: z.string(),
  setup: z.boolean(),
  key: z.boolean(),
  heap: z.number(),
});

export const sessionSchema = z.object({ key: z.string() });

export const scanRowSchema = z.object({
  ssid: z.string(),
  bssid: z.string(),
  rssi: z.number(),
  bars: z.number(),
  secured: z.boolean(),
  saved: z.boolean(),
});

export const scanSchema = z.object({
  generation: z.number(),
  aps: z.array(scanRowSchema),
});

export const linkSchema = z.object({
  phase: z.number(),
  error: z.number(),
  ssid: z.string(),
  address: z.string().nullable(),
  mac: z.string().nullable(),
  saved: z.boolean(),
  setup: z.boolean(),
});

export const lightSchema = z.object({
  mode: z.number(),
  brightness: z.number(),
  hue: z.number(),
});

export const stateSchema = z.object({
  page: z.object({ code: z.number(), name: z.string() }),
  link: linkSchema,
  lights: z.array(lightSchema),
  backlight: z.number(),
  glow: z.number(),
  audio: z.number(),
  playback: z.number(),
  muted: z.boolean(),
  dropped: z.number(),
});

export type Hello = z.infer<typeof helloSchema>;
export type Scan = z.infer<typeof scanSchema>;
export type ScanRow = z.infer<typeof scanRowSchema>;
export type DeviceState = z.infer<typeof stateSchema>;
export type Link = z.infer<typeof linkSchema>;
export type Light = z.infer<typeof lightSchema>;

export type Action =
  | { op: 'light'; instance: number; action: LightAction }
  | { op: 'lighting'; control: number; pct: number }
  | { op: 'audio'; action: 'start' | 'stop' }
  | { op: 'playback'; action: 'next' }
  | { op: 'playback'; action: 'mute'; muted: boolean }
  | { op: 'page'; path: string }
  | { op: 'settings'; lang?: 'en' | 'zh'; theme?: 'dark' | 'light' }
  | {
      op: 'network';
      action: 'rescan' | 'join' | 'forget' | 'leave';
      ssid?: string;
      password?: string;
    };

export type LightAction =
  | 'toggle'
  | 'cycle'
  | 'step'
  | 'next_color'
  | 'prev_color'
  | 'brightness_up'
  | 'brightness_down'
  | 'next_effect';

export const LIGHTING_CONTROL = {
  glowOff: 1,
  glowPage: 2,
  glowAll: 3,
  period: 4,
  hue: 5,
  peak: 6,
  backlight: 7,
  breath: 8,
  steady: 9,
  cycle: 10,
  aurora: 11,
  candle: 12,
  pulse: 13,
  heartbeat: 14,
  lightning: 15,
  sparkle: 16,
  strobe: 17,
  police: 18,
  sos: 19,
} as const;

export const PHASES = ['off', 'scanning', 'connecting', 'connected', 'failed'] as const;
export const AUDIO_PHASES = ['idle', 'recording', 'stopped'] as const;
export const PLAYBACK_PHASES = ['idle', 'playing'] as const;
export const LIGHT_MODES = ['off', 'breath', 'solid'] as const;
export const GLOW_SCOPES = ['off', 'page', 'all'] as const;
