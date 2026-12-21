import { sha256 } from '@noble/hashes/sha2.js';

/** Device identity is `sha256(canonical MAC)` rendered as 64 lowercase hex characters. */

export const MAC_PATTERN = /^[0-9A-F]{2}(?::[0-9A-F]{2}){5}$/;
export const DEVICE_ID_PATTERN = /^[0-9a-f]{64}$/;

function bytesToHex(bytes: Uint8Array): string {
  let hex = '';
  for (const byte of bytes) {
    hex += byte.toString(16).padStart(2, '0');
  }
  return hex;
}

/** Accepts colon-, dash- or bare-separated hex and returns canonical uppercase colon form. */
export function normalizeMac(input: string): string {
  const compact = input.trim().toUpperCase().replace(/[:-]/g, '');
  if (!/^[0-9A-F]{12}$/.test(compact) || compact === '000000000000') {
    throw new Error('invalid MAC address');
  }
  return compact.match(/.{2}/g)!.join(':');
}

export function isCanonicalMac(value: string): boolean {
  return MAC_PATTERN.test(value) && value !== '00:00:00:00:00:00';
}

/** Hashes the canonical MAC text as UTF-8 bytes. */
export function deviceIdFromMac(mac: string): string {
  const canonical = normalizeMac(mac);
  const bytes = Uint8Array.from(canonical, (character) => character.charCodeAt(0));
  return bytesToHex(sha256(bytes));
}

export function isDeviceId(value: string): boolean {
  return DEVICE_ID_PATTERN.test(value);
}

export function verifyDeviceIdentity(mac: string, id: string): boolean {
  if (!isDeviceId(id)) {
    return false;
  }
  try {
    return deviceIdFromMac(mac) === id;
  } catch {
    return false;
  }
}

export function shortDeviceId(id: string): string {
  return id.length >= 12 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id;
}

/** Shared title fallback: never an endpoint; labels and live names win, then the short id. */
export function displayDeviceTitle(
  id: string,
  label?: string,
  name?: string,
): string {
  return label?.trim() || name?.trim() || shortDeviceId(id);
}

