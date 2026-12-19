// Only transfer explicitly expected artifacts across the build/publish boundary.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const json = path => JSON.parse(readFileSync(path, 'utf8'));
const targets = json('npm/platforms.json');
const occt = json('scripts/occt-source.json');
const release = 'target/release-files';
const npm = 'target/npm-files';
const entry = 'induforge-mcp';
const source = 'induforge-occt-source';
const packages = [source, ...Object.values(targets).map(t => `${entry}-${t}`), entry];
const archive = (name, version) => `${name}-${version}.tgz`;
const hash = (path, algorithm = 'sha256', format = 'hex') => createHash(algorithm).update(readFileSync(path)).digest(format);
const sums = (dir, files) => [...files].sort().map(name => `${hash(join(dir, name))}  ${name}\n`).join('');
function filesFor(platform, version) {
  assert(Object.hasOwn(targets, platform));
  const base = `InduForge-${version}-${platform}`;
  const ext = platform.startsWith('windows') ? 'zip' : 'tar.gz';
  const files = [`${base}.${ext}`, `${base}-skill.${ext}`, archive(`${entry}-${targets[platform]}`, version)];
  if (platform === 'linux-x64') files.push(`InduForge-${version}-source.zip`, `OCCT-${occt.version}-source.tar.gz`, archive(source, version), archive(entry, version));
  return files;
}
function stage(platform) {
  const manifest = json('target/dist/skills/induforge/manifest.json');
  assert.equal(manifest.platform, platform);
  assert.equal(manifest.occt.commit, occt.commit, 'Only pinned source builds may be published');
  assert.equal(manifest.occt.sha256, occt.sha256);
  const out = 'target/publish';
  mkdirSync(out, { recursive: true });
  assert.match(manifest.version, /^\d+\.\d+\.\d+$/);
  const files = filesFor(platform, manifest.version);
  assert(readdirSync(out).every(name => name === 'SHA256SUMS' || files.includes(name)), `Stale files in ${out}`);
  for (const file of files) copyFileSync(join('target/dist', file), join(out, file));
  writeFileSync(join(out, 'SHA256SUMS'), sums(out, files));
}
function collect(version) {
  mkdirSync(release, { recursive: true });
  mkdirSync(npm, { recursive: true });
  const assets = [];
  for (const platform of Object.keys(targets)) {
    const dir = `target/artifacts/native-${platform}`;
    const files = filesFor(platform, version);
    assert.deepEqual(readdirSync(dir).sort(), [...files, 'SHA256SUMS'].sort(), dir);
    assert.equal(readFileSync(join(dir, 'SHA256SUMS'), 'utf8'), sums(dir, files), dir);
    for (const file of files) {
      const destination = file.endsWith('.tgz') ? npm : release;
      copyFileSync(join(dir, file), join(destination, file));
      if (destination === release) assets.push(file);
    }
  }
  assert.equal(hash(join(release, `OCCT-${occt.version}-source.tar.gz`)), occt.sha256);
  writeFileSync(join(release, 'SHA256SUMS'), sums(release, assets));
  assert.deepEqual(readdirSync(release).sort(), [...assets, 'SHA256SUMS'].sort());
  assert.deepEqual(readdirSync(npm).sort(), packages.map(name => archive(name, version)).sort());
  for (const name of packages) {
    const file = join(npm, archive(name, version));
    const manifest = JSON.parse(execFileSync('tar', ['-xOzf', file, 'package/package.json'], { encoding: 'utf8' }));
    assert.equal(manifest.name, name);
    assert.equal(manifest.version, version);
    assert(!manifest.scripts && !manifest.private);
    if (name === entry) assert.deepEqual(manifest.optionalDependencies,
      Object.fromEntries(packages.slice(1, -1).map(pkg => [pkg, version])));
    if (name !== entry && name !== source) {
      const [os, cpu] = name.slice(entry.length + 1).split('-');
      assert.deepEqual(manifest.os, [os]);
      assert.deepEqual(manifest.cpu, [cpu]);
      assert.deepEqual(manifest.libc, os === 'linux' ? ['glibc'] : undefined);
    }
  }
}
async function published(get, name, version, integrity) {
  const res = await get(`https://registry.npmjs.org/${name}/${version}`, { signal: AbortSignal.timeout(30000) });
  if (res.status === 404) return false;
  if (!res.ok) throw new Error(`npm registry: ${res.status} for ${name}`);
  assert.equal((await res.json()).dist.integrity, integrity, `Refusing conflicting package: ${name}@${version}`);
  return true;
}
export async function publishVerified(version, get, upload) {
  const pending = [];
  // Preflight all six immutable versions before making any changes.
  for (const name of packages) {
    const file = join(npm, archive(name, version));
    const integrity = `sha512-${hash(file, 'sha512', 'base64')}`;
    if (await published(get, name, version, integrity)) console.log(`Already published and verified: ${name}@${version}`);
    else pending.push({ name, file, integrity });
  }
  for (const { name, file, integrity } of pending) {
    upload(file);
    for (let attempt = 0; !(await published(get, name, version, integrity)); attempt++) {
      if (attempt === 12) throw new Error(`npm did not expose ${name}@${version} in time`);
      await delay(5000);
    }
  }
}
if (import.meta.main) {
  const [action, value] = process.argv.slice(2);
  if (action !== 'stage') assert.match(value, /^\d+\.\d+\.\d+$/);
  switch (action) {
    case 'stage': stage(value); break;
    case 'collect': collect(value); break;
    case 'publish':
      assert.equal(process.env.GITHUB_REF, `refs/tags/v${value}`);
      assert.equal(process.env.GITHUB_EVENT_NAME, 'push');
      await publishVerified(value, fetch, file => execFileSync('npm', [
        'publish', file, '--access', 'public', '--ignore-scripts', '--registry=https://registry.npmjs.org/',
      ], { stdio: 'inherit' }));
      break;
    default: throw new Error('Expected stage <platform>, collect <version> or publish <version>');
  }
}
