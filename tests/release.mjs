// Offline fixtures for the cross-runner boundary. Nothing here invokes npm or the network.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { publishVerified } from '../scripts/release.mjs';

const root = process.cwd();
const targets = JSON.parse(readFileSync('npm/platforms.json', 'utf8'));
const work = mkdtempSync(join(tmpdir(), 'induforge-release-'));
const version = '1.2.3';
const entry = 'induforge-mcp';
const source = 'induforge-occt-source';
const native = Object.values(targets).map(target => `${entry}-${target}`);
const release = (...args) => execFileSync(process.execPath, [join(root, 'scripts/release.mjs'), ...args], { stdio: 'pipe' });
const json = (file, value) => writeFileSync(file, JSON.stringify(value));
const pack = (name, fields) => {
  json('package/package.json', { name, version, ...fields });
  execFileSync('tar', ['-czf', `target/dist/${name}-${version}.tgz`, 'package/package.json']);
};
try {
  process.chdir(work);
  for (const dir of ['scripts', 'npm', 'package', 'target/artifacts', 'target/dist/skills/induforge']) mkdirSync(dir, { recursive: true });
  copyFileSync(join(root, 'npm/platforms.json'), 'npm/platforms.json');
  const occt = { version: '8.0.2', commit: 'fixture', sha256: createHash('sha256').update('source').digest('hex') };
  json('scripts/occt-source.json', occt);
  writeFileSync(`target/dist/OCCT-${occt.version}-source.tar.gz`, 'source');
  writeFileSync(`target/dist/InduForge-${version}-source.zip`, 'project');
  pack(source, {});
  pack(entry, { optionalDependencies: Object.fromEntries(native.map(name => [name, version])) });
  for (const [platform, target] of Object.entries(targets)) {
    const ext = platform.startsWith('windows') ? 'zip' : 'tar.gz';
    for (const kind of ['', '-skill']) writeFileSync(`target/dist/InduForge-${version}-${platform}${kind}.${ext}`, platform);
    const [os, cpu] = target.split('-');
    pack(`${entry}-${target}`, { os: [os], cpu: [cpu], ...(os === 'linux' && { libc: ['glibc'] }) });
    json('target/dist/skills/induforge/manifest.json', { version, platform, occt });
    release('stage', platform);
    renameSync('target/publish', `target/artifacts/native-${platform}`);
  }
  const asset = `target/artifacts/native-windows-x64/InduForge-${version}-windows-x64.zip`;
  renameSync(asset, 'missing');
  assert.throws(() => release('collect', version), /native-windows-x64/);
  writeFileSync(asset, 'corrupt');
  assert.throws(() => release('collect', version), /native-windows-x64/);
  rmSync(asset);
  renameSync('missing', asset);
  assert.throws(() => release('collect', '1.2.4'), /native-windows-x64/);
  release('collect', version);
  assert.equal(readdirSync('target/release-files').length, 11);
  assert.equal(readdirSync('target/npm-files').length, 6);

  const uploaded = [];
  const registry = new Map([[entry, 'conflict']]);
  const get = async url => {
    const name = new URL(url).pathname.split('/')[1];
    return registry.has(name) ? Response.json({ dist: { integrity: registry.get(name) } }) : new Response(null, { status: 404 });
  };
  const upload = file => {
    const name = basename(file, `-${version}.tgz`);
    assert(!registry.has(name));
    uploaded.push(name);
    registry.set(name, `sha512-${createHash('sha512').update(readFileSync(file)).digest('base64')}`);
  };
  await assert.rejects(publishVerified(version, get, upload), /Refusing conflicting package/);
  assert.equal(uploaded.length, 0, 'preflight must catch conflicts even in the last package');
  registry.clear();
  await assert.rejects(publishVerified(version, get, file => {
    if (uploaded.length === 2) throw new Error('interrupted');
    upload(file);
  }), /interrupted/);
  await publishVerified(version, get, upload);
  await publishVerified(version, get, upload);
  assert.deepEqual(uploaded, [source, ...native, entry]);
  console.log('PASS release: inventory, tamper detection, conflict preflight, publish order and retry');
} finally {
  process.chdir(root);
  if (resolve(work) !== root && basename(work).startsWith('induforge-release-')) rmSync(work, { recursive: true, force: true });
}
