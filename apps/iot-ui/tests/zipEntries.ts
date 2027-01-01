export interface ZipEntryView {
  name: string;
  flags: number;
  method: number;
  compressedSize: number;
  uncompressedSize: number;
  data: Uint8Array;
}

export interface ZipView {
  entries: ZipEntryView[];
  centralOffset: number;
  endOffset: number;
  view: DataView;
}

export function readZipEntries(bytes: Uint8Array): ZipView {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const decoder = new TextDecoder();
  const entries: ZipEntryView[] = [];
  let at = 0;
  while (at + 30 <= bytes.length && view.getUint32(at, true) === 0x04034b50) {
    const flags = view.getUint16(at + 6, true);
    const method = view.getUint16(at + 8, true);
    const compressedSize = view.getUint32(at + 18, true);
    const uncompressedSize = view.getUint32(at + 22, true);
    const nameLength = view.getUint16(at + 26, true);
    const extraLength = view.getUint16(at + 28, true);
    const name = decoder.decode(bytes.subarray(at + 30, at + 30 + nameLength));
    const dataStart = at + 30 + nameLength + extraLength;
    entries.push({
      name,
      flags,
      method,
      compressedSize,
      uncompressedSize,
      data: bytes.subarray(dataStart, dataStart + compressedSize),
    });
    at = dataStart + compressedSize;
  }
  return {
    entries,
    centralOffset: at,
    endOffset: bytes.length - 22,
    view,
  };
}

export async function zipEntryBytes(entry: ZipEntryView): Promise<Uint8Array> {
  if (entry.method === 0) {
    return entry.data.slice();
  }
  if (entry.method !== 8) {
    throw new Error(`unsupported zip method ${entry.method}`);
  }
  const stream = new DecompressionStream('deflate-raw' as CompressionFormat);
  const writer = stream.writable.getWriter();
  const reader = stream.readable.getReader();
  const pending = (async () => {
    await writer.write(entry.data as unknown as BufferSource);
    await writer.close();
  })();
  pending.catch(() => undefined);
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      break;
    }
    if (value && value.length > 0) {
      chunks.push(value);
      size += value.length;
    }
  }
  await pending;
  const out = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.length;
  }
  return out;
}
