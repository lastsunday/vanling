import { beforeEach, describe, expect, it } from 'vitest';
import { deviceStore, normalizeKey, validKey } from '../src/devices';

beforeEach(() => {
  localStorage.clear();
  deviceStore.reload();
});

describe('the browser device list', () => {
  it('adds a normalized entry and rejects malformed keys', () => {
    const entry = deviceStore.add('192.168.1.20/', 'abcd2345', ' Desk ');
    expect(entry.address).toBe('http://192.168.1.20');
    expect(entry.key).toBe('ABCD2345');
    expect(entry.label).toBe('Desk');
    expect(validKey(normalizeKey('abcd2345'))).toBe(true);
    expect(validKey('abcd234')).toBe(false);
    expect(validKey('ABC01890')).toBe(false);
    expect(() => deviceStore.add('192.168.1.21', 'NOPE')).toThrow();
  });

  it('clears a label when an existing device is saved with an empty one', () => {
    deviceStore.add('http://192.168.1.20', 'ABCD2345', 'Desk');
    const updated = deviceStore.add('192.168.1.20/', 'WXYZ2345', '   ');
    expect(updated).toMatchObject({ address: 'http://192.168.1.20', key: 'WXYZ2345' });
    expect(updated.label).toBeUndefined();
    expect(deviceStore.get('http://192.168.1.20')?.label).toBeUndefined();
    const saved = JSON.parse(localStorage.getItem('vanling.devices') ?? '[]') as Array<{
      label?: string;
      key?: string;
    }>;
    expect(saved[0]?.label).toBeUndefined();
    expect(saved[0]?.key).toBe('WXYZ2345');
  });

  it('updates one device in place and removes it', () => {
    deviceStore.add('http://192.168.1.20', 'ABCD2345', 'One');
    deviceStore.add('http://192.168.1.21', 'WXYZ2345');
    deviceStore.update('192.168.1.20/', { key: 'QRST2345', label: '' });
    expect(deviceStore.get('192.168.1.20')).toMatchObject({ key: 'QRST2345' });
    expect(deviceStore.get('192.168.1.20')?.label).toBeUndefined();
    expect(() => deviceStore.update('192.168.1.20', { key: 'bad' })).toThrow();
    deviceStore.remove('http://192.168.1.20');
    expect(deviceStore.get('http://192.168.1.20')).toBeUndefined();
    expect(deviceStore.getSnapshot()).toHaveLength(1);
  });

  it('skips malformed rows, duplicates and entries with bad addresses when reading storage', () => {
    localStorage.setItem(
      'vanling.devices',
      JSON.stringify([
        { address: '192.168.1.20', key: 'abcd2345', addedAt: 5, label: 'Desk' },
        { address: 'http://192.168.1.20/', key: 'WXYZ2345' },
        'nope',
        { address: 'ftp://bad', key: 'ABCD2345' },
        { address: 'http://192.168.1.21', key: 'WXYZ2345', addedAt: 9 },
      ]),
    );
    deviceStore.reload();
    const entries = deviceStore.getSnapshot();
    expect(entries).toHaveLength(2);
    expect(entries[0]).toEqual({
      address: 'http://192.168.1.20',
      key: 'ABCD2345',
      addedAt: 5,
      label: 'Desk',
    });
    expect(entries[1]?.key).toBe('WXYZ2345');
  });

  it('reorders entries by adjacent moves and drag targets, persisting the order', () => {
    const one = deviceStore.add('http://192.168.1.20', 'ABCD2345', 'One');
    const two = deviceStore.add('http://192.168.1.21', 'WXYZ2345', 'Two');
    const three = deviceStore.add('http://192.168.1.22', 'QRST2345', 'Three');
    const addresses = () => deviceStore.getSnapshot().map((entry) => entry.address);

    deviceStore.move(three.address, -1);
    expect(addresses()).toEqual([one.address, three.address, two.address]);
    deviceStore.place(one.address, two.address);
    expect(addresses()).toEqual([three.address, two.address, one.address]);

    const persisted = JSON.parse(localStorage.getItem('vanling.devices') ?? '[]') as Array<{
      address: string;
    }>;
    expect(persisted.map((entry) => entry.address)).toEqual(addresses());

    deviceStore.move(one.address, 1);
    deviceStore.move(two.address, 0);
    deviceStore.move('http://192.168.1.23', 1);
    deviceStore.move('ftp://bad', 1);
    deviceStore.place('http://192.168.1.21', 'http://192.168.1.21');
    deviceStore.place('http://192.168.1.21', 'ftp://bad');
    expect(addresses()).toEqual([three.address, two.address, one.address]);

    deviceStore.reload();
    expect(addresses()).toEqual([three.address, two.address, one.address]);
  });
});
