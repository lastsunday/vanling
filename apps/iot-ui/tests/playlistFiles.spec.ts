import { afterEach, describe, expect, it } from 'vitest';
import {
  isAudioFile,
  isAudioName,
  isPickerAbort,
  pickAudioDirectory,
  pickAudioFiles,
  pickedPath,
  supportsDirectoryPicker,
  supportsFilePicker,
} from '../src/playlistFiles';
import { FakeDirectoryHandle, FakeFileHandle } from './playlistFixtures';

const fileHandle = (path: string, content: string) => {
  const parts = path.split('/');
  const name = parts.pop()!;
  const handle = new FakeFileHandle(path, name, new File([content], name));
  return handle;
};

function nestedDirectory(
  root: FakeDirectoryHandle,
): FakeDirectoryHandle {
  const leaf = new FakeDirectoryHandle('root/dir', 'dir', {
    '02.mp3': fileHandle('02.mp3', 'two'),
  });
  root.children.dir = leaf;
  return root;
}

function enablePickers() {
  const originalSecure = Object.getOwnPropertyDescriptor(
    window,
    'isSecureContext',
  );
  Object.defineProperty(window, 'isSecureContext', {
    configurable: true,
    value: true,
  });
  return () => {
    if (originalSecure) {
      Object.defineProperty(window, 'isSecureContext', originalSecure);
    } else {
      delete (window as unknown as Record<string, unknown>).isSecureContext;
    }
    delete (window as unknown as Record<string, unknown>).showOpenFilePicker;
    delete (window as unknown as Record<string, unknown>).showDirectoryPicker;
  };
}

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).showOpenFilePicker;
  delete (window as unknown as Record<string, unknown>).showDirectoryPicker;
});

describe('playlist file pickers', () => {
  it('detects audio by extension, mime and secure context', () => {
    expect(isAudioName('Song.MP3')).toBe(true);
    expect(isAudioName('cover.png')).toBe(false);
    expect(isAudioName('track')).toBe(false);
    expect(
      isAudioFile(new File(['x'], 'blob', { type: 'audio/ogg' })),
    ).toBe(true);
    expect(isAudioFile(new File(['x'], 'notes.txt'))).toBe(false);
    expect(isPickerAbort({ name: 'AbortError' })).toBe(true);
    expect(isPickerAbort(new Error('nope'))).toBe(false);

    const restore = enablePickers();
    try {
      expect(supportsFilePicker()).toBe(false);
      expect(supportsDirectoryPicker()).toBe(false);
      (window as unknown as Record<string, unknown>).showOpenFilePicker =
        async () => [];
      (window as unknown as Record<string, unknown>).showDirectoryPicker =
        async () => {};
      expect(supportsFilePicker()).toBe(true);
      expect(supportsDirectoryPicker()).toBe(true);
      Object.defineProperty(window, 'isSecureContext', {
        configurable: true,
        value: false,
      });
      expect(supportsFilePicker()).toBe(false);
      expect(supportsDirectoryPicker()).toBe(false);
    } finally {
      restore();
    }
  });

  it('picks audio handles sorted by path and counts ignored files', async () => {
    const calls: unknown[] = [];
    (window as unknown as Record<string, unknown>).showOpenFilePicker = async (
      options: unknown,
    ) => {
      calls.push(options);
      return [
        fileHandle('10.mp3', 'ten'),
        fileHandle('cover.png', 'png'),
        fileHandle('2.mp3', 'two'),
      ];
    };
    const picked = await pickAudioFiles();
    expect(calls).toEqual([{ multiple: true }]);
    expect(picked?.ignored).toBe(1);
    expect(picked?.files.map((entry) => pickedPath(entry))).toEqual([
      '2.mp3',
      '10.mp3',
    ]);
    expect(picked?.files[0]?.handle.name).toBe('2.mp3');
    expect(picked?.files[0]?.root).toBeUndefined();

    (window as unknown as Record<string, unknown>).showOpenFilePicker = async () => {
      throw Object.assign(new Error('cancelled'), { name: 'AbortError' });
    };
    expect(await pickAudioFiles()).toBeNull();

    (window as unknown as Record<string, unknown>).showOpenFilePicker = async () => {
      throw new Error('blocked');
    };
    await expect(pickAudioFiles()).rejects.toThrow('blocked');

    delete (window as unknown as Record<string, unknown>).showOpenFilePicker;
    expect(await pickAudioFiles()).toBeNull();
  });

  it('walks picked folders recursively and returns root-relative entries', async () => {
    const root = nestedDirectory(
      new FakeDirectoryHandle('root', 'Music', {
        '3.flac': fileHandle('3.flac', 'three'),
        '1.wav': fileHandle('1.wav', 'one'),
        'readme.txt': fileHandle('readme.txt', 'text'),
        'broken.mp3': new FakeFileHandle(
          'broken',
          'broken.mp3',
          new Error('unreadable'),
        ),
      }),
    );
    let options: unknown;
    (window as unknown as Record<string, unknown>).showDirectoryPicker =
      async (value: unknown) => {
        options = value;
        return root;
      };
    const picked = await pickAudioDirectory();
    expect(options).toEqual({ mode: 'read' });
    expect(picked?.ignored).toBe(2);
    expect(picked?.files.map(pickedPath)).toEqual([
      'Music/1.wav',
      'Music/3.flac',
      'Music/dir/02.mp3',
    ]);
    const nested = picked?.files.find(
      (entry) => entry.root?.relativePath === 'dir/02.mp3',
    );
    expect(nested?.root?.handle.name).toBe('Music');
    expect(nested?.file.name).toBe('02.mp3');

    (window as unknown as Record<string, unknown>).showDirectoryPicker =
      async () => {
        throw Object.assign(new Error('cancelled'), { name: 'AbortError' });
      };
    expect(await pickAudioDirectory()).toBeNull();

    delete (window as unknown as Record<string, unknown>).showDirectoryPicker;
    expect(await pickAudioDirectory()).toBeNull();
  });
});
