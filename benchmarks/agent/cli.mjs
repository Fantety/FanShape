// Only the optional benchmark driver uses a JSONL channel.
import { spawn, spawnSync } from 'node:child_process';
import { createInterface } from 'node:readline';
import { mkdtempSync, readFileSync, rmdirSync, unlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export function channel(exe, args) {
  const dir = mkdtempSync(join(tmpdir(), 'fanshape-bench-'));
  const child = spawn(exe, args, {cwd:dir, windowsHide:true, stdio:['pipe','pipe','inherit']});
  const lines = createInterface({input:child.stdout, crlfDelay:Infinity})[Symbol.asyncIterator]();
  const closed = new Promise(resolve => child.once('close', resolve));
  let failure;
  child.on('error', e => { failure = e; });
  child.stdin.on('error', e => { failure = e; });
  return {
    send(message) { child.stdin.write(JSON.stringify(message) + '\n'); },
    async receive(ms = 65000) {
      let timer;
      try {
        const line = await Promise.race([lines.next(), new Promise((_,reject) => {
          timer = setTimeout(() => reject(Error(`No reply from ${exe} within ${ms} ms`)), ms);
        })]);
        if (failure) throw failure;
        if (line.done) throw Error(`Unexpected EOF from ${exe}`);
        return JSON.parse(line.value);
      } finally { clearTimeout(timer); }
    },
    async close() {
      child.stdin.end();
      const timer = setTimeout(() => child.kill(), 2000);
      try { await closed; } finally {
        clearTimeout(timer);
        // No agent file actions are allowed. Never recursively remove driver output.
        try { rmdirSync(dir); } catch { console.error(`Kept nonempty work directory: ${dir}`); }
      }
    },
  };
}

// A fresh CLI process per action. The only shared model is the last successfully
// saved .iforge file. Never overwrite a previous candidate, even on failed edits.
export async function withCli(exe, callback, work) {
  const cwd = work ?? mkdtempSync(join(tmpdir(), 'fanshape-model-'));
  // Keep network latency and release notices out of timings and response byte counts.
  const env = { ...process.env, FANSHAPE_NO_UPDATE_CHECK: '1' };
  const snapshots = [];
  let current;
  function call(name, args) {
    const {code, file, set, patch, query, part, topic, lint, profile, paths, size, preview} = args;
    const argv = [];
    let next;
    if (name === 'eval') {
      next = `design-${snapshots.length}.iforge`;
      argv.push('eval', code !== undefined ? '-' : file ?? current, '--save', next, '--no-overwrite');
      if (patch !== undefined) argv.push('--patch', patch);
      for (const [key,value] of Object.entries(set ?? {})) argv.push('--set', `${key}=${value}`);
      if (profile) argv.push('--profile');
    } else if (name === 'inspect' && topic !== undefined) {
      argv.push('spec', '--topic', topic);
    } else if (name === 'inspect') {
      if (!current) return {error:{code:'E_NO_DESIGN',reason:'Save a valid design first.'}};
      argv.push(lint ? 'lint' : 'inspect', current);
      if (part !== undefined) argv.push('--part', part);
      if (query) argv.push('--query', JSON.stringify(query));
    } else if (name === 'export') {
      argv.push('export', current, '--no-overwrite');
      for (const path of paths) argv.push('--out',path);
      if (size) argv.push('--size',String(size));
      if (preview) argv.push('--preview',JSON.stringify(preview));
    } else throw Error(`Unexpected benchmark action: ${name}`);
    if (argv[0] !== 'spec') argv.push('--json');
    const r = spawnSync(exe,argv,{cwd,env,input:code,windowsHide:true,encoding:'utf8',timeout:130000,maxBuffer:16*1024*1024});
    if (r.error) throw r.error;
    if (argv[0] === 'spec') return r.status === 0 ? {spec:r.stdout.trimEnd()} : {error:{code:'E_TYPE',reason:r.stderr.trim()}};
    if (!r.stdout) throw Error(`${name} exited ${r.status}: ${r.stderr}`);
    const data = JSON.parse(r.stdout);
    if (data.error?.code === 'E_KERNEL' || (r.status === 0) === !!data.error) throw Error(`CLI failure: ${r.stdout}`);
    // Only clean up files actually written by this run (--no-overwrite).
    if (next && data.exports?.includes(next)) {
      snapshots.push(next);
      if (data.valid && !data.error) current = next;
    } else if (next && !data.error) throw Error('Missing saved design');
    return data;
  }
  try {
    return await callback(call, () => readFileSync(join(cwd,current),'utf8'));
  } finally {
    for (const name of snapshots) {
      try { unlinkSync(join(cwd,name)); } catch (e) { if (e.code !== 'ENOENT') throw e; }
    }
    if (!work) rmdirSync(cwd);
  }
}
