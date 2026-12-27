// Rebase just the verified runtime and its notices; the repository supplies the guides.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

export function stageRuntime(skill, bin, platform, version) {
  const manifest = JSON.parse(readFileSync(join(skill, 'manifest.json'), 'utf8'));
  const windows = platform === 'windows-x64';
  const cli = windows ? 'fanshape.exe' : 'fanshape';
  assert.equal(manifest.kind, 'skill');
  assert.equal(manifest.platform, platform);
  assert.equal(manifest.version, version);
  assert.equal(manifest.cli, `bin/${cli}`);
  const libraries = readFileSync(join(skill, 'bin/runtime/libraries.txt'), 'utf8').trim().split(/\r?\n/);
  assert.deepEqual(libraries, manifest.libraries, `Invalid library list for ${platform}`);
  const required = new Set([manifest.cli, 'bin/runtime/libraries.txt', ...libraries.map(lib => `bin/runtime/bin/${lib}`),
    'LICENSE', 'licenses/cargo.json', 'licenses/LICENSE_LGPL_21.txt', 'licenses/OCCT_LGPL_EXCEPTION.txt']);
  if (windows) required.add('bin/VCRUNTIME140.dll');

  const out = join(bin, platform);
  mkdirSync(out);
  const files = [];
  for (const entry of manifest.files) {
    if (!required.delete(entry.path) && !entry.path.startsWith('licenses/')) continue;
    const path = entry.path.replace(/^bin\//, '');
    assert(path.split('/').every(part => /^\w[\w.+-]*$/.test(part)), entry.path);
    const bytes = readFileSync(join(skill, entry.path));
    assert.equal(bytes.length, entry.bytes, entry.path);
    assert.equal(createHash('sha256').update(bytes).digest('hex'), entry.sha256, entry.path);
    const dest = join(out, path);
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, bytes, { flag: 'wx', mode: path === cli && !windows ? 0o755 : 0o644 });
    files.push({ ...entry, path });
  }
  assert.equal(required.size, 0, `Missing ${platform} files: ${[...required].join(', ')}`);
  const runtime = { ...manifest, kind: 'runtime', cli, files };
  writeFileSync(join(out, 'manifest.json'), JSON.stringify(runtime, null, 2) + '\n', { flag: 'wx' });
}
