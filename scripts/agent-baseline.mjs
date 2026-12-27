// Deterministic MCP receipts, not a model benchmark. Never grant the actor file access.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { withMcp } from '../benchmarks/agent/mcp.mjs';
import { digest } from '../benchmarks/agent/run.mjs';

const { values } = parseArgs({ options: {
  exe: { type:'string', default:`target/release/fanshape${process.platform === 'win32' ? '.exe' : ''}` },
  skill: { type:'string' },
  against: { type:'string' },
}});
const exe = resolve(values.exe);
const skill = values.skill ? readFileSync(values.skill) : null;
const runtime = join(dirname(exe),'runtime','bin');
const hash = data => digest(JSON.stringify(data));
const bytes = data => Buffer.byteLength(JSON.stringify(data));
const load = path => readFileSync(new URL(path,import.meta.url),'utf8').replaceAll('\r\n','\n');
const route = load('../examples/clearance-route.iforge');
const stage = load('../examples/linear-stage.iforge');
const report = {
  schema:'fanshape.fixed-receipts.v1', node:process.version, platform:`${process.platform}-${process.arch}`,
  suiteSha256:hash([load(import.meta.url),load('../benchmarks/agent/mcp.mjs'),load('../benchmarks/agent/run.mjs'),route,stage]),
  executableSha256:digest(readFileSync(exe)),
  runtimeSha256:hash(readdirSync(runtime).sort().map(name => [name,digest(readFileSync(join(runtime,name)))])),
  skillSha256:skill ? digest(skill) : null, skillBytes:skill?.length ?? 0, calls:[],
};

await withMcp(exe,async (call,tools,server) => {
  assert.deepEqual(tools.map(t => t.name).sort(),['eval','export','inspect','tx']);
  Object.assign(report,{server,toolsSha256:hash(tools),toolsBytes:bytes(tools)});
  // Normalize only the versioned additions. Removing or changing any old field
  // (including strictness and required lists) still changes this fingerprint.
  const legacy = structuredClone(tools);
  const evalTool = legacy.find(t => t.name === 'eval'), inspectTool = legacy.find(t => t.name === 'inspect');
  const fields = evalTool.inputSchema.properties;
  if (fields.no_overwrite) {
    const exportTool = legacy.find(t => t.name === 'export');
    const output = exportTool.inputSchema.properties, inspect = inspectTool.inputSchema.properties;
    const kinds = inspect.query.properties.kind.enum;
    assert.deepEqual(inspect.query.required,['kind']);
    assert.match(inspect.query.description,/"kind":"interference"/);
    const additions = kinds.at(-1) === 'trial' ? ['acceptance','trial'] : ['acceptance'];
    assert.deepEqual(kinds.slice(-additions.length),additions);
    assert.deepEqual(output.base_revision,fields.base_revision);
    for (const props of [fields,output]) {
      assert.equal(props.no_overwrite.type,'boolean');
      delete props.no_overwrite;
      delete props.size.minimum;
      delete props.size.maximum;
      const paths = props.paths ?? props.out;
      assert.equal(paths.uniqueItems,true);
      delete paths.uniqueItems;
    }
    for (const props of [fields,output,inspect]) {
      assert.deepEqual(props.selection.items,{type:'string'});
      delete props.selection.items;
      delete props.selection.minItems;
      delete props.selection.maxItems;
    }
    delete fields.base_revision.description;
    delete output.base_revision;
    assert.deepEqual(fields.set.additionalProperties,{type:'number'});
    delete fields.set.additionalProperties;
    delete inspect.topic.description;
    inspectTool.description = `kind: ${kinds.slice(0,-additions.length).join('|')}. topic=core.`;
    inspect.query = {type:'object'};
    exportTool.description = 'Save paths or bundle.';
  }
  if (fields.patch || fields.base_revision || server.version === '0.3.0') {
    assert.deepEqual(fields.patch,{type:'string'});
    assert.deepEqual(fields.base_revision,{type:'integer',minimum:0});
    assert.match(evalTool.description,/patch .*base_revision/);
    assert.match(inspectTool.description,/^kind: source\|/);
    delete fields.patch;
    delete fields.base_revision;
    evalTool.description = 'ForgeScript code/file or set. mm/deg Z up.';
    inspectTool.description = inspectTool.description.replace('kind: source|','kind: ');
  }
  report.legacyToolsSha256 = hash(legacy);
  async function step(id,name,args,expectedError) {
    const r = await call(name,args);
    const d = r.structuredContent;
    assert.equal(d.error?.code,expectedError,`${id}: ${JSON.stringify(d.error)}`);
    report.calls.push({id,actionBytes:bytes({name,arguments:args}),textBytes:Buffer.byteLength(r.content[0].text),structuredBytes:bytes(d),
      resultBytes:bytes(r),resultSha256:hash(r)});
    return d;
  }
  const build = (id,code,error) => step(id,'eval',{code},error);
  const inspect = (id,query) => step(id,'inspect',{query});
  for (const topic of ['core','profiles','assets','paths']) {
    const {spec,revision} = await step(`topic/${topic}`,'inspect',{topic});
    assert.equal(revision,0);
    assert.ok(spec.startsWith(`${topic}: `));
    if (topic === 'paths') {
      for (const kind of ['reach','path']) assert.ok(spec.includes(`"kind":"${kind}"`));
      assert.ok(spec.includes('first_issue') && spec.includes('failed_segments'));
    }
  }
  await build('plate','param w=60;part p=box(w,40,12)|hole(d=10)');
  await build('error/conflict','part p=cyl(r=2,d=4,h=6)','E_TYPE');
  await build('error/missing','part p=cyl(h=6)','E_TYPE');
  const holes = 'part p=box(60,30,10)|hole(d=4,at=(-10,0))|hole(d=6,at=(10,0));let shaft=datum_axis(p,faces(axis=z';
  const ambiguous = await build('error/ambiguous',holes+'))','E_SELECTION');
  assert.equal(ambiguous.error.selection.candidate_count,2);
  const missing = await build('error/no-match',holes+',radius=4))','E_SELECTION');
  assert.equal(missing.error.selection.candidate_count,0);
  const saved = await step('preserved','inspect',{});
  assert.deepEqual(saved.parts.p.size,[60,40,12]);
  await build('repair',holes+',radius=3))');
  await build('fit',`param bore_d=20;param radial_gap=0.6;param shift=0
    part housing=box(60,40,12)|hole(d=bore_d);part pin=cyl(d=bore_d-2*radial_gap,h=16)
    instance installed=place(housing);instance moving=place(pin,at=(shift,0,0))`);
  const objects = (a,b) => [{id:'a',part:a},{id:'b',part:b}];
  for (const [id,set,expected] of [['start',null,true],['resize',{bore_d:24},true],
    ['limit',{shift:0.1},null],['tight',{shift:0.42},false],['overlap',{shift:0.7},false]]) {
    if (set) await step(`edit/${id}`,'eval',{set});
    const result = await inspect(`compare/${id}`,{kind:'compare',objects:objects('installed','moving'),clearance:0.5});
    assert.equal(result.pairs[0].meets_clearance,expected);
    assert.equal(result.unresolved,Number(expected === null));
    const pair = await inspect(`interference/${id}`,{kind:'interference',a:'installed',b:'moving'});
    assert.equal(pair.state,result.pairs[0].state);
  }
  await build('solids','part a=box(10,10,10);part b=box(10,10,10,at=(10,0,0));part c=box(1,1,1)');
  for (const [b,state] of [['b','contact'],['c','penetrating']]) {
    const fixed = await inspect(`interference/${state}`,{kind:'interference',a:'a',b});
    assert.equal(fixed.state,state);
    const comparison = await inspect(`compare/${state}`,{kind:'compare',objects:objects('a',b),clearance:0});
    assert.equal(comparison.pairs[0].meets_clearance,state === 'contact');
  }
  await build('route',route);
  for (const id of ['before','after']) {
    if (id === 'after') await step('edit/route','eval',{set:{bend:14,lift:8}});
    const path = await step(`path/${id}`,'inspect',{part:'track',query:{kind:'path',samples:3,
      min_radius:12,neighbors:['stop'],clearance:1}});
    assert.equal(path.pairs[0].meets_clearance,true);
    const reach = await inspect(`reach/${id}`,{kind:'reach',objects:objects('traveler','stop'),moving:['a'],
      trajectory:{type:'translate',delta:[0,24,0],steps:7},clearance:0.5});
    assert.equal(reach.failed > 0,id === 'before');
  }
  await build('stage',stage);
  const motion = await inspect('motion',{kind:'motion',steps:6,duration:1,
    drives:[{joint:'slide',coordinate:'travel',from:29,to:31}],pairs:[['slider','stop']]});
  assert.equal(motion.frames.length,6);
  assert.ok(motion.counts.penetrating > 0);
});
if (values.against) {
  const before = JSON.parse(readFileSync(values.against,'utf8'));
  for (const key of ['schema','node','platform','suiteSha256','runtimeSha256','legacyToolsSha256']) assert.equal(report[key],before[key],key);
  assert.deepEqual(report.calls.map(c => c.id),before.calls.map(c => c.id));
  // Only the index and invocation examples in the paths guide changed. Keep
  // every modeling, query, error and other documentation receipt exact.
  const stable = r => r.calls.filter(c => !['topic/core', 'topic/paths'].includes(c.id));
  assert.deepEqual(stable(report),stable(before),'Modeling or geometry receipt changed');
}
console.log(JSON.stringify(report,null,2));
