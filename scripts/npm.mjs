// Assemble npm tarballs only from verified, allow-listed files. No lifecycle scripts.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, chmodSync } from 'node:fs';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const dist = join(root, 'target/dist');
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const targets = json(join(root, 'npm/platforms.json'));
const occt = json(join(root, 'scripts/occt-source.json'));
const portable = join(dist, 'portable');
const manifest = json(join(portable, 'manifest.json'));
const { version, platform } = manifest;
assert.match(version, /^\d+\.\d+\.\d+$/);
assert.equal(manifest.kind, 'portable');
const target = targets[platform];
const [os, cpu] = target.split('-');
assert.equal(os, process.platform);
assert.equal(cpu, process.arch);
const stage = mkdtempSync(join(dist, 'npm-'));
const entry = 'fanshape-mcp';
const metadata = {
  version, license: 'MIT', repository: { type: 'git', url: 'git+https://github.com/Fantety/FanShape.git' },
  description: 'FanShape: headless, parametric B-Rep CAD for AI agents',
};
function pack(name, properties, files) {
  const dir = join(stage, name);
  mkdirSync(dir);
  const config = { ...metadata, name, ...properties, files: Object.keys(files) };
  writeFileSync(join(dir, 'package.json'), JSON.stringify(config, null, 2) + '\n');
  for (const [dest, src] of Object.entries(files)) cpSync(src, join(dir, dest), { recursive: true });
  if (config.bin) chmodSync(join(dir, 'cli.cjs'), 0o755);
  if (config.license === 'MIT') {
    copyFileSync(join(root, 'LICENSE'), join(dir, 'LICENSE'));
    writeFileSync(join(dir, 'README.md'), readFileSync(join(root, 'npm/README.md'), 'utf8').replaceAll('@VERSION', `@${version}`));
  }
  const args = ['pack', '--json', '--ignore-scripts', '--pack-destination', dist];
  const win = process.platform === 'win32';
  if (win) args.unshift(resolve(process.execPath, '../node_modules/npm/bin/npm-cli.js'));
  const [report] = JSON.parse(execFileSync(win ? process.execPath : 'npm', args, { cwd: dir, encoding: 'utf8' }));
  assert.equal(report.name, name);
  assert.equal(report.version, version);
  const allowed = new Set(['package.json', 'LICENSE', 'README.md', ...config.files]);
  assert.deepEqual(new Set(report.files.map(file => file.path)), allowed);
  console.log(`${report.filename} ${report.integrity}`);
}
try {
  // Package only the verified portable runtime, not guides, tests or examples.
  const exe = os === 'win32' ? 'fanshape.exe' : 'fanshape';
  assert.equal(manifest.cli, exe);
  const native = {};
  for (const file of manifest.files) {
    const path = file.path;
    assert(!/(^\/|[:\\]|(^|\/)\.{1,2}(\/|$))/.test(path));
    const notice = path.startsWith('licenses/');
    if (!notice && !path.startsWith('runtime/') && path !== exe && path !== 'VCRUNTIME140.dll') continue;
    assert(!/\.(rs|cpp|pdb|obj|lib|hxx|a)$|(^|\/)SKILL\.md$/i.test(path));
    const src = join(portable, path);
    assert.equal(createHash('sha256').update(readFileSync(src)).digest('hex'), file.sha256, path);
    native[notice ? path : `bin/${path}`] = src;
  }
  assert(native[`bin/${exe}`] && native['bin/runtime/libraries.txt'] && native['licenses/cargo.json']);
  for (const lib of manifest.libraries) assert(native[`bin/runtime/bin/${lib}`], lib);
  pack(`${entry}-${target}`, { os: [os], cpu: [cpu], ...(os === 'linux' && { libc: ['glibc'] }) }, native);
  pack(entry, {
    engines: { node: '>=22.20.0' }, bin: { [entry]: 'cli.cjs' },
    optionalDependencies: Object.fromEntries(Object.values(targets).map(t => [`${entry}-${t}`, version])),
  }, { 'cli.cjs': join(root, 'npm/cli.cjs'), 'platforms.json': join(root, 'npm/platforms.json') });
  if (process.argv.includes('--source')) {
    assert.equal(manifest.occt.commit, occt.commit);
    const archive = `OCCT-${occt.version}-source.tar.gz`;
    const source = join(root, 'target/cache', archive);
    assert.equal(createHash('sha256').update(readFileSync(source)).digest('hex'), occt.sha256);
    copyFileSync(source, join(dist, archive));
    pack('fanshape-occt-source', {
      license: 'SEE LICENSE IN LICENSE', description: `Unmodified OCCT ${occt.version} source and build configuration for FanShape ${version}`,
    }, {
      [archive]: source, LICENSE: join(root, 'licenses/LICENSE_LGPL_21.txt'),
      'MIT.txt': join(root, 'LICENSE'), 'OCCT_LGPL_EXCEPTION.txt': join(root, 'licenses/OCCT_LGPL_EXCEPTION.txt'),
      'README.md': join(root, 'npm/OCCT.md'), 'occt-config.cmake': join(root, 'scripts/occt-config.cmake'),
      'occt-source.json': join(root, 'scripts/occt-source.json'), 'build-occt.ps1': join(root, 'scripts/build-occt.ps1'),
    });
  }
} finally {
  rmSync(stage, { recursive: true, force: true, maxRetries: 3 });
}
