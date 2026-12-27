// Only transfer explicitly expected artifacts across the build/publish boundary.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { stageRuntime } from './skill-bin.mjs';

const json = path => JSON.parse(readFileSync(path, 'utf8'));
const targets = ['windows-x64', 'linux-x64', 'macos-arm64', 'macos-x64'];
const occt = json('scripts/occt-source.json');
const release = 'target/release-files';
const hash = path => createHash('sha256').update(readFileSync(path)).digest('hex');
const sums = (dir, files) => [...files].sort().map(name => `${hash(join(dir, name))}  ${name}\n`).join('');
function skillArchive(platform, version) {
  assert(targets.includes(platform));
  const ext = platform.startsWith('windows') ? 'zip' : 'tar.gz';
  return `FanShape-${version}-${platform}-skill.${ext}`;
}
function filesFor(platform, version) {
  const files = [skillArchive(platform, version)];
  if (platform === 'linux-x64') files.push(`FanShape-${version}-source.zip`, `OCCT-${occt.version}-source.tar.gz`);
  return files;
}
function stage(platform) {
  const manifest = json('target/dist/skills/fanshape/manifest.json');
  assert.equal(manifest.kind, 'skill');
  assert.equal(manifest.platform, platform);
  assert.equal(manifest.occt.commit, occt.commit, 'Only pinned source builds may be published');
  assert.equal(manifest.occt.sha256, occt.sha256);
  const out = 'target/publish';
  mkdirSync(out, { recursive: true });
  assert.match(manifest.version, /^\d+\.\d+\.\d+$/);
  const files = filesFor(platform, manifest.version);
  assert(readdirSync(out).every(name => name === 'SHA256SUMS' || files.includes(name)), `Stale files in ${out}`);
  for (const file of files) {
    const source = file.startsWith('OCCT-') ? 'target/cache' : 'target/dist';
    copyFileSync(join(source, file), join(out, file));
  }
  writeFileSync(join(out, 'SHA256SUMS'), sums(out, files));
}
function collect(version) {
  mkdirSync(release, { recursive: true });
  const assets = [];
  for (const platform of targets) {
    const dir = `target/artifacts/native-${platform}`;
    const files = filesFor(platform, version);
    assert.deepEqual(readdirSync(dir).sort(), [...files, 'SHA256SUMS'].sort(), dir);
    assert.equal(readFileSync(join(dir, 'SHA256SUMS'), 'utf8'), sums(dir, files), dir);
    for (const file of files) {
      copyFileSync(join(dir, file), join(release, file));
      assets.push(file);
    }
  }
  assert.equal(hash(join(release, `OCCT-${occt.version}-source.tar.gz`)), occt.sha256);
  writeFileSync(join(release, 'SHA256SUMS'), sums(release, assets));
  assert.deepEqual(readdirSync(release).sort(), [...assets, 'SHA256SUMS'].sort());
}

function assembleRuntimes(version) {
  const bin = 'target/skill-bin';
  mkdirSync(bin); // Never overlay an earlier build.
  for (const platform of targets) {
    const archive = join(release, skillArchive(platform, version));
    const unpack = `target/unpack-${platform}`;
    mkdirSync(unpack);
    if (archive.endsWith('.zip') && process.platform !== 'win32') {
      execFileSync('unzip', ['-q', archive, '-d', unpack]);
    } else {
      execFileSync('tar', ['-xf', archive, '-C', unpack]);
    }
    stageRuntime(join(unpack, 'fanshape'), bin, platform, version);
  }
}

const [action, value] = process.argv.slice(2);
if (action === 'stage') stage(value);
else if (action === 'collect' || action === 'skill-bin') {
  assert.match(value, /^\d+\.\d+\.\d+$/);
  collect(value);
  if (action === 'skill-bin') assembleRuntimes(value);
} else throw new Error('Expected stage <platform>, collect <version> or skill-bin <version>');
