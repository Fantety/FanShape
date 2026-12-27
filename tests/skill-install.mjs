// Real installer, isolated projects. No global skill installation.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { stageRuntime } from '../scripts/skill-bin.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const win = process.platform === 'win32';
const work = mkdtempSync(join(tmpdir(), 'fanshape skill '));
const env = { ...process.env, npm_config_cache: join(work, 'cache'), DISABLE_TELEMETRY: '1', FANSHAPE_NO_UPDATE_CHECK: '1' };
for (const key of ['FANSHAPE_OCCT_DIR', 'FANSHAPE_CLI', 'CASROOT', 'LD_LIBRARY_PATH', 'DYLD_LIBRARY_PATH']) delete env[key];
function run(cwd, program, args, success = true) {
  if (win && program === 'npx') {
    args = [resolve(process.execPath, '../node_modules/npm/bin/npx-cli.js'), ...args];
    program = process.execPath;
  }
  const result = spawnSync(program, args, { cwd, env, encoding: 'utf8', timeout: 180000 });
  if (result.error) throw result.error;
  assert.equal(result.status === 0, success, `${program} ${args.join(' ')}: ${result.stderr}\n${result.stdout}`);
  return success ? result.stdout.trim() : result.stderr;
}
try {
  const offline = join(root, 'target/dist/skills/fanshape');
  const { platform, version } = JSON.parse(readFileSync(join(offline, 'manifest.json'), 'utf8'));
  const template = join(root, 'skills/fanshape');
  const clean = join(work, 'template/fanshape');
  // Exercise freshly built files even when the checkout already has published runtimes.
  cpSync(template, clean, { recursive: true, filter: path => path !== join(template, 'bin') });
  for (const mode of ['source', 'repository', 'offline']) {
    const bundled = mode !== 'source';
    const source = mode === 'offline' ? offline : clean;
    const prefix = mode === 'repository' ? join('bin', platform) : '';
    if (mode === 'repository') {
      mkdirSync(join(clean, 'bin'));
      stageRuntime(offline, join(clean, 'bin'), platform, version);
    }
    const project = join(work, mode);
    mkdirSync(project);
    writeFileSync(join(project, 'package.json'), '{"private":true}');
    run(project, 'npx', ['-y', 'skills@1.11.0', 'add', source, '--copy', '-a', 'codex', '-y']);
    const dir = join(project, '.agents/skills/fanshape');
    const lookup = ['-NoProfile','-NonInteractive','-File',join(dir,'scripts/Resolve-FanShape.ps1')];
    assert.equal(existsSync(join(dir, 'manifest.json')), mode === 'offline');
    const installed = join(dir, prefix, 'manifest.json');
    if (bundled) {
      const original = readFileSync(join(source, prefix, 'manifest.json'), 'utf8');
      const manifest = JSON.parse(original);
      assert.equal(readFileSync(installed, 'utf8'), original);
      for (const file of manifest.files) {
        assert.equal(createHash('sha256').update(readFileSync(join(dir, prefix, file.path))).digest('hex'), file.sha256, file.path);
      }
      // An unrelated environment override must not replace the bundled program.
      env.FANSHAPE_CLI = join(work,'missing');
    } else {
      for (const path of readdirSync(source,{recursive:true,withFileTypes:true})) {
        if (!path.isFile()) continue;
        const relative = join(path.parentPath,path.name).slice(source.length+1);
        assert.deepEqual(readFileSync(join(dir,relative)), readFileSync(join(source,relative)));
      }
      assert.match(run(project, 'pwsh', lookup, false), /trusted absolute/);
      env.FANSHAPE_CLI = './fanshape';
      assert.match(run(project, 'pwsh', lookup, false), /trusted absolute/);
      env.FANSHAPE_CLI = join(root,'target/release',win ? 'fanshape.exe' : 'fanshape');
    }
    const cli = run(project, 'pwsh', lookup);
    const expected = bundled ? join(dir, prefix || 'bin', win ? 'fanshape.exe' : 'fanshape') : env.FANSHAPE_CLI;
    // Windows runner TEMP may use an 8.3 alias that PowerShell expands to the long path.
    assert(isAbsolute(cli));
    assert.equal(realpathSync.native(cli), realpathSync.native(expected));
    const example = join(dir,'assets/examples/incremental-base.iforge');
    const result = JSON.parse(run(project, cli, ['eval',example,'--patch','extend plate | hole(d=8)','--save','next.iforge','--out','next.step','--json']));
    assert(result.valid && result.exports.length === 2);
    const readback = JSON.parse(run(project, cli,['inspect','next.step','--against','next.iforge','--json']));
    assert(readback.verified && readback.checks.source_match);
    if (mode === 'repository') {
      // A damaged catalog copy must never fall back to an external executable.
      env.FANSHAPE_CLI = join(root,'target/release',win ? 'fanshape.exe' : 'fanshape');
      rmSync(installed);
      assert.match(run(project, 'pwsh', lookup, false), /Missing FanShape manifest/);
    }
    console.log(`PASS ${mode} skill install: resources, runtime resolution, incremental file edit, STEP verification`);
  }
} finally {
  rmSync(work, {recursive:true, force:true, maxRetries:3});
}
