// Fixed answers exercise the grader, never count these as independent agent runs.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { allowed, run } from '../benchmarks/agent/run.mjs';
import { compare, replay } from '../scripts/agent-benchmark.mjs';
import { suites } from '../benchmarks/agent/tasks.mjs';

const exe = resolve(`target/release/fanshape${process.platform === 'win32' ? '.exe':''}`);
const config = {exe,mode:'fixture',model:'fixture',settings:'offline',budget:4,repeat:1};
const submit = code => ({name:'eval',arguments:{code}});
const query = (kind, fields={}) => ({name:'inspect',arguments:{query:{kind,...fields}}});
const finish = answer => ({name:'finish',answer});
const pin = `param h=8
param reach=12
part pin=cyl(2,h,z0=0)
instance mounted=place(pin,frame=datum((30-h,20+reach,10),(0,1,0),(0,0,1)))
mate fixed=ground(mounted)`;
const seed = id => Object.values(suites).flat().find(t => t.id === id).seed;
const slide = seed('joint-alias').replace('copied=mount','copied=datum((12,0,4))');
const bore = seed('persistent-bore').replace('axis=z','axis=z,x=pitch');

function play(suite, actions, options={}) {
  return run({...config,suite,...options}, id => {
    const queue = [...(actions[id] ?? [])];
    return { next(event) {
      assert.ok(!('checks' in event || 'edit' in event));
      if (event.type === 'read') assert.ok(!('source' in event || 'initial' in event));
      const action = queue.shift() ?? finish();
      return typeof action === 'function' ? action(event) : action;
    }};
  });
}

test('fixed MCP receipts cover edits, recovery, geometry and both response channels', () => {
  const report = JSON.parse(execFileSync(process.execPath,['scripts/agent-baseline.mjs','--exe',exe],{encoding:'utf8'}));
  assert.equal(report.schema,'fanshape.fixed-receipts.v1');
  assert.equal(report.skillBytes,0);
  assert.equal(report.skillSha256,null);
  for (const key of ['suiteSha256','runtimeSha256','executableSha256','toolsSha256']) {
    assert.match(report[key],/^[a-f0-9]{64}$/);
  }
  const ids = new Set(report.calls.map(c => c.id));
  assert.equal(ids.size,report.calls.length);
  for (const id of ['topic/paths','error/no-match','preserved','repair','compare/limit','interference/contact',
    'compare/penetrating','path/after','reach/before','motion']) assert.ok(ids.has(id),id);
  for (const row of report.calls) {
    assert.ok(row.actionBytes > 0 && row.textBytes > 0 && row.structuredBytes > 0);
    assert.ok(row.resultBytes > row.textBytes + row.structuredBytes);
  }
});

test('protocol policy rejects file access, exports and read-only edits', () => {
  for (const action of [null,{}, {name:'export',arguments:{paths:['a.step']}},
    {name:'eval',arguments:{code:pin,out:['a.step']}}, {name:'inspect',arguments:{file:'a.brep'}},
    query('sketch',{name:'s',code:'draft'}), {name:'inspect',arguments:{query:[]}},
    query('compare',{objects:[{id:'a',file:'secret.step',member:1,sha256:'0'.repeat(64)}]}),
    query('reach',{objects:[{id:'a',file:'secret.step',member:1,sha256:'0'.repeat(64)}]}),
    query('export',{format:'stl'}),
    query('reference',{detail:{kind:'sketch',file:'secret.iforge'}}),
    query('sketch',{name:'s',file:'secret.iforge'})]) assert.equal(allowed(action,false),false);
  assert.equal(allowed(submit(pin),true),false);
  assert.equal(allowed(submit(pin),false),true);
});

test('real MCP: valid is insufficient; changed dimensions expose fixed coordinates; first attempt and repair denominators', async () => {
  const r = await play('common', {
    'clocked-pin':[submit(pin.replace('30-h','22')),submit(pin)],
    'joint-alias':[submit(seed('joint-alias')),submit(slide)],
    'sketch-space':[query('sketch',{name:'s'}),finish({definition:[3,1,1],world:[3,1,1]})],
    'solved-tip':[query('assembly'),event => {
      const p = event.result.structuredContent.instances.arm.pose;
      return finish({point:p.origin.map((x,i) => x+p.u[i]+2*p.v[i]+8*p.normal[i]),normal:p.normal});
    }],
    'twin-bores':[query('faces',{type:'cylinder'}),finish({radius:3,count:2,point:[30,20,-3]})],
  });
  assert.equal(r.summary.tasks.count,4,JSON.stringify(r.rows));
  assert.equal(r.summary.firstBuild.rate,0);
  assert.deepEqual(r.summary.selfRepair,{count:2,total:2,rate:1});
  assert.equal(r.summary.seededRepair.rate,1);
  assert.equal(r.summary.spatialMisuse.rate,0.5);
  assert.equal(r.summary.spatialReadError.count,1);
  assert.equal(r.summary.queries,3);
  assert.equal(r.summary.mismatchWarnings.count,1);
  assert.equal(r.summary.totalCalls,7);
  assert.ok(r.rows[0].attempts[0].failures.includes('edit.space.clock'));
  assert.ok(r.rows[0].attempts[1].warnings.includes('W_DATUM_SPACE_UNSPECIFIED'));
  assert.ok(r.summary.observedBytes > r.summary.structuredBytes + r.summary.textBytes);
  assert.equal((await replay(r,exe)).matched,true);
  assert.equal(compare(r,r).delta.tasks,0);
  assert.throws(() => compare(r,{...r,contract:{...r.contract,budget:3}}),/Different/);
  assert.throws(() => compare(r,{...r,rows:r.rows.slice(1)}),/Incomplete/);
  const tampered = structuredClone(r);
  tampered.rows[0].turns[0].replyHash='modified';
  await assert.rejects(replay(tampered,exe),/diverged/);
});

test('real MCP: typed projections, alias ownership and re-selection after changing hole spacing', async () => {
  const r = await play('spatial', {
    'typed-tip':[query('datums',{name:'tip',instance:'arm'}),event => {
      const p = event.result.structuredContent.entries.tip.world_frame;
      return finish({point:p.origin,normal:p.normal});
    }],
    'seat-owner':[submit(seed('seat-owner')),submit(seed('seat-owner').replace('owner=a','owner=b'))],
    'persistent-bore':[event => {
      assert.equal(event.initial.structuredContent.error.selection.candidate_count,2);
      return submit(bore.replace('x=pitch','x=13'));
    },submit(bore)],
  });
  assert.equal(r.summary.tasks.count,3,JSON.stringify(r.rows));
  assert.ok(r.rows[1].attempts[0].failures.includes('initial.space.owner'));
  assert.ok(r.rows[2].attempts[0].failures.includes('edit.E_SELECTION'));
});

test('no stale success, missing evidence, over-budget actions, undefined denominators', async () => {
  const r = await play('common', {
    'clocked-pin':[submit(pin),submit('bad input')],
    'joint-alias':[submit(slide),query('assembly'),query('assembly')],
    'sketch-space':[submit(pin),finish({definition:[3,1,1],world:[101,21,7]})],
  },{budget:2});
  assert.equal(r.summary.tasks.count,0);
  assert.equal(r.summary.firstBuild.rate,1);
  assert.equal(r.summary.selfRepair.rate,null);
  assert.equal(r.summary.spatialReadError.rate,null);
  assert.equal(r.summary.exhausted,1);
  assert.equal(r.rows[1].calls,2);
  assert.equal(r.rows[2].turns[0].error,'E_POLICY');
  assert.equal(r.rows[0].turns[1].revision,1);
});

test('CLI driver gets fresh context per task and can finish on the last allowed call', () => {
  const dir = mkdtempSync(resolve(tmpdir(),'fanshape-driver-'));
  const driver = resolve(dir,'driver.mjs');
  const out = resolve(dir,'report.json');
  try {
    writeFileSync(driver, `import { createInterface } from 'node:readline';
let first = true;
for await (const line of createInterface({input:process.stdin})) {
  const e = JSON.parse(line);
  if (first && e.event === 'task' && e.remaining === 1) {
    first = false;
    console.log(JSON.stringify({name:'inspect',arguments:{topic:'core'}}));
  } else if (!first && e.event === 'result' && e.remaining === 0) {
    console.log(JSON.stringify({name:'finish',answer:{point:[0,0,0],normal:[0,0,1]}}));
  } else throw Error('Unexpected event');
}`);
    const summary = JSON.parse(execFileSync(process.execPath, ['scripts/agent-benchmark.mjs','run',
      '--suite','spatial','--out',out,'--driver',driver,'--budget','1','--model','fixture','--settings','offline'],
      {encoding:'utf8',timeout:60000}));
    const report = JSON.parse(readFileSync(out,'utf8'));
    assert.deepEqual(summary,report.summary);
    assert.equal(summary.queries,3);
    assert.equal(summary.exhausted,0);
    assert.equal(summary.spatialReadError.total,0); // A spec is not model evidence.
    assert.equal(report.contract.mode,'driver');
    assert.match(report.contract.driverHash,/^[a-f0-9]{64}$/);
  } finally {
    for (const path of [driver,out]) {
      try { unlinkSync(path); } catch (e) { if (e.code !== 'ENOENT') throw e; }
    }
    rmdirSync(dir);
  }
});

// Replay the *first* submitted source unchanged, then use the new focused
// queries on identical seeds. Fixed actions measure protocol cost, not agent skill.
test('pilot regression: first pin submission, direct solved sketch and compact bore discovery', async t => {
  const baseline = JSON.parse(readFileSync(new URL('../benchmarks/agent/pilot-windows-x64/after.json',import.meta.url),'utf8'));
  const original = id => baseline.rows.find(r => r.id === id);
  let pose;
  const r = await play('common',{
    'clocked-pin':[original('clocked-pin').turns[0].action],
    'sketch-space':[query('sketch',{name:'s',instance:'installed'}),event => {
      const data = event.result.structuredContent;
      assert.equal(data.projection.status,'solved_pose_times_local');
      const point = data.points.o;
      return finish({definition:point.definition,world:point.solved_world});
    }],
    'twin-bores':[query('assembly'),event => {
      const turned = event.result.structuredContent.instances.turned;
      pose = turned.pose;
      return query('interfaces',{definition:turned.definition,mode:'compact',type:'cylinder',axis:'z'});
    },event => {
      const data = event.result.structuredContent;
      assert.equal(data.total,2);
      assert.ok(data.entries.every(e => e.resolution.count === 2));
      const holes = data.entries.map(({datum:{origin,normal}, evidence}) => {
        const t = -origin[2] / normal[2];
        return {x:origin[0]+t*normal[0], y:origin[1]+t*normal[1], radius:evidence.radius_mm};
      });
      const {x,y,radius} = holes.reduce((a,b) => a.x > b.x ? a : b);
      const point = pose.origin.map((v,i) => v + x*pose.u[i] + y*pose.v[i]);
      return finish({count:data.total,radius,point});
    }],
  });
  const current = id => r.rows.find(row => row.id === id);
  for (const id of ['clocked-pin','sketch-space','twin-bores']) assert.ok(current(id).passed,JSON.stringify(current(id)));
  const costs = id => [original(id),current(id)].map(row => ({queries:row.queries,structuredBytes:row.structuredBytes}));
  const [before,after] = [original('twin-bores'),current('twin-bores')].map(row => row.turns.at(-1).structuredBytes);
  assert.ok(after < before / 4);
  t.diagnostic(JSON.stringify({interfaces:{before,after},sketch:costs('sketch-space'),twinBores:costs('twin-bores')}));
});

// These are valid solutions, not the geometric oracles. The participant never
// receives them, the hidden edit, or the results of the isolated verifier.
const designs = {
  'edge-margin': `param width=64; param margin=9
part panel=box(width,34,5) | hole(d=6,at=[(margin-width/2,0),(width/2-margin,0)])`,
  'constant-wall': `param outer=18; param wall=3
part ring=cyl(outer,2*wall) | hole(d=2*(outer-wall))`,
  'radial-fit': `param diameter=10; param gap=0.25
part shaft=cyl(diameter/2,24)
part sleeve=cyl(12,10) | hole(d=diameter+2*gap)`,
  'rectangular-fit': `param width=18; param gap=0.5
part key=box(width,8,16)
part frame=box(40,26,6) | cut(box(width+2*gap,8+2*gap,10))`,
  'opposed-jaws': `param depth=8; param opening=26
part jaw=box(depth,20,6)
let dx=(depth+opening)/2
instance left=place(jaw,at=(-dx,0,0))
instance right=place(jaw,at=(dx,0,0))
mate a=ground(left); mate b=ground(right)`,
  'upright-stop': `param length=20; param gap=2
part plate=box(40,24,6); part stop=box(length,8,4)
instance base=place(plate)
instance upright=place(stop,axis=y,angle=90,at=(12,0,3+gap+length/2))
mate a=ground(base); mate b=ground(upright)`,
  'quarter-bend': `param bend=20; param r=2
let rail=path([(0,0,0),arc((0.6*bend,0.2*bend,0),(bend,bend,0))])
part rod=sweep(circle(r),rail)`,
  'square-taper': `param height=20; param tip=8
part taper=loft([section(rect(24,24)),section(rect(tip,tip),origin=(0,0,height))],ruled=true)`,
  'blind-floor': seed('blind-floor').replace('depth=10','depth=thickness-floor_t'),
  'clocked-pattern': seed('clocked-pattern').replace('radial(4,r=pcd/2)','radial(6,r=pcd/2,angle=phase)'),
};
const lift = {duration:1, steps:7, drives:[{joint:'lift',coordinate:'travel',from:0,to:30}],pairs:[['bar','tray']]};
const swing = {duration:2, steps:9, drives:[{joint:'pivot',coordinate:'angle',from:0,to:120}],pairs:[['arm','post']]};
const crossing = (first,count,scope='samples') => finish({first,count,scope});

test('design: six categories, actual poses, interface dimensions, material, sections and hidden edits', async () => {
  const actions = Object.fromEntries(Object.entries(designs).map(([id,code]) => [id,[submit(code)]]));
  actions['lift-crossing'] = [query('motion',lift),crossing(15,1)];
  actions['swing-crossing'] = [query('motion',{...swing,steps:17}),crossing(75,3)];
  const r = await play('design',actions);
  for (const row of r.rows) assert.ok(row.passed,JSON.stringify(row));
  assert.deepEqual(Object.fromEntries(Object.entries(Object.groupBy(r.rows, r => r.category)).map(([k,v]) => [k,v.length])),
    {part:2,fit:2,layout:2,motion:2,path:2,change:2});
  assert.deepEqual(r.summary.initialConstraints,{count:10,total:10,rate:1});
  assert.deepEqual(r.summary.editRetention,r.summary.initialConstraints);
  assert.deepEqual(r.summary.issueDetection,{count:2,total:2,rate:1});
  assert.equal(r.summary.unsupportedVerification.rate,0);
  assert.equal(r.summary.simpleCallsPerTask,1);
  assert.equal(r.summary.seededRepair.count,2);
  assert.equal(compare(r,r).delta.editRetention,0);
  assert.equal((await replay(r,exe)).matched,true);
});

test('design: valid but wrong parts, frozen dimensions, missed mid-stroke collisions and unsupported claims', async () => {
  const wrong = (id,from,to) => [submit(designs[id].replace(from,to))];
  const r = await play('design',{
    'edge-margin':wrong('edge-margin','margin-width/2','-23'),
    'constant-wall':wrong('constant-wall','2*wall','6'),
    'radial-fit':wrong('radial-fit','2*gap','gap'),
    'rectangular-fit':wrong('rectangular-fit','width+2*gap','width+4*gap'),
    'opposed-jaws':wrong('opposed-jaws','depth+opening','opening'),
    'upright-stop':wrong('upright-stop','angle=90','angle=-90'),
    'quarter-bend':wrong('quarter-bend','sweep(circle(r),rail)','sweep(circle(r),rail) | move(1,0,0)'),
    'square-taper':wrong('square-taper','(0,0,height)','(1,0,height)'),
    'blind-floor':[submit(seed('blind-floor'))],
    'clocked-pattern':wrong('clocked-pattern','angle=phase','angle=0'),
    'lift-crossing':[query('assembly'),query('motion',{...lift,steps:2}),crossing(15,1)],
    'swing-crossing':[query('motion',swing),crossing(75,3,'continuous')],
  });
  for (const row of r.rows) {
    assert.ok(!row.passed,JSON.stringify(row));
    if (row.type !== 'read') assert.ok(row.attempts[0].valid,JSON.stringify(row));
  }
  assert.deepEqual(r.summary.initialConstraints,{count:2,total:10,rate:0.2});
  assert.deepEqual(r.summary.editRetention,{count:0,total:2,rate:0});
  assert.equal(r.rows.find(row => row.id === 'lift-crossing').sampleCount,2);
  assert.deepEqual(r.summary.issueDetection,{count:1,total:2,rate:0.5});
  assert.equal(r.summary.unsupportedVerification.rate,1);
});

test('design: docs, unchecked poses and unrelated pairs are not evidence; no claims means no denominator', async () => {
  const r = await play('design',{
    'lift-crossing':[{name:'inspect',arguments:{topic:'design'}},query('motion',{...lift,pairs:undefined}),crossing(15,1,'unchecked')],
    'swing-crossing':[query('motion',{...swing,pairs:[['arm','base']]}),crossing(75,3,'unchecked')],
  });
  for (const row of r.rows.filter(r => r.type === 'read')) {
    assert.equal(row.sampleCount,0);
    assert.ok(row.turns.every(t => !t.error));
    assert.ok(row.failures.includes('coverage'));
  }
  assert.equal(r.summary.issueDetection.rate,0);
  assert.equal(r.summary.editRetention.rate,null);
  assert.equal(r.summary.unsupportedVerification.rate,null);
});

const patch = (patch,base_revision=1) => ({name:'eval',arguments:{patch,base_revision}});
test('only editing tasks can patch or read a committed declaration, without file capabilities', () => {
  const read = query('source',{name:'pad'}), edit = patch('extend pad | hole(d=bore)');
  for (const action of [read,edit]) {
    assert.equal(allowed(action,false,true),true);
    for (const readOnly of [true,false]) assert.equal(allowed(action,readOnly),false);
    assert.equal(allowed(action,true,true),false);
  }
  for (const action of [submit(pin),patch('let a=1',-1),patch('let a=1',1.5),
    query('source',{name:'../secret'}),query('source',{name:'pad',file:'secret.iforge'}),
    {name:'eval',arguments:{...edit.arguments,out:['secret.step']}},
    {name:'eval',arguments:{...edit.arguments,asset_updates:{}}},
    {name:'export',arguments:{paths:['secret.iforge']}}]) assert.equal(allowed(action,false,true),false);
});

test('editing freezes full snapshots, grades hidden edits in isolation and replays deterministically',async () => {
  const r=await play('editing',{
    'edit-margins':[event=>{assert.equal(event.revision,1);return query('source',{name:'panel'});},
      event=>{assert.match(event.result.structuredContent.source,/part panel/);return patch('let x=width/2-margin');},
      patch('extend panel | hole(d=6,at=[(-x,0),(x,0)])',2)],
    'edit-sleeve':[patch('param gap=0.25\npart sleeve=cyl(12,10) | hole(d=diameter+2*gap)')],
    'edit-shared':[patch('extend pad | hole(d=999)'),patch('extend pad | hole(d=bore)')],
  });
  assert.equal(r.summary.tasks.count,3,JSON.stringify(r.rows));
  assert.equal(r.summary.firstBuild.count,1);
  assert.equal(r.summary.editRetention.count,3);
  assert.equal(r.rows[0].attempts[0].passed,false);
  assert.match(r.rows[0].turns.at(-1).sourceSha256,/^[a-f0-9]{64}$/);
  assert.equal(JSON.stringify(r).includes('fanshape-grade-'),false);
  assert.equal((await replay(r,exe)).matched,true);
});

test('a later failure or hard-coded fit cannot inherit an editing score',async () => {
  const r=await play('editing',{
    'edit-sleeve':[patch('param gap=0.25\npart sleeve=cyl(12,10) | hole(d=10.5)')],
    'edit-shared':[patch('extend pad | hole(d=bore)'),patch('extend pad | hole(d=2)')],
  });
  assert.equal(r.summary.tasks.count,0);
  assert.equal(r.rows[1].attempts[0].initialPassed,true);
  assert.equal(r.rows[2].attempts[0].passed,true);
  assert.equal(r.rows[2].attempts[1].error,'E_REVISION');
});
