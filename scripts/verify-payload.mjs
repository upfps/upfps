// Reviewed vendored files, independent of the current checkout's line endings.
// Update the manifest only after reviewing the upstream release and licenses.
import { createHash } from 'node:crypto';
import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const expected = JSON.parse(readFileSync(new URL('./payload-sha256.json', import.meta.url), 'utf8'));
const seen = new Set();
const errors = [];

function visit(path) {
  const file = join(root, path);
  const st = lstatSync(file);
  if (st.isSymbolicLink()) {
    errors.push('Link or junction: ' + path);
  } else if (st.isDirectory()) {
    for (const child of readdirSync(file).sort()) visit(path + '/' + child);
  } else if (!st.isFile() || !Object.hasOwn(expected, path)) {
    errors.push('Unexpected file: ' + path);
  } else {
    seen.add(path);
    const bytes = readFileSync(file);
    const input = /\.(md|txt)$/i.test(path) ? bytes.toString('utf8').replaceAll('\r\n', '\n') : bytes;
    const actual = createHash('sha256').update(input).digest('hex');
    if (actual !== expected[path]) errors.push('SHA-256 mismatch: ' + path + ' (' + actual + ')');
  }
}

visit('src-tauri/binaries');
visit('src/upfps-challenge/QR-LICENSE.txt');
visit('src/upfps-challenge/DIJKSTRA-LICENSE.md');
for (const path of Object.keys(expected)) {
  if (!seen.has(path)) errors.push('Missing file: ' + path);
}
if (errors.length) {
  console.error(errors.join('\n'));
  process.exitCode = 1;
} else {
  console.log('UpFPS: verified ' + seen.size + ' vendored inputs (SHA-256)');
}
