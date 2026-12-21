import { beforeEach, describe, expect, it } from 'vitest';
import { deviceStore, normalizeKey, validKey } from '../src/devices';
import { deviceIdFromMac, normalizeMac } from '../src/identity';

const mac = 'AA:BB:CC:DD:EE:FF';
const id = deviceIdFromMac(mac);

beforeEach(() => {
  localStorage.clear();
  deviceStore.reload();
});

describe('the browser device list', () => {
  it('adds a verified entry keyed by the MAC hash and rejects malformed keys or MACs', () => {
    const entry = deviceStore.add('192.168.1.20/', 'abcd2345', { mac: 'aa-bb-cc-dd-ee-ff' }, ' Desk ');
    expect(entry.id).toBe(id);
    expect(entry.mac).toBe(mac);
    expect(entry.addresses).toEqual(['http://192.168.1.20']);
    expect(entry.key).toBe('ABCD2345');
    expect(entry.label).toBe('Desk');
    expect(validKey(normalizeKey('abcd2345'))).toBe(true);
    expect(validKey('abcd234')).toBe(false);
    expect(validKey('ABC01890')).toBe(false);
    expect(() => deviceStore.add('192.168.1.21', 'NOPE', { mac })).toThrow();
    expect(() => deviceStore.add('192.168.1.21', 'ABCD2345', { mac: '00:00:00:00:00:00' })).toThrow();
    expect(normalizeMac('aa:bb:cc:dd:ee:ff')).toBe(mac);
  });

  it('keeps one record per MAC and merges its endpoints', () => {
    deviceStore.add('http://192.168.1.20', 'ABCD2345', { mac }, 'Desk');
    const merged = deviceStore.add('http://192.168.1.21/', 'WXYZ2345', { mac }, '   ');
    expect(merged.id).toBe(id);
    expect(merged.addresses).toEqual(['http://192.168.1.21', 'http://192.168.1.20']);
    expect(merged.key).toBe('WXYZ2345');
    expect(merged.label).toBeUndefined();
    expect(deviceStore.getSnapshot()).toHaveLength(1);

    const reordered = deviceStore.add('http://192.168.1.20/', 'QRST2345', { mac }, 'Lab');
    expect(reordered.mac).toBe(mac);
    expect(reordered.addresses).toEqual(['http://192.168.1.20', 'http://192.168.1.21']);
    expect(deviceStore.get(id)?.label).toBe('Lab');
    const saved = JSON.parse(localStorage.getItem('vanling.devices') ?? '[]') as Array<{
      id: string;
      label?: string;
      key?: string;
      mac?: string;
    }>;
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({ id, mac, key: 'QRST2345', label: 'Lab' });
  });

  it('updates one device in place, removes endpoints without dropping it, and removes the record', () => {
    deviceStore.add('http://192.168.1.20', 'ABCD2345', { mac }, 'One');
    deviceStore.addAddress(id, 'http://192.168.1.21');
    expect(deviceStore.get(id)?.addresses).toEqual(['http://192.168.1.21', 'http://192.168.1.20']);
    expect(deviceStore.removeAddress(id, 'http://192.168.1.20')).toBe(true);
    expect(deviceStore.get(id)?.addresses).toEqual(['http://192.168.1.21']);
    expect(deviceStore.removeAddress(id, 'http://192.168.1.21')).toBe(false);
    expect(deviceStore.get(id)).toBeDefined();

    deviceStore.update(id, { key: 'QRST2345', label: '' });
    expect(deviceStore.get(id)).toMatchObject({ key: 'QRST2345', addresses: ['http://192.168.1.21'] });
    expect(deviceStore.get(id)?.label).toBeUndefined();
    expect(() => deviceStore.update(id, { key: 'bad' })).toThrow();
    deviceStore.remove(id);
    expect(deviceStore.get(id)).toBeUndefined();
    expect(deviceStore.getSnapshot()).toHaveLength(0);
  });

  it('moves an endpoint to a newly added device when another verified MAC claims it', () => {
    const otherMac = '11:22:33:44:55:66';
    const otherId = deviceIdFromMac(otherMac);
    deviceStore.add('http://192.168.1.20', 'ABCD2345', { mac });
    deviceStore.addAddress(id, 'http://192.168.1.21');
    const other = deviceStore.add('http://192.168.1.21/', 'WXYZ2345', { mac: otherMac });
    expect(other.id).toBe(otherId);
    expect(deviceStore.get(id)?.addresses).toEqual(['http://192.168.1.20']);
    expect(deviceStore.get(otherId)?.addresses).toEqual(['http://192.168.1.21']);
  });

  it('skips malformed rows, mismatched identities, duplicates and entries without endpoints', () => {
    const otherMac = '11:22:33:44:55:66';
    const otherId = deviceIdFromMac(otherMac);
    localStorage.setItem(
      'vanling.devices',
      JSON.stringify([
        { id, mac: 'aa-bb-cc-dd-ee-ff', addresses: ['192.168.1.20/'], key: 'abcd2345', addedAt: 5, label: 'Desk' },
        { id, mac, addresses: ['192.168.1.22'], key: 'WXYZ2345', addedAt: 6 },
        { id: otherId, mac, addresses: ['192.168.1.23'], key: 'WXYZ2345' },
        { id: 'addr:http://192.168.1.20', mac: otherMac, addresses: ['192.168.1.20'], key: 'WXYZ2345' },
        { id: otherId, mac: otherMac, addresses: ['ftp://bad'], key: 'WXYZ2345' },
        'nope',
        { id: otherId, mac: otherMac, addresses: ['192.168.1.21'], key: 'WXYZ2345', addedAt: 9 },
      ]),
    );
    deviceStore.reload();
    const entries = deviceStore.getSnapshot();
    expect(entries).toHaveLength(2);
    expect(entries[0]).toEqual({
      id,
      mac,
      addresses: ['http://192.168.1.20'],
      key: 'ABCD2345',
      addedAt: 5,
      label: 'Desk',
    });
    expect(entries[1]).toMatchObject({
      id: otherId,
      mac: otherMac,
      addresses: ['http://192.168.1.21'],
      key: 'WXYZ2345',
    });
  });

  it('reorders entries by adjacent moves and drag targets, persisting the order', () => {
    const one = deviceStore.add('http://192.168.1.20', 'ABCD2345', { mac: 'AA:BB:CC:DD:EE:01' }, 'One');
    const two = deviceStore.add('http://192.168.1.21', 'WXYZ2345', { mac: 'AA:BB:CC:DD:EE:02' }, 'Two');
    const three = deviceStore.add('http://192.168.1.22', 'QRST2345', { mac: 'AA:BB:CC:DD:EE:03' }, 'Three');
    const ids = () => deviceStore.getSnapshot().map((entry) => entry.id);

    deviceStore.move(three.id, -1);
    expect(ids()).toEqual([one.id, three.id, two.id]);
    deviceStore.place(one.id, two.id);
    expect(ids()).toEqual([three.id, two.id, one.id]);

    const persisted = JSON.parse(localStorage.getItem('vanling.devices') ?? '[]') as Array<{ id: string }>;
    expect(persisted.map((entry) => entry.id)).toEqual(ids());

    deviceStore.move(one.id, 1);
    deviceStore.move(two.id, 0);
    deviceStore.move('missing', 1);
    deviceStore.move('ftp://bad', 1);
    deviceStore.place(two.id, two.id);
    deviceStore.place(two.id, 'missing');
    expect(ids()).toEqual([three.id, two.id, one.id]);

    deviceStore.reload();
    expect(ids()).toEqual([three.id, two.id, one.id]);
  });
});
