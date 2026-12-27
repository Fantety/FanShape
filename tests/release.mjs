// Offline fixtures for the cross-runner boundary. No network required.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const root = process.cwd();
const targets = ['windows-x64', 'linux-x64', 'macos-arm64', 'macos-x64'];
const work = mkdtempSync(join(tmpdir(), 'fanshape-release-'));
const version = '1.2.3';
const release = (...args) => execFileSync(process.execPath, [join(root, 'scripts/release.mjs'), ...args], { stdio: 'pipe' });
const json = (file, value) => writeFileSync(file, JSON.stringify(value));
try {
  process.chdir(work);
  for (const dir of ['scripts', 'target/cache', 'target/artifacts', 'target/dist/skills/fanshape']) mkdirSync(dir, { recursive: true });
  const occt = { version: '8.0.2', commit: 'fixture', sha256: createHash('sha256').update('source').digest('hex') };
  json('scripts/occt-source.json', occt);
  writeFileSync(`target/cache/OCCT-${occt.version}-source.tar.gz`, 'source');
  writeFileSync(`target/dist/FanShape-${version}-source.zip`, 'project');
  for (const platform of targets) {
    const ext = platform.startsWith('windows') ? 'zip' : 'tar.gz';
    writeFileSync(`target/dist/FanShape-${version}-${platform}-skill.${ext}`, platform);
    json('target/dist/skills/fanshape/manifest.json', { kind:'skill', version, platform, occt });
    release('stage', platform);
    renameSync('target/publish', `target/artifacts/native-${platform}`);
  }
  const asset = `target/artifacts/native-windows-x64/FanShape-${version}-windows-x64-skill.zip`;
  renameSync(asset, 'missing');
  assert.throws(() => release('collect', version), /native-windows-x64/);
  writeFileSync(asset, 'corrupt');
  assert.throws(() => release('collect', version), /native-windows-x64/);
  rmSync(asset);
  renameSync('missing', asset);
  assert.throws(() => release('collect', '1.2.4'), /native-windows-x64/);
  release('collect', version);
  assert.equal(readdirSync('target/release-files').length, 7);
  writeFileSync('target/release-files/unexpected.zip', 'stale');
  assert.throws(() => release('collect', version), /unexpected.zip/);
  console.log('PASS release: four Skill builds, matching sources, inventory and tamper detection');
} finally {
  process.chdir(root);
  if (resolve(work) !== root && basename(work).startsWith('fanshape-release-')) rmSync(work, { recursive: true, force: true });
}
