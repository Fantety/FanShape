// Run against a real local MCP server. No credentials or provider dependency.
import { existsSync, readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { createInterface } from 'node:readline';
import { isDeepStrictEqual, parseArgs } from 'node:util';
import { digest, run, schema } from '../benchmarks/agent/run.mjs';
import { channel } from '../benchmarks/agent/mcp.mjs';
import { suites } from '../benchmarks/agent/tasks.mjs';
import { summarize } from '../benchmarks/agent/metrics.mjs';

const load = path => JSON.parse(readFileSync(path,'utf8'));
function check(report) {
  if (report.schema !== schema || !Object.hasOwn(suites,report.contract.suite)) throw Error('Unsupported report');
  const tasks = suites[report.contract.suite];
  if (report.rows.length !== tasks.length * report.contract.repeat || report.rows.some((r,i) =>
    r.round !== Math.floor(i/tasks.length)+1 || r.id !== tasks[i%tasks.length].id || r.type !== tasks[i%tasks.length].type ||
    r.category !== tasks[i%tasks.length].category) ||
    !isDeepStrictEqual(report.summary,summarize(report.rows))) throw Error('Incomplete or inconsistent report');
}
export function compare(before,after) {
  check(before); check(after);
  if (!isDeepStrictEqual(before.contract,after.contract)) throw Error('Different suite, evaluator, actor settings or tool budget');
  const delta = {};
  for (const [k,v] of Object.entries(before.summary)) {
    const left = typeof v === 'number' ? v : v.rate;
    const right = typeof v === 'number' ? after.summary[k] : after.summary[k].rate;
    delta[k] = left === null || right === null ? null : right - left;
  }
  return {schema:'fanshape.agent-comparison.v1',contract:before.contract,
    binaries:[before.executableSha256,after.executableSha256],before:before.summary,after:after.summary,delta,
    pairs:before.rows.map((b,i) => {
      const a = after.rows[i];
      return {id:b.id,round:b.round,passed:[b.passed,a.passed],queries:[b.queries,a.queries],
        textBytes:[b.textBytes,a.textBytes],structuredBytes:[b.structuredBytes,a.structuredBytes],observedBytes:[b.observedBytes,a.observedBytes]};
    })};
}
export async function replay(report,exe) {
  check(report);
  if (digest(readFileSync(exe)) !== report.executableSha256) throw Error('Replay requires original executable');
  const rerun = await run({...report.contract,exe,mode:'replay'},(id,round) => {
    const r = report.rows.find(row => row.id === id && row.round === round);
    let idx = 0;
    return {next:() => idx < r.turns.length ? r.turns[idx++].action : r.stop === 'finish' ? {name:'finish',answer:r.answer} : null};
  });
  if (rerun.contract.hash !== report.contract.hash || !isDeepStrictEqual(rerun.rows,report.rows)) throw Error('Replay diverged: check evaluator, tool output and geometry');
  return {mode:'replay',matched:true,tasks:rerun.rows.length};
}

function actorFactory(driver,input) {
  if (driver) return () => {
    const pipe = channel(process.execPath,[resolve(driver)]);
    return {next(event) { pipe.send(event); return pipe.receive(120000); },close:() => pipe.close()};
  };
  const lines = input[Symbol.asyncIterator]();
  return () => ({async next(event) {
    console.log(JSON.stringify(event));
    const line = await lines.next();
    if (line.done) throw Error('Missing agent action');
    return JSON.parse(line.value);
  }});
}
async function main() {
  const {values:v,positionals:[command,a,b]} = parseArgs({allowPositionals:true,options:Object.fromEntries(
    ['exe','out','suite','model','settings','budget','repeat','driver'].map(key => [key,{type:'string'}]))});
  const exe = resolve(v.exe ?? `target/release/fanshape${process.platform === 'win32' ? '.exe':''}`);
  if (command === 'replay') return console.log(JSON.stringify(await replay(load(a),exe)));
  if (v.out && existsSync(v.out)) throw Error('Output already exists; choose a fresh --out path');
  let report;
  if (command === 'compare') report = compare(load(a),load(b));
  else if (command === 'run' && v.out && v.model && v.settings) {
    const input = v.driver ? null : createInterface({input:process.stdin,crlfDelay:Infinity});
    try {
      report = await run({exe,suite:v.suite ?? 'common',model:v.model,settings:v.settings,
        mode:v.driver ? 'driver' : 'interactive',driverHash:v.driver ? digest(readFileSync(v.driver)) : null,
        budget:Number(v.budget ?? 8),repeat:Number(v.repeat ?? 1)},actorFactory(v.driver,input));
    } finally { input?.close(); }
  } else throw Error('run --out FILE --model ID --settings STRING [--suite common|spatial|design|editing] [--exe PATH] [--driver SCRIPT.mjs] [--budget 8] [--repeat 1] | compare BEFORE AFTER [--out FILE] | replay REPORT [--exe PATH]');
  if (v.out) {
    mkdirSync(dirname(v.out),{recursive:true});
    writeFileSync(v.out, JSON.stringify(report,null,2)+'\n',{flag:'wx'});
  }
  console.log(JSON.stringify(report.summary ?? report));
}
if (import.meta.main) main().catch(e => { console.error(e.message); process.exitCode = 1; });
