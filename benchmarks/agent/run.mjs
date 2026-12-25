import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmdirSync, unlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { withMcp } from './mcp.mjs';
import { suites } from './tasks.mjs';
import { buildChecks, readChecks, collectSamples, motionChecks } from './checks.mjs';
import { summarize } from './metrics.mjs';

const bytes = s => Buffer.byteLength(s, 'utf8');
export const digest = s => createHash('sha256').update(s).digest('hex');
export const schema = 'fanshape.agent-benchmark.v1';
const instructions = `你是机械建模 Agent。单位 mm、度，右手系，Z 向上。每次只输出一行 JSON，使用 {"name":"inspect","arguments":{...}} 查询当前模型或文档，或 {"name":"eval","arguments":{"code":"完整 ForgeScript 源"}} 提交或修正模型。只读任务禁止 eval，至少获取一次有效的模型证据。禁止文件、草稿查询、导出和其他工具。检查实际空间、求解结果及诊断，不要只看 valid。以 {"name":"finish","answer":{...}} 结束；建模题 answer 可留空，按最后一次 eval 评分。finish 不占工具预算。`;
const keys = (obj, allowed) => obj && typeof obj === 'object' && !Array.isArray(obj) &&
  Object.keys(obj).every(k => allowed.includes(k));
const editInstructions = `已有活动设计，单位 mm、度，Z 向上。每次只输出一行 JSON。只可用 {"name":"eval","arguments":{"base_revision":1,"patch":"..."}} 按当前修订新增 param/let/part 或 extend 现有本地零件、用 inspect 检查模型和主题或用 {"name":"inspect","arguments":{"query":{"kind":"source","name":"p"}}} 按名读声明。不要访问文件、草稿、导出或其他工具。用 {"name":"finish"} 结束，按最后一次 eval 评分，finish 不占预算。`;
export function allowed(action, readOnly, editing = false) {
  if (!keys(action,['name','arguments'])) return false;
  const args = action.arguments;
  if (editing && action.name === 'eval') return !readOnly && keys(args,['patch','base_revision']) &&
    typeof args.patch === 'string' && bytes(args.patch) <= 1024*1024 && Number.isSafeInteger(args.base_revision) && args.base_revision >= 0;
  if (action.name === 'eval') return !readOnly && keys(args,['code']) && typeof args.code === 'string' && bytes(args.code) <= 1024*1024;
  if (action.name !== 'inspect' || !keys(args,['query','part','topic','lint'])) return false;
  const q = args.query;
  if (q?.kind === 'source') return editing && !readOnly && keys(args,['query']) && keys(q,['kind','name','offset']) &&
    typeof q.name === 'string' && /^[a-zA-Z_]\w*$/.test(q.name) &&
    (q.offset === undefined || (Number.isSafeInteger(q.offset) && q.offset >= 0));
  return q === undefined || (q !== null && typeof q === 'object' && !Array.isArray(q) &&
    !['compare','reference','reach','export','source'].includes(q.kind) && !Object.hasOwn(q,'file') && !Object.hasOwn(q,'code'));
}
function verdict(checks) {
  const failures = Object.keys(checks).filter(k => !checks[k]);
  return { passed: failures.length === 0, failures, spaceError: failures.some(k => k.startsWith('space.')) };
}
// Grade only after finish. The actor cannot see hidden checks, use them as a
// search oracle, or accidentally inherit the verifier's modified design.
async function grade(exe, task, turn, source) {
  const { valid, error, warnings } = turn;
  const info = { valid, error, warnings, passed:false, spaceError:null, failures:[] };
  if (!valid) return info;
  return withMcp(exe, async call => {
    for (const [stage, args, params] of [
      ['initial', task.type === 'edit' ? {code:source} : turn.action.arguments, task.defaults], ['edit', {set:task.edit}, task.edit],
    ]) {
      const data = (await call('eval',args)).structuredContent;
      if (!data.valid) {
        if (stage === 'initial') throw Error(`Not reproducible: ${task.id} (${data.error?.code})`);
        info.failures.push(`${stage}.${data.error?.code ?? 'invalid'}`);
        break;
      }
      const checks = await buildChecks(task,params,async (query,part) => {
        const r = await call('inspect',query ? {query,part} : {});
        return r.structuredContent;
      });
      const v = verdict(checks);
      if (task.category && stage === 'initial') info.initialPassed = v.passed;
      info.failures.push(...v.failures.map(f => `${stage}.${f}`));
      info.spaceError = info.spaceError || v.spaceError;
    }
    info.passed = !info.failures.length;
    return info;
  });
}

// Only a trusted verifier may export, and only after the actor has stopped.
// That keeps both private paths and stale-output bookkeeping out of later turns.
async function snapshot(call, turn) {
  const dir = mkdtempSync(join(tmpdir(),'fanshape-grade-'));
  const path = join(dir,'committed.iforge');
  try {
    const r = await call('export',{paths:[path]});
    if (r.isError || r.structuredContent.revision !== turn.revision) throw Error('Unable to freeze graded revision');
    const code = readFileSync(path,'utf8');
    turn.sourceSha256 = digest(code);
    return code;
  } finally {
    try { unlinkSync(path); } catch (e) { if (e.code !== 'ENOENT') throw e; }
    rmdirSync(dir);
  }
}

async function episode(exe, task, round, budget, actor) {
  const editing = task.type === 'edit';
  const sources = new Map();
  const row = {id:task.id,round,type:task.type,turns:[],attempts:[],textBytes:0,structuredBytes:0,observedBytes:0,queries:0};
  if (task.category) row.category = task.category;
  await withMcp(exe,async (call, tools) => {
    const seed = task.seed && await call('eval',{code:task.seed});
    if (seed?.structuredContent.error?.code !== task.seedError) throw Error(`Broken seed ${task.id}: ${JSON.stringify(seed?.structuredContent.error)}`);
    const readOnly = task.type === 'read';
    let event = {event:'task',id:task.id,type:task.type,instructions:editing ? editInstructions : instructions,prompt:task.prompt,remaining:budget,
      tools:tools.filter(t => t.name === 'inspect' || (!readOnly && t.name === 'eval')).map(t => ({name:t.name,description:t.description})),
      ...(editing ? {revision:seed.structuredContent.revision} : {}),
      ...(task.type === 'repair' ? {source: task.seed, initial:seed} : {})};
    row.taskHash = digest(JSON.stringify(event));
    let evidence = false;
    const samples = new Set();
    for (;;) {
      row.observedBytes += bytes(JSON.stringify(event));
      const action = await actor.next(event);
      if (keys(action,['name','answer']) && action.name === 'finish') {
        row.stop = 'finish';
        row.answer = action.answer ?? null;
        break;
      }
      if (row.turns.length >= budget) { row.stop = 'budget'; break; }
      const permitted = allowed(action,readOnly,editing);
      const result = permitted ? await call(action.name,action.arguments) : {
        isError:true, content:[{type:'text',text:'Action outside task policy; see instructions.'}],
        structuredContent:{error:{code:'E_POLICY'}},
      };
      const d = result.structuredContent;
      if (action?.name === 'inspect') {
        row.queries++;
        if (!result.isError && !d.spec) evidence = true;
        if (task.category === 'motion' && !result.isError) collectSamples(task,d,samples);
      }
      const textBytes = bytes(result.content[0].text), structuredBytes = bytes(JSON.stringify(d));
      row.textBytes += textBytes;
      row.structuredBytes += structuredBytes;
      row.turns.push({action,revision:d.revision ?? null,error:d.error?.code ?? null,
        warnings:(d.datum_warnings ?? []).map(w => w.code),valid:d.valid === true && !result.isError,
        textBytes,structuredBytes,replyHash:digest(JSON.stringify(result))});
      event = {event:'result',remaining:budget-row.turns.length,result};
    }
    row.calls = row.turns.length;
    if (editing) {
      const good = row.turns.filter(t => t.action?.name === 'eval' && t.valid);
      const last = good.pop();
      if (last) sources.set(last,await snapshot(call,last));
      // Reproduce earlier successful attempts only for the first-build/repair metrics.
      // Never substitute a replay for the actual participant's final snapshot.
      if (good.length) await withMcp(exe,async verify => {
        await verify('eval',{code:task.seed});
        for (const t of good) {
          const r = await verify('eval',t.action.arguments);
          if (r.isError) throw Error(`Cannot reproduce intermediate revision ${t.revision}`);
          sources.set(t,await snapshot(verify,t));
        }
      });
    }
    if (readOnly) {
      const answered = row.stop === 'finish' && row.answer !== null;
      const checks = task.category === 'motion'
        ? motionChecks(task,row.answer,samples) : readChecks(task.id,row.answer);
      const check = verdict({evidence, ...checks});
      if (task.category === 'motion') row.sampleCount = samples.size;
      row.failures = check.failures;
      row.spaceError = answered && evidence ? check.spaceError : null;
      row.passed = answered && check.passed;
    }
  });
  if (task.type !== 'read') {
    for (const turn of row.turns.filter(t => t.action?.name === 'eval')) row.attempts.push(await grade(exe,task,turn,sources.get(turn)));
    row.passed = row.stop === 'finish' && row.attempts.at(-1)?.passed === true;
  }
  return row;
}

export async function run(options, makeActor) {
  const {exe, suite, model, settings, mode, budget, repeat, driverHash = null} = options;
  if (!Object.hasOwn(suites,suite) || !model?.trim() || !settings?.trim() || !mode ||
      !Number.isInteger(budget) || budget < 1 || budget > 32 || !Number.isInteger(repeat) || repeat < 1 || repeat > 20) throw Error('Invalid benchmark configuration');
  const hash = digest(['tasks','checks','metrics','run','mcp'].map(f =>
    readFileSync(new URL(`./${f}.mjs`,import.meta.url),'utf8').replaceAll('\r\n','\n')).join('\n'));
  const contract = {suite,hash,model,settings,mode,driverHash,budget,repeat};
  const rows = [];
  for (let round=1;round<=repeat;round++) {
    for (const task of suites[suite]) {
      const actor = makeActor(task.id,round);
      try { rows.push(await episode(exe,task,round,budget,actor)); }
      finally { await actor.close?.(); }
    }
  }
  return {schema,contract,executableSha256:digest(readFileSync(exe)),rows,summary:summarize(rows)};
}
