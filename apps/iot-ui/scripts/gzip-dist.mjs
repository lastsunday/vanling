import { createReadStream, createWriteStream, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { createGzip } from 'node:zlib';
import { pipeline } from 'node:stream/promises';

const root = new URL('../dist/', import.meta.url).pathname;

async function walk(dir) {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) {
      await walk(path);
      continue;
    }
    if (entry.endsWith('.gz')) {
      continue;
    }
    await pipeline(
      createReadStream(path),
      createGzip({ level: 9 }),
      createWriteStream(`${path}.gz`),
    );
    const raw = statSync(path).size;
    const gz = statSync(`${path}.gz`).size;
    console.log(`gzip ${path.slice(root.length)} ${raw} -> ${gz}`);
  }
}

await walk(root);
