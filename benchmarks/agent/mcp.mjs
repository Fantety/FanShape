// One JSONL channel per child, with reply timeouts and no shell interpolation.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { mkdtempSync, rmdirSync } from 'node:fs';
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

export async function withMcp(exe, callback) {
  const pipe = channel(exe,['mcp']);
  let id = 0, revision = 0;
  async function rpc(method, params) {
    pipe.send({jsonrpc:'2.0', id:++id, method, params});
    const r = await pipe.receive();
    if (r.jsonrpc !== '2.0' || r.id !== id || r.error || !r.result) throw Error(`MCP ${method}: ${JSON.stringify(r.error ?? 'invalid reply')}`);
    return r.result;
  }
  async function call(name, args) {
    const r = await rpc('tools/call',{name,arguments:args});
    const data = r.structuredContent;
    if (!data || r.isError !== !!data.error || typeof r.content?.[0]?.text !== 'string') throw Error(`Invalid ${name} receipt`);
    if (data.error?.code === 'E_KERNEL') throw Error(`Kernel failure: ${data.error.reason}`);
    if (name === 'eval' && !r.isError) revision++;
    if (data.revision !== revision || (r.isError && data.state_changed !== false)) throw Error(`Unexpected revision after ${name}`);
    return r;
  }
  try {
    const init = await rpc('initialize',{protocolVersion:'2025-11-25', capabilities:{}, clientInfo:{name:'agent-bench',version:'1'}});
    pipe.send({jsonrpc:'2.0',method:'notifications/initialized'});
    const {tools} = await rpc('tools/list',{});
    if (!['eval','inspect'].every(name => tools.some(t => t.name === name))) throw Error('Missing FanShape tools');
    return await callback(call, tools, init.serverInfo);
  } finally { await pipe.close(); }
}
