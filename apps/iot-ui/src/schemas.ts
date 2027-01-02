import * as z from 'zod/mini';

export const certSchema = z.object({
  fingerprint: z.string(),
  names: z.array(z.string()),
});

export const deviceSchema = z.object({
  name: z.string(),
  mac: z.string(),
  setup: z.boolean(),
  fw: z.string(),
  chip: z.string(),
  heap: z.number(),
  heapTotal: z.number(),
});

export const helloSchema = z.extend(deviceSchema, {
  key: z._default(z.boolean(), false),
});

export const moduleSchema = z.object({
  type: z.string(),
  instance: z._default(z.int().check(z.gte(0)), 0),
  version: z._default(z.string(), '1.0'),
  fields: z._default(z.array(z.string()), () => []),
  groups: z._default(z.array(z.string()), () => []),
  actions: z._default(z.array(z.string()), () => []),
  assets: z._default(z.array(z.string()), () => []),
});

export const manifestSchema = z.object({
  api: z.string(),
  version: z.number(),
  modules: z.array(moduleSchema),
});

export const sessionSchema = z.object({ key: z.string() });

export const webConfigSchema = z.object({
  http: z.boolean(),
  https: z.boolean(),
  redirect: z.boolean(),
  tls: z._default(z.boolean(), true),
});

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
  address: z.nullable(z.string()),
  mac: z.nullable(z.string()),
  saved: z.boolean(),
  setup: z.boolean(),
  channel: z.nullable(z.number()),
  rssi: z.nullable(z.number()),
  secured: z.nullable(z.boolean()),
});

export const lightSchema = z.object({
  mode: z.number(),
  brightness: z.number(),
  hue: z.number(),
  saturation: z.number(),
  effect: z.number(),
  period: z.number(),
});

export const glowSchema = z.object({
  scope: z.number(),
  pattern: z.number(),
  period: z.number(),
  hue: z.number(),
  saturation: z.number(),
  peak: z.number(),
});

export const healthSchema = z.object({
  heapFree: z.number(),
  heapMin: z.number(),
  clock: z.number(),
  uptime: z.number(),
  served: z.number(),
  // Firmware before the action counter omitted this field; keep older boards connectable.
  actions: z._default(z.number(), 0),
  // Older firmware does not count traffic or WebSocket sessions; show — rather than 0.
  rxBytes: z.optional(z.number()),
  txBytes: z.optional(z.number()),
  wsSessions: z.optional(z.number()),
  wsRxBytes: z.optional(z.number()),
  wsTxBytes: z.optional(z.number()),
  wsRxMessages: z.optional(z.number()),
  wsTxMessages: z.optional(z.number()),
  // Chip diagnostics are absent on older firmware and null when a part cannot measure them.
  temperatureC10: z.optional(z.nullable(z.number())),
  cpuLoad: z.optional(z.nullable(z.number())),
  resetReason: z.optional(z.nullable(z.number())),
  crashedBoots: z.optional(z.nullable(z.number())),
  stackUsed: z.optional(z.nullable(z.number())),
  stackTotal: z.optional(z.nullable(z.number())),
  chipRevisionMajor: z.optional(z.nullable(z.number())),
  chipRevisionMinor: z.optional(z.nullable(z.number())),
});

export const inputSchema = z.object({
  down: z.boolean(),
  x: z.number(),
  y: z.number(),
});

export const motionSchema = z.object({
  accel: z.array(z.number()),
  gyro: z.array(z.number()),
  tilt: z._default(z.array(z.number()), () => [0, 0, 0]),
  valid: z.boolean(),
});

export const displaySchema = z.object({
  policy: z._default(z.number(), 0),
  panelPresent: z._default(z.boolean(), false),
});

export const serverStateSchema = z.object({
  serving: z.boolean(),
  resumeIn: z._default(z.number(), () => 0),
  http: z.boolean(),
  https: z.boolean(),
  redirect: z.boolean(),
  tls: z.boolean(),
});

export const recordingSchema = z.object({
  id: z.int().check(z.gte(0)),
  ms: z.number(),
  bytes: z.number(),
});

export const LOCAL_MEDIA_PHASES = ['idle', 'loading', 'active', 'failed'] as const;
export const LOCAL_MEDIA_ERRORS = [
  'none',
  'unavailable',
  'notFound',
  'unsupported',
  'tooLarge',
  'decode',
  'io',
  'busy',
  'noOutput',
  'invalidText',
] as const;

export const localMediaSchema = z.object({
  kind: z._default(z.number(), 0),
  phase: z._default(z.number(), 0),
  error: z._default(z.number(), 0),
  path: z._default(z.string(), ''),
  paused: z._default(z.boolean(), false),
});

export const envSensorSchema = z.object({
  kind: z.number(),
  address: z.number(),
  state: z.number(),
  temperature_c10: z.optional(z.number()),
  humidity_rh_x10: z.optional(z.number()),
  pressure_pa: z.optional(z.number()),
  raw_adc: z.optional(z.array(z.number())),
});

export const stateSchema = z.object({
  page: z.object({ code: z.number(), name: z.string() }),
  link: linkSchema,
  roles: z.array(z.number()),
  backed: z.number(),
  lights: z.array(lightSchema),
  display: z.optional(displaySchema),
  backlight: z.number(),
  glow: glowSchema,
  audio: z.number(),
  playback: z.number(),
  volume: z.number(),
  muted: z.boolean(),
  dropped: z.number(),
  health: healthSchema,
  input: inputSchema,
  motion: motionSchema,
  level: z.number(),
  recordings: z._default(z.array(recordingSchema), () => []),
  local_media: z._default(localMediaSchema, () => ({
    kind: 0,
    phase: 0,
    error: 0,
    path: '',
    paused: false,
  })),
  // Older firmware did not publish the server group; hide the server card rather than guess.
  server: z.optional(serverStateSchema),
  env_availability: z._default(z.number(), () => 0),
  clock_availability: z._default(z.number(), () => 0),
  clock_write: z._default(z.number(), () => 0),
  sntp_server: z._default(z.string(), () => 'pool.ntp.org'),
  sntp_sync: z._default(z.number(), () => 0),
  timezone_minutes: z._default(z.number(), () => 480),
  log_enabled: z._default(z.boolean(), () => true),
  log_flush_secs: z._default(z.number(), () => 30),
  log_segment_bytes: z._default(z.number(), () => 512 * 1024),
  log_total_bytes: z._default(z.number(), () => 2 * 1024 * 1024),
  log_retention_days: z._default(z.number(), () => 30),
  clock_year: z._default(z.number(), () => 0),
  clock_month: z._default(z.number(), () => 0),
  clock_date: z._default(z.number(), () => 0),
  clock_hour: z._default(z.number(), () => 0),
  clock_minute: z._default(z.number(), () => 0),
  clock_second: z._default(z.number(), () => 0),
  pcf_config: z._default(
    z.array(z.array(z.number())),
    () => Array.from({ length: 8 }, () => [0, 0, 0, 0]),
  ),
  env_sensors: z._default(z.array(envSensorSchema), () => []),
});

export type DeviceInfo = z.infer<typeof deviceSchema>;
export type Hello = z.infer<typeof helloSchema>;
export type Manifest = z.infer<typeof manifestSchema>;
export type ManifestModule = z.infer<typeof moduleSchema>;
export type Cert = z.infer<typeof certSchema>;
export type WebConfig = z.infer<typeof webConfigSchema>;
export type Scan = z.infer<typeof scanSchema>;
export type ScanRow = z.infer<typeof scanRowSchema>;
export type DeviceState = z.infer<typeof stateSchema>;
export type Link = z.infer<typeof linkSchema>;
export type Light = z.infer<typeof lightSchema>;
export type Glow = z.infer<typeof glowSchema>;
export type Health = z.infer<typeof healthSchema>;
export type Input = z.infer<typeof inputSchema>;
export type Motion = z.infer<typeof motionSchema>;
export type Recording = z.infer<typeof recordingSchema>;
export type EnvSensor = z.infer<typeof envSensorSchema>;
export type ServerState = z.infer<typeof serverStateSchema>;
export type DisplayState = z.infer<typeof displaySchema>;
export type LocalMedia = z.infer<typeof localMediaSchema>;

export const PROMPT_TONES = ['tap', 'notice', 'warn', 'error', 'rise'] as const;
export type PromptTone = (typeof PROMPT_TONES)[number];

export type Action =
  | { op: 'light'; instance: number; action: LightAction }
  | { op: 'lighting'; control: number; pct: number }
  | {
      op: 'lamp';
      instance: number;
      mode: 'off' | 'solid' | 'breath';
      brightness: number;
      hue: number;
      saturation: number;
      period: number;
      effect: number;
    }
  | {
      op: 'glow';
      scope: number;
      pattern: number;
      period: number;
      hue: number;
      saturation: number;
      peak: number;
    }
  | { op: 'audio'; action: 'start' | 'stop' }
  | { op: 'recording'; action: 'start' | 'stop' }
  | { op: 'recording'; action: 'refresh' }
  | { op: 'recording'; action: 'stopPlay' }
  | { op: 'recording'; action: 'delete' | 'download' | 'play'; id: number }
  | { op: 'playback'; action: 'play'; sound: PromptTone }
  | { op: 'playback'; action: 'mute'; muted: boolean }
  | { op: 'page'; path: string }
  | { op: 'settings'; lang?: 'en' | 'zh'; theme?: 'dark' | 'light' }
  | { op: 'cert'; action: 'names'; names: string }
  | { op: 'cert'; action: 'regenerate' }
  | { op: 'display'; action: 'policy'; policy: DisplayPolicyName }
  | { op: 'system'; action: 'reboot' }
  | {
      op: 'clock';
      year: number;
      month: number;
      date: number;
      hour: number;
      minute: number;
      second: number;
    }
  | { op: 'timezone'; minutes: number }
  | { op: 'sntp'; server: string }
  | { op: 'sntp-sync' }
  | { op: 'pcf-channel'; address: number; channel: number; kind: number }
  | { op: 'pcf-preset'; address: number; preset: number }
  | {
      op: 'log-config';
      enabled: boolean;
      flush_secs: number;
      segment_bytes: number;
      total_bytes: number;
      retention_days: number;
    }
  | { op: 'web'; action: 'config'; http: boolean; https: boolean; redirect: boolean }
  | { op: 'web'; action: 'serve' | 'pause' | 'stop' }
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
  saturation: 20,
} as const;

export const PHASES = ['off', 'scanning', 'connecting', 'connected', 'failed'] as const;
export const AUDIO_PHASES = ['idle', 'recording', 'stopped'] as const;
export const PLAYBACK_PHASES = ['idle', 'playing'] as const;
export const LIGHT_MODES = ['off', 'breath', 'solid'] as const;
export const GLOW_SCOPES = ['off', 'page', 'all'] as const;
export const DISPLAY_POLICIES = ['sync', 'remoteOnly'] as const;
export type DisplayPolicyName = (typeof DISPLAY_POLICIES)[number];

/** Effect codes 0..11, in the order the firmware's `EFFECTS` list walks. */
export const EFFECT_NAMES = [
  'steady',
  'breath',
  'cycle',
  'aurora',
  'candle',
  'pulse',
  'heartbeat',
  'lightning',
  'sparkle',
  'strobe',
  'police',
  'sos',
] as const;
export const EFFECT_STEADY = 0;

export const ROLE_ABSENT = 0;
export const ROLE_SCREEN = 1;
export const ROLE_LAMP = 2;

export const BACKED = {
  motion: 1,
  audio: 2,
  playback: 4,
  camera: 8,
  network: 16,
  recording: 32,
  files: 64,
} as const;
