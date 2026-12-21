import { describe, expect, it } from 'vitest';
import {
  displayDeviceTitle,
  deviceIdFromMac,
  isCanonicalMac,
  isDeviceId,
  normalizeMac,
  shortDeviceId,
  verifyDeviceIdentity,
} from '../src/identity';

const DESK_MAC = '02:1F:88:AB:CD:EF';
const DESK_ID = 'c1881f1b74e5019c2f5298241cce608fcc2d5e8ad6e5dc0565a8270725b9eca9';
const OTHER_MAC = 'AA:BB:CC:DD:EE:FF';
const OTHER_ID = '261900fb1113aa4db748173e13abd88ae0faf7536891ee956fea94d58673cbdb';

describe('MAC-derived device identity', () => {
  it('pins sha256(canonical MAC utf-8) as 64 lowercase hex characters', () => {
    expect(deviceIdFromMac(DESK_MAC)).toBe(DESK_ID);
    expect(deviceIdFromMac(OTHER_MAC)).toBe(OTHER_ID);
    expect(isDeviceId(DESK_ID)).toBe(true);
    expect(isDeviceId(OTHER_ID)).toBe(true);
    expect(isDeviceId(DESK_ID.toUpperCase())).toBe(false);
    expect(isDeviceId(`sha256:${DESK_ID}`)).toBe(false);
    expect(isDeviceId(DESK_ID.slice(0, 63))).toBe(false);
  });

  it('canonicalizes colon, dash and bare case variants to uppercase colon MAC', () => {
    expect(normalizeMac('02:1f:88:ab:cd:ef')).toBe(DESK_MAC);
    expect(normalizeMac(' 02-1F-88-AB-CD-EF ')).toBe(DESK_MAC);
    expect(normalizeMac('021f88abcdef')).toBe(DESK_MAC);
    expect(deviceIdFromMac('02-1f-88-ab-cd-ef')).toBe(DESK_ID);
    expect(isCanonicalMac(DESK_MAC)).toBe(true);
    expect(isCanonicalMac('02:1f:88:ab:cd:ef')).toBe(false);
  });

  it('rejects all-zero, malformed and wrong-length MACs', () => {
    expect(() => normalizeMac('00:00:00:00:00:00')).toThrow();
    expect(() => normalizeMac('000000000000')).toThrow();
    expect(() => normalizeMac('02:1F:88:AB:CD')).toThrow();
    expect(() => normalizeMac('02:1F:88:AB:CD:EG')).toThrow();
    expect(() => normalizeMac('02:1F:88:AB:CD:EF:00')).toThrow();
    expect(isCanonicalMac('00:00:00:00:00:00')).toBe(false);
    expect(() => deviceIdFromMac('00:00:00:00:00:00')).toThrow();
  });

  it('verifies a MAC against a stored id and rejects malformed or mismatched pairs', () => {
    expect(verifyDeviceIdentity(DESK_MAC, DESK_ID)).toBe(true);
    expect(verifyDeviceIdentity('02-1f-88-ab-cd-ef', DESK_ID)).toBe(true);
    expect(verifyDeviceIdentity(OTHER_MAC, DESK_ID)).toBe(false);
    expect(verifyDeviceIdentity(DESK_MAC, `addr:${DESK_ID}`)).toBe(false);
    expect(verifyDeviceIdentity('00:00:00:00:00:00', DESK_ID)).toBe(false);
  });

  it('formats a short id and falls back to it only after trimmed label and device name', () => {
    expect(shortDeviceId(DESK_ID)).toBe('c1881f1b…eca9');
    expect(shortDeviceId('short')).toBe('short');
    expect(displayDeviceTitle(DESK_ID, '  Desk  ', 'vanling-cdef')).toBe('Desk');
    expect(displayDeviceTitle(DESK_ID, '   ', '  vanling-cdef  ')).toBe('vanling-cdef');
    expect(displayDeviceTitle(DESK_ID)).toBe('c1881f1b…eca9');
    expect(displayDeviceTitle(DESK_ID, '', '')).toBe('c1881f1b…eca9');
  });
});
