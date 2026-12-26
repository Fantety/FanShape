// Engineering replay only. No agent has access to the fixture files.
import assert from 'node:assert/strict';
import { closeSync, copyFileSync, ftruncateSync, openSync, mkdtempSync, readFileSync, readdirSync, rmdirSync, unlinkSync, writeSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { withMcp } from '../benchmarks/agent/mcp.mjs';
import { digest } from '../benchmarks/agent/run.mjs';

const {values} = parseArgs({options:{exe:{type:'string'},skill:{type:'string'},baseline:{type:'boolean'}}});
const exe = resolve(values.exe ?? `target/release/fanshape${process.platform === 'win32'?'.exe':''}`);
const runtime = join(dirname(exe),'runtime','bin');
const load = name => readFileSync(new URL(name,import.meta.url),'utf8').replaceAll('\r\n','\n');
const bytes = data => Buffer.byteLength(JSON.stringify(data));
const hash = data => digest(JSON.stringify(data));
const example = name => load(`../examples/${name}.iforge`);
const parts = Array.from({length:20},(_,i)=>`part p${i}=box(${i?'12':'w'},10,5,at=(${i*20},0,0))`);
const add = patch => ({patch, update:src=>src+'\n'+patch});
function extend(name,after,suffix) {
  return {patch:`extend ${name} ${suffix}`,update:src=>{
    assert.equal(src.split(after).length,2,after);
    return src.replace(after,after+' '+suffix);
  }};
}
const seed = 'param w=12\n'+parts[0], full = ['param w=12',...parts].join('\n');
const cases = {
  growth: [seed,...parts.slice(1).map(add)],
  inline: [full,extend('p0',parts[0],'| hole(d=4)')],
  multiline: [full,extend('p0',parts[0],'| hole(\n  d=4)')],
  assembly: [example('fixture'),extend('dowel','chamfer(top_outer,0.6)','| hole(d=2)'),{set:{lift:3}}],
  sketch: [example('projected-cover'),extend('cover','chamfer(top_outer,0.8)','| move(0,0,2)'),{set:{pitch:46}}],
  linked: [example('paired-units'),extend('plate','box(110,42,6,z0=-6)','| fillet(vertical,1)'),{set:{pitch:55}}],
  repair: [seed,{...add('part bad=box(missing,1,1)'),error:'E_DEPENDENCY'},add('part good=box(w,1,1)')],
  chain: [seed,...Array.from({length:12},()=>({patch:'extend p0 | move(1,0,0)',update:src=>src+' | move(1,0,0)'}))],
  parameter: [full,{patch:null,update:src=>src.replace('w=12','w=13'),set:{w:13}}],
};
const report = {
  schema:'fanshape.incremental.v1', node:process.version, platform:`${process.platform}-${process.arch}`,
  executableSha256:digest(readFileSync(exe)), runtimeSha256:hash(readdirSync(runtime).sort().map(n=>[n,digest(readFileSync(join(runtime,n)))])),
  skillSha256:values.skill ? digest(readFileSync(values.skill)) : null,
  suiteSha256:hash([load(import.meta.url),load('../benchmarks/agent/mcp.mjs'),example('locating-unit'),cases]), cases:{},
};
const dir = mkdtempSync(join(tmpdir(),'fanshape-edits-'));
const file = join(dir,'base.iforge'), linked=join(dir,'locating-unit.iforge');
const modes = values.baseline ? ['code','file'] : ['code','file','patch'];
// Local edits preserve the common prefix. A length-changing insertion also
// moves the suffix; include that real file I/O, but not in MCP traffic.
function editFile(before,after) {
  const a=Buffer.from(before), b=Buffer.from(after);
  let start=0,end=b.length;
  while(start<Math.min(a.length,b.length) && a[start]===b[start]) start++;
  if(a.length===b.length) while(end>start && a[end-1]===b[end-1]) end--;
  const fd=openSync(file,before?'r+':'w');
  try {
    for(let i=start;i<end;) {
      const n=writeSync(fd,b,i,end-i,i);
      assert.ok(n>0);
      i+=n;
    }
    if(b.length<a.length) ftruncateSync(fd,b.length);
  } finally { closeSync(fd); }
  return end-start;
}
// Measure profile separately, so enabling timings cannot inflate the traffic comparison.
async function replay(id,mode,[initial,...steps],profile) {
  return withMcp(exe,async(call,tools,server)=>{
    report.toolsSha256=hash(tools); report.server=server;
    const rows=[];
    let source='',rev=0, disk='';
    for (const step of [{update:()=>initial},...steps]) {
      const start=performance.now();
      let args, written=0;
      const next = step.update?.(source) ?? source;
      if(step.set && (!step.update || mode==='set')) args={set:step.set};
      else if(mode==='file') {
        written=editFile(disk,next);
        disk=next; args={file};
      } else if(mode==='patch' && rev) args={patch:step.patch,base_revision:rev};
      else args=id==='linked'?{code:next,base_dir:dir}:{code:next};
      if(profile) args.profile=true;
      const result=await call('eval',args), d=result.structuredContent;
      assert.equal(d.error?.code,step.error,`${id}/${mode}: ${JSON.stringify(d.error)}`);
      if(!d.error){source=next;rev++;assert.equal(d.valid,true);}
      const row={revision:d.revision,actionBytes:bytes({name:'eval',arguments:args}),resultBytes:bytes(result),
        diskBytes:written,elapsedMs:performance.now()-start,rebuilt:d.rebuilt?.length ?? Object.keys(d.reused_features??{}).length,
        reused:Object.values(d.reused_features??{}).reduce((n,v)=>n+v,0),failure:Number(result.isError),validation:Object.keys(d.validation??{}).length};
      if(profile && !d.error) {row.buildMs=d.profile.build_ms;assert.ok(Number.isFinite(row.buildMs));}
      rows.push(row);
    }
    // The final oracle is not a design turn. Keep its traffic separately visible.
    const evidence=await call('inspect',{});
    const check=evidence.structuredContent;
    assert.ok(check.parts && !check.error);
    return {rows,model:hash([check.parts,check.params]),oracleBytes:bytes(evidence)+bytes({name:'inspect',arguments:{}})};
  });
}
try {
  copyFileSync(new URL('../examples/locating-unit.iforge',import.meta.url),linked);
  for(const [id,steps] of Object.entries(cases)) {
    const runs=report.cases[id]={};
    for(const mode of id==='parameter'?['code','file','set']:modes) {
      const {rows,model,oracleBytes}=await replay(id,mode,steps,false);
      const timed=await replay(id,mode,steps,true);
      assert.equal(model,timed.model);assert.equal(model,runs.code?.model??model,`${id}/${mode} geometry`);
      rows.forEach((row,i)=>{row.buildMs=timed.rows[i].buildMs;});
      const totals=Object.fromEntries(['actionBytes','resultBytes','diskBytes','elapsedMs','buildMs','rebuilt','reused','failure'].map(k=>[k,rows.reduce((n,r)=>n+(r[k]??0),0)]));
      runs[mode]={totals,model,oracleBytes,rows};
    }
  }
} finally {
  for(const p of [linked,file]) {try{unlinkSync(p);}catch(e){if(e.code!=='ENOENT')throw e;}}
  rmdirSync(dir);
}
const {growth,inline}=report.cases;
const before=growth.code.totals;
assert.equal(before.rebuilt,20);
if(process.platform==='win32' && process.arch==='x64') assert.deepEqual([before.actionBytes,before.resultBytes],[8255,76662]);
if(!values.baseline){
  const after=growth.patch.totals;
  assert.ok(after.actionBytes<=before.actionBytes*0.30);
  assert.ok((after.actionBytes+after.resultBytes)*2<=before.actionBytes+before.resultBytes);
  assert.equal(after.rebuilt,20);
  assert.equal(growth.patch.rows.at(-1).validation,1);
  assert.equal(inline.patch.rows.at(-1).rebuilt,1);
  const {assembly,repair,multiline}=report.cases;
  assert.equal(assembly.patch.rows[1].rebuilt,1);
  assert.equal(assembly.patch.rows[1].validation,2);
  assert.equal(assembly.patch.rows[2].rebuilt,0);
  assert.equal(repair.patch.totals.failure,1);
  assert.equal(multiline.patch.model,inline.patch.model);
  for(const mode of ['code','file','patch']) assert.equal(multiline[mode].rows.at(-1).rebuilt,1);
  assert.equal(multiline.patch.rows.at(-1).validation,1);
  report.growthSavings={request:1-after.actionBytes/before.actionBytes,
    combined:1-(after.actionBytes+after.resultBytes)/(before.actionBytes+before.resultBytes)};
}
console.log(JSON.stringify(report,null,2));
