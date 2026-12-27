// Offline fixtures for the cross-runner boundary. No network required.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { stageRuntime } from '../scripts/skill-bin.mjs';

const root = process.cwd();
const targets = ['windows-x64', 'linux-x64', 'macos-arm64', 'macos-x64'];
const work = mkdtempSync(join(tmpdir(), 'fanshape-release-'));
const version = '1.2.3';
const release = (...args) => execFileSync(process.execPath, [join(root, 'scripts/release.mjs'), ...args], { stdio: 'pipe' });
const json = (file, value) => writeFileSync(file, JSON.stringify(value));
function archiveSkill(platform, occt) {
  const windows = platform === 'windows-x64';
  const cli = windows ? 'bin/fanshape.exe' : 'bin/fanshape';
  const dir = `target/${platform}`;
  const skill = join(dir, 'fanshape');
  const lib = windows ? 'forge_occt.dll' : platform === 'linux-x64' ? 'libforge_occt.so' : 'libforge_occt.dylib';
  const paths = [cli, 'SKILL.md', 'LICENSE', 'licenses/cargo.json', 'licenses/LICENSE_LGPL_21.txt',
    'licenses/OCCT_LGPL_EXCEPTION.txt'];
  if (windows) paths.push('bin/VCRUNTIME140.dll');
  paths.push('bin/runtime/libraries.txt', `bin/runtime/bin/${lib}`);
  const files = paths.map(path => {
    const data = path === 'bin/runtime/libraries.txt' ? `${lib}\n` : platform;
    const file = join(skill, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, data);
    return { path, bytes: data.length, sha256: createHash('sha256').update(data).digest('hex') };
  });
  const manifest = { kind:'skill', version, platform, occt, cli, libraries:[lib], files };
  json(join(skill, 'manifest.json'), manifest);
  json('target/dist/skills/fanshape/manifest.json', manifest);
  const archive = resolve(`target/dist/FanShape-${version}-${platform}-skill.${windows ? 'zip' : 'tar.gz'}`);
  if (windows && process.platform !== 'win32') execFileSync('zip', ['-qr', archive, 'fanshape'], { cwd:dir });
  else execFileSync('tar', [windows ? '-acf' : '-czf', archive, 'fanshape'], { cwd:dir });
}
try {
  process.chdir(work);
  for (const dir of ['scripts', 'target/cache', 'target/artifacts', 'target/dist/skills/fanshape']) mkdirSync(dir, { recursive: true });
  const occt = { version: '8.0.2', commit: 'fixture', sha256: createHash('sha256').update('source').digest('hex') };
  json('scripts/occt-source.json', occt);
  writeFileSync(`target/cache/OCCT-${occt.version}-source.tar.gz`, 'source');
  writeFileSync(`target/dist/FanShape-${version}-source.zip`, 'project');
  for (const platform of targets) {
    archiveSkill(platform, occt);
    release('stage', platform);
    renameSync('target/publish', `target/artifacts/native-${platform}`);
  }
  const asset = `target/artifacts/native-windows-x64/FanShape-${version}-windows-x64-skill.zip`;
  renameSync(asset, 'missing');
  assert.throws(() => release('skill-bin', version), /native-windows-x64/);
  assert(!existsSync('target/skill-bin'));
  writeFileSync(asset, 'corrupt');
  assert.throws(() => release('collect', version), /native-windows-x64/);
  rmSync(asset);
  renameSync('missing', asset);
  assert.throws(() => release('collect', '1.2.4'), /native-windows-x64/);
  release('collect', version);
  assert.equal(readdirSync('target/release-files').length, 7);
  release('skill-bin', version);
  assert.deepEqual(readdirSync('target/skill-bin').sort(), [...targets].sort());
  for (const platform of targets) {
    const dir = `target/skill-bin/${platform}`;
    const manifest = JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'));
    assert.equal(manifest.kind, 'runtime');
    assert.equal(manifest.platform, platform);
    assert.equal(manifest.cli, platform === 'windows-x64' ? 'fanshape.exe' : 'fanshape');
    assert.equal(readFileSync(join(dir, manifest.cli), 'utf8'), platform);
    assert(!existsSync(join(dir, 'SKILL.md')));
    if (process.platform !== 'win32' && manifest.cli === 'fanshape') assert(statSync(join(dir, manifest.cli)).mode & 0o111);
    for (const file of manifest.files) {
      assert.equal(createHash('sha256').update(readFileSync(join(dir, file.path))).digest('hex'), file.sha256);
    }
  }
  const linux = 'target/linux-x64/fanshape';
  mkdirSync('target/invalid');
  assert.throws(() => stageRuntime(linux, 'target/invalid', 'macos-arm64', version), /linux-x64/);
  writeFileSync(join(linux, 'bin/fanshape'), 'corrupted');
  assert.throws(() => stageRuntime(linux, 'target/invalid', 'linux-x64', version), /bin\/fanshape/);
  writeFileSync('target/release-files/unexpected.zip', 'stale');
  assert.throws(() => release('collect', version), /unexpected.zip/);
  console.log('PASS release: four Skill archives and repository runtimes, matching sources, inventory and tamper detection');
} finally {
  process.chdir(root);
  if (resolve(work) !== root && basename(work).startsWith('fanshape-release-')) rmSync(work, { recursive: true, force: true });
}
