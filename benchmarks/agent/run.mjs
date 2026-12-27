import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { withCli } from './cli.mjs';
import { suites } from './tasks.mjs';
import { buildChecks, readChecks, collectSamples, motionChecks } from './checks.mjs';
import { summarize } from './metrics.mjs';

const bytes = s => Buffer.byteLength(s, 'utf8');
export const digest = s => createHash('sha256').update(s).digest('hex');
export const schema = 'fanshape.agent-benchmark.v2';
const instructions = `你是机械建模 Agent。单位 mm、度，右手系，Z 向上。每次只输出一行 JSON，使用 {"name":"inspect","arguments":{...}} 查询当前模型或文档，或 {"name":"eval","arguments":{"code":"完整 ForgeScript 源"}} 提交或修正模型。只读任务禁止 eval，至少获取一次有效的模型证据。禁止文件、草稿查询、导出和其他工具。检查实际空间、求解结果及诊断，不要只看 valid。以 {"name":"finish","answer":{...}} 结束；建模题 answer 可留空，按最后一次 eval 评分。finish 不占工具预算。`;
const keys = (obj, allowed) => obj && typeof obj === 'object' && !Array.isArray(obj) &&
  Object.keys(obj).every(k => allowed.includes(k));
const editInstructions = `已有保存的设计，单位 mm、度，Z 向上。每次只输出一行 JSON。只可用 {"name":"eval","arguments":{"patch":"..."}} 在最新保存的设计上新增 param/let/part 或 extend 现有本地零件、用 inspect 检查模型和主题或用 {"name":"inspect","arguments":{"query":{"kind":"source","name":"p"}}} 按名读声明。不要访问文件、草稿、导出或其他工具。用 {"name":"finish"} 结束，按最后一次 eval 评分，finish 不占预算。`;
export function allowed(action, readOnly, editing = false) {
  if (!keys(action,['name','arguments'])) return false;
  const args = action.arguments;
  if (editing && action.name === 'eval') return !readOnly && keys(args,['patch']) &&
    typeof args.patch === 'string' && !args.patch.includes('\0') && bytes(args.patch) <= 1024*1024;
  if (action.name === 'eval') return !readOnly && keys(args,['code']) && typeof args.code === 'string' && !/\bexternal\b/.test(args.code.replace(/#[^\n]*/g,'')) && bytes(args.code) <= 1024*1024;
  if (action.name !== 'inspect' || !keys(args,['query','part','topic','lint'])) return false;
  if (args.topic !== undefined) return keys(args,['topic']) && typeof args.topic === 'string' && /^[a-z]+$/.test(args.topic);
  if (args.part !== undefined && (typeof args.part !== 'string' || !/^[a-zA-Z_]\w*(\/[a-zA-Z_]\w*)*$/.test(args.part))) return false;
  if (args.lint !== undefined && (typeof args.lint !== 'boolean' || args.query !== undefined)) return false;
  const q = args.query;
  if (q?.kind === 'source') return editing && !readOnly && keys(args,['query']) && keys(q,['kind','name','offset']) &&
    typeof q.name === 'string' && /^[a-zA-Z_]\w*$/.test(q.name) &&
    (q.offset === undefined || (Number.isSafeInteger(q.offset) && q.offset >= 0));
  return q === undefined || (q !== null && typeof q === 'object' && !Array.isArray(q) &&
    !['compare','reference','reach','export','source','assets','asset_diff'].includes(q.kind) && !Object.hasOwn(q,'file') && !Object.hasOwn(q,'code'));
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
  return withCli(exe, async call => {
    for (const [stage, args, params] of [
      ['initial', task.type === 'edit' ? {code:source} : turn.action.arguments, task.defaults], ['edit', {set:task.edit}, task.edit],
    ]) {
      const data = await call('eval',args);
      if (!data.valid) {
        if (stage === 'initial') throw Error(`Not reproducible: ${task.id} (${data.error?.code})`);
        info.failures.push(`${stage}.${data.error?.code ?? 'invalid'}`);
        break;
      }
      const checks = await buildChecks(task,params,(query,part) => call('inspect',query ? {query,part} : {}));
      const v = verdict(checks);
      if (task.category && stage === 'initial') info.initialPassed = v.passed;
      info.failures.push(...v.failures.map(f => `${stage}.${f}`));
      info.spaceError = info.spaceError || v.spaceError;
    }
    info.passed = !info.failures.length;
    return info;
  });
}

async function episode(exe, task, round, budget, actor) {
  const editing = task.type === 'edit';
  const sources = new Map();
  const row = {id:task.id,round,type:task.type,turns:[],attempts:[],textBytes:0,structuredBytes:0,observedBytes:0,queries:0};
  if (task.category) row.category = task.category;
  await withCli(exe,async (call, snapshot) => {
    const seed = task.seed && await call('eval',{code:task.seed});
    if (seed?.error?.code !== task.seedError) throw Error(`Broken seed ${task.id}: ${JSON.stringify(seed?.error)}`);
    const readOnly = task.type === 'read';
    let event = {event:'task',id:task.id,type:task.type,instructions:editing ? editInstructions : instructions,prompt:task.prompt,remaining:budget,
      actions:readOnly ? ['inspect'] : ['inspect','eval'],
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
        error:{code:'E_POLICY',reason:'Action outside task policy; see instructions.'},
      };
      if (action?.name === 'inspect') {
        row.queries++;
        if (!result.error && !result.spec) evidence = true;
        if (task.category === 'motion' && !result.error) collectSamples(task,result,samples);
      }
      const textBytes = bytes(result.spec ?? ''), structuredBytes = result.spec ? 0 : bytes(JSON.stringify(result));
      row.textBytes += textBytes;
      row.structuredBytes += structuredBytes;
      const turn = {action,error:result.error?.code ?? null,
        warnings:(result.datum_warnings ?? []).map(w => w.code),valid:result.valid === true && !result.error,
        textBytes,structuredBytes,replyHash:digest(JSON.stringify(result))};
      if (editing && turn.valid && action.name === 'eval') {
        const code = snapshot();
        turn.sourceSha256 = digest(code);
        sources.set(turn,code);
      }
      row.turns.push(turn);
      event = {event:'result',remaining:budget-row.turns.length,result};
    }
    row.calls = row.turns.length;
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
  const hash = digest(['tasks','checks','metrics','run','cli'].map(f =>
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
