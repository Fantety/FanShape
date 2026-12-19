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
// npm scans uploads asynchronously. Only retry reads; a failed request must
// never be interpreted as permission to upload a supposedly missing version.
async function readRegistry(get, path, clock, waitForVersion = false) {
  const id = path.replace('/', '@');
  const budget = waitForVersion ? 20 * 60_000 : 60_000;
  const deadline = clock.now() + budget;
  let backoff = 5000;
  let reason;
  for (;;) {
    const remaining = Math.ceil(deadline - clock.now());
    if (remaining <= 0) break;
    let res;
    try {
      res = await get(`https://registry.npmjs.org/${path}`, {
        headers: { 'Cache-Control': 'no-cache' },
        signal: AbortSignal.timeout(Math.min(30000, remaining)),
      });
      if (res.status === 200) {
        const data = await res.json();
        assert(data && typeof data === 'object' && !Array.isArray(data), `Invalid npm metadata for ${id}`);
        return data;
      }
      await res.body?.cancel();
      if (res.status === 404 && !waitForVersion) return null;
      reason = `HTTP ${res.status}`;
      if (![202, 404, 408, 429].includes(res.status) && res.status < 500) {
        throw new Error(`npm registry: ${reason} for ${id}`);
      }
    } catch (err) {
      if (!(err instanceof TypeError) && !['TimeoutError', 'AbortError'].includes(err.name)) throw err;
      reason = err.message;
    }
    const retryAfter = Number(res?.headers?.get('retry-after')) * 1000 || 0;
    const wait = Math.min(Math.max(backoff, retryAfter), deadline - clock.now());
    if (wait <= 0) break;
    console.log(`Waiting for npm ${id} (${reason}); checking again in ${Math.ceil(wait / 1000)}s`);
    await clock.sleep(wait);
    backoff = Math.min(backoff * 2, 30000);
  }
  const phase = waitForVersion ? 'did not expose' : 'could not check';
  throw new Error(`npm ${phase} ${id} within ${budget / 60000} min (${reason}). ` +
    `Check npm view ${id} dist.integrity --registry=https://registry.npmjs.org/ and npm processing status ` +
    'before re-running only failed jobs with the original artifacts.');
}
async function published(get, name, version, integrity, clock, afterUpload = false) {
  const path = `${name}/${version}`;
  const conflict = `Refusing conflicting package: ${name}@${version}`;
  let info = await readRegistry(get, path, clock, afterUpload);
  if (info === null) {
    // A rerun can see a 404 for the exact version while npm still serves a
    // placeholder for the first release. Do not resubmit that package.
    const pkg = await readRegistry(get, name, clock);
    if (pkg === null) return false;
    assert(pkg.versions && typeof pkg.versions === 'object' && !Array.isArray(pkg.versions), `Invalid npm versions for ${name}`);
    if (Object.hasOwn(pkg.versions, version)) {
      assert.equal(pkg.versions[version]?.dist?.integrity, integrity, conflict);
    } else if (!['0.0.0-stage', version].includes(pkg['dist-tags']?.latest)) {
      return false;
    }
    console.log(`npm already has metadata for ${name}; waiting for ${version} without uploading`);
    info = await readRegistry(get, path, clock, true);
  }
  assert.equal(info.dist?.integrity, integrity, conflict);
  return true;
}
export async function publishVerified(version, get, upload, clock = { now: () => performance.now(), sleep: delay }) {
  const pending = [];
  // Preflight all six immutable versions before making any changes.
  for (const name of packages) {
    const file = join(npm, archive(name, version));
    const integrity = `sha512-${hash(file, 'sha512', 'base64')}`;
    if (await published(get, name, version, integrity, clock)) console.log(`Already published and verified: ${name}@${version}`);
    else pending.push({ name, file, integrity });
  }
  for (const { name, file, integrity } of pending) {
    await upload(file);
    await published(get, name, version, integrity, clock, true);
    console.log(`Published and verified: ${name}@${version}`);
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
