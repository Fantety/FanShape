// Use a separate project and npm cache so that neither a developer checkout
// nor an older npx install can mask missing files or native dependencies.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const work = mkdtempSync(join(tmpdir(), 'fanshape npm '));
const win = process.platform === 'win32';
const env = { ...process.env, npm_config_cache: join(work, 'cache'), DISABLE_TELEMETRY: '1' };
for (const key of ['FANSHAPE_OCCT_DIR', 'CASROOT', 'LD_LIBRARY_PATH', 'DYLD_LIBRARY_PATH']) delete env[key];
function run(cwd, program, args, input) {
  if (win && ['npm', 'npx'].includes(program)) {
    args = [resolve(process.execPath, `../node_modules/npm/bin/${program}-cli.js`), ...args];
    program = process.execPath;
  }
  const result = spawnSync(program, args, { cwd, env, encoding: 'utf8', input, timeout: 180000 });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${program} ${args.join(' ')}: ${result.stderr}\n${result.stdout}`);
  return result.stdout;
}
const init = { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'npm-smoke', version: '1' } } };
const requests = [init, { jsonrpc: '2.0', method: 'notifications/initialized' },
  { jsonrpc: '2.0', id: 2, method: 'tools/list' },
  { jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'eval', arguments: { code: 'part p=box(3,4,5)', out: ['npm.step'] } } }];
function probe(cwd, args) {
  const output = run(cwd, 'npx', args, requests.map(x => JSON.stringify(x)).join('\n') + '\n');
  const replies = output.trim().split(/\r?\n/).map(line => JSON.parse(line));
  assert.deepEqual(replies.map(r => r.id), [1, 2, 3]);
  assert.equal(replies[0].result.protocolVersion, init.params.protocolVersion);
  assert(replies[1].result.tools.some(t => t.name === 'eval'));
  assert(!replies[2].result.isError, JSON.stringify(replies[2]));
  assert.match(readFileSync(join(cwd, 'npm.step'), 'utf8'), /ISO-10303-21/);
  console.log('PASS npx: initialize, tools/list, eval, STEP, clean EOF');
}
try {
  if (process.argv[2] === '--registry') {
    const version = process.argv[3];
    assert.match(version, /^\d+\.\d+\.\d+$/);
    probe(work, ['-y', `fanshape-mcp@${version}`]);
  } else {
    const dist = join(root, 'target/dist');
    const manifest = JSON.parse(readFileSync(join(dist, 'portable', 'manifest.json'), 'utf8'));
    const targets = JSON.parse(readFileSync(join(root, 'npm/platforms.json'), 'utf8'));
    const name = `fanshape-mcp-${targets[manifest.platform]}`;
    const tarball = id => join(dist, `${id}-${manifest.version}.tgz`);
    writeFileSync(join(work, 'package.json'), '{"private":true}');
    run(work, 'npm', ['install', '--offline', '--ignore-scripts', '--no-audit', '--no-fund', tarball(name), tarball('fanshape-mcp')]);
    const native = join(work, 'node_modules', name);
    assert.equal(manifest.kind, 'portable');
    for (const dir of [native,join(work,'node_modules','fanshape-mcp')]) {
      assert(!existsSync(join(dir,'skills')));
      assert(!readdirSync(dir,{recursive:true}).some(p=>/(^|[\\/])SKILL\.md$/i.test(p)));
    }
    for (const {path,sha256} of manifest.files) {
      const notice = path.startsWith('licenses/');
      if (!notice && !path.startsWith('runtime/') && path !== manifest.cli && path !== 'VCRUNTIME140.dll') continue;
      const data = readFileSync(join(native,notice ? '' : 'bin',path));
      assert.equal(createHash('sha256').update(data).digest('hex'),sha256,path);
    }
    probe(work, ['--offline', '-y', 'fanshape-mcp']);
    console.log('PASS standalone npm server: native runtime and notices, no skill files');
  }
} finally {
  rmSync(work, { recursive: true, force: true, maxRetries: 3 });
}
