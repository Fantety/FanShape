// Real installer, isolated projects. No protocol connection or global skill installation.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const win = process.platform === 'win32';
const work = mkdtempSync(join(tmpdir(), 'fanshape skill '));
const env = { ...process.env, npm_config_cache: join(work, 'cache'), DISABLE_TELEMETRY: '1' };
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
  for (const bundled of [false, true]) {
    const mode = bundled ? 'offline' : 'source';
    const project = join(work, mode);
    mkdirSync(project);
    writeFileSync(join(project, 'package.json'), '{"private":true}');
    const source = join(root, bundled ? 'target/dist/skills/fanshape' : 'skills/fanshape');
    run(project, 'npx', ['-y', 'skills@1.11.0', 'add', source, '--copy', '-a', 'codex', '-y']);
    const dir = join(project, '.agents/skills/fanshape');
    const lookup = ['-NoProfile','-NonInteractive','-File',join(dir,'scripts/Resolve-FanShape.ps1')];
    assert.equal(existsSync(join(dir, 'manifest.json')), bundled);
    if (bundled) {
      const manifest = JSON.parse(readFileSync(join(source, 'manifest.json'), 'utf8'));
      assert.deepEqual(readFileSync(join(dir,'manifest.json')), readFileSync(join(source,'manifest.json')));
      for (const file of manifest.files) {
        assert.equal(createHash('sha256').update(readFileSync(join(dir, file.path))).digest('hex'), file.sha256, file.path);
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
    const expected = bundled ? join(dir,'bin',win ? 'fanshape.exe' : 'fanshape') : env.FANSHAPE_CLI;
    // Windows runner TEMP may use an 8.3 alias that PowerShell expands to the long path.
    assert(isAbsolute(cli));
    assert.equal(realpathSync.native(cli), realpathSync.native(expected));
    const example = join(dir,'assets/examples/incremental-base.iforge');
    const result = JSON.parse(run(project, cli, ['eval',example,'--patch','extend plate | hole(d=8)','--save','next.iforge','--out','next.step','--json']));
    assert(result.valid && result.exports.length === 2);
    const readback = JSON.parse(run(project, cli,['inspect','next.step','--against','next.iforge','--json']));
    assert(readback.verified && readback.checks.source_match);
    console.log(`PASS ${mode} skill install: resources, runtime resolution, incremental file edit, STEP verification`);
  }
} finally {
  rmSync(work, {recursive:true, force:true, maxRetries:3});
}
