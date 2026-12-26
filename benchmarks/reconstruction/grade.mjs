// Post-submission verifier only. Uses the same offline reference binary for both
// products, never an actor session or a participant-supplied command or path.
import { join } from 'node:path';
import { withMcp } from '../agent/mcp.mjs';
import { digest } from '../agent/run.mjs';
import { cases } from './cases.mjs';

const near = (a,b,t=0.001) => Number.isFinite(a) && Math.abs(a-b) <= t;
const vector = (a,b) => a?.length === b.length && b.every((n,i) => near(a[i], n));
const relative = (a,b) => near(a,b,b*1e-6);
const plane = (faces,point,normal,size) => faces.some(f => f.kind === 'plane' && vector(f.axis,normal) &&
  vector(f.centroid,point) && relative(f.area,size));
const bottom = [0,0,-1];
const bore = (holes,x,y,d,h) => holes.some(f => f.kind === 'through' && near(f.diameter,d) && near(f.depth,h) &&
  vector(f.start?.slice(0,2),[x,y]) && near(Math.abs(f.axis?.[2]),1));

// Check all visible bodies, including optional detail. Page by both compare
// limits; a missing pair or an indeterminate measurement cannot be a clean run.
async function pairs(names, inspect) {
  const results = [];
  let ids = new Set(), batch = [];
  async function flush() {
    if (!batch.length) return;
    const objects = [...ids].map(id => ({id,part:id}));
    const data = await inspect({kind:'compare', objects, pairs:batch});
    if (data.pairs?.length !== batch.length) throw Error('Incomplete compare receipt');
    for (const [i,{a,b,state,distance,common_volume,meets_clearance}] of data.pairs.entries()) {
      if (a !== batch[i][0] || b !== batch[i][1]) throw Error('Mismatched pair');
      results.push({a,b,state,distance,common_volume,meets_clearance});
    }
    ids = new Set(); batch = [];
  }
  for (const [i,a] of names.entries()) for (const b of names.slice(i+1)) {
    const added = Number(!ids.has(a)) + Number(!ids.has(b));
    if (batch.length === 64 || ids.size + added > 16) await flush();
    ids.add(a); ids.add(b); batch.push([a,b]);
  }
  await flush();
  return results;
}

async function measure(id, value, parts, inspect) {
  const names = Object.keys(parts);
  const measured = await pairs(names,inspect);
  const contact = (a,b) => measured.some(p => p.state === 'contact' &&
    ((p.a === a && p.b === b) || (p.a === b && p.b === a)));
  const gap = async (a,b,clearance) => {
    if (!parts[a] || !parts[b]) return false;
    const r = await inspect({kind:'compare',objects:[a,b].map(id => ({id,part:id})),clearance});
    return r.pairs?.[0]?.meets_clearance === true;
  };
  const bounds = (name,lo,hi) => vector(parts[name]?.bbox?.[0],lo) && vector(parts[name]?.bbox?.[1],hi);
  const faces = async name => parts[name] ? (await inspect({kind:'faces'},name)).faces : [];
  const holes = async name => parts[name] ? (await inspect({kind:'features',type:'hole',subtype:'through',limit:64},name)).features : [];
  const checks = {
    solids:names.length > 0 && names.every(n => parts[n].solids === 1 && parts[n].volume > 0),
    interference:measured.every(p => ['contact','separated'].includes(p.state) && p.meets_clearance === true),
  };
  if (id === 'module') {
    const mounts = await holes('board'), end = await faces('lead'), jack = await faces('socket');
    checks.board = bounds('board',[-30,-18,0],[30,18,2]);
    checks.mounts = [-25,25].every(x => [-13,13].every(y => bore(mounts,x,y,3,2)));
    checks.socket = bounds('socket',[-30,-6,2],[-16,6,10]) && contact('socket','board') &&
      plane(jack,[-20,0,6],[-1,0,0],32) && plane(jack,[-25,0,4],[0,0,1],80) &&
      plane(jack,[-25,0,8],bottom,80) && jack.some(f => f.wires === 2 && near(f.centroid[0],-30));
    checks.pad = bounds('pad',[13,-6,2],[23,6,2+value]) && contact('pad','board');
    checks.row = [-6,0,6].every((x,i) => bounds(`p${i+1}`,[x-1,-13,2],[x+1,-11,8]) && contact(`p${i+1}`,'board'));
    checks.ends = contact('lead','socket') && contact('lead','pad') &&
      plane(end,[-23,0,10],bottom,Math.PI) && plane(end,[18,0,2+value],bottom,Math.PI);
  } else if (id === 'pipe') {
    const end = await faces('hose');
    for (const [name,x] of [['inlet',-value/2],['outlet',value/2]]) {
      checks[name] = bounds(name,[x-6,-8,0],[x+6,8,12]) && bore(await holes(name),x,0,4,12);
      checks[`${name}.joint`] = contact('hose',name) && plane(end,[x,0,12],bottom,12*Math.PI);
    }
    // Two 12 mm verticals, two quarter circles and the straight upper span.
    checks.tube = bounds('hose',[-value/2-4,-4,12],[value/2+4,4,36]) &&
      relative(parts.hose.volume,12*Math.PI*(24+8*Math.PI+value-16));
    checks.bends = end.filter(f => f.kind === 'torus' && near(f.radius,8)).length === 4;
    checks.guard = bounds('guard',[-7,-10,0],[7,10,24]) && await gap('hose','guard',3);
  } else if (id === 'tray') {
    const fs = await faces('housing');
    const inner = (i,n,pos) => fs.some(f => f.kind === 'plane' && near(f.axis[i],n) && near(f.centroid[i],pos));
    checks.housing = bounds('housing',[-24,-17,0],[24,17,18]) && inner(2,1,value) &&
      fs.filter(f => f.kind === 'cylinder' && near(f.radius,5) && near(Math.abs(f.axis[2]),1)).length === 4 &&
      [-1,1].every(s => inner(0,-s,s*(24-value)) && inner(1,-s,s*(17-value)));
    checks.window = [-6,6].every(x => plane(fs,[x,-17+value/2,10],[-Math.sign(x),0,0],6*value)) &&
      [7,13].every(z => plane(fs,[0,-17+value/2,z],[0,0,z === 7 ? 1 : -1],12*value));
    checks.load = bounds('load',[-19,-12,value+2],[19,12,value+11]) && await gap('load','housing',1.5);
    for (const [name,x] of [['left',-14],['right',14]]) {
      checks[name] = bounds(name,[x-2,-10,value],[x+2,10,value+2]) && contact(name,'load') && contact(name,'housing');
    }
  } else if (id === 'envelope') {
    checks.envelope = names.length === 1 && bounds('envelope',[-value/2,-15,0],[value/2,15,26]) &&
      relative(parts.envelope.volume,value*30*26);
  } else throw Error('Unknown task');
  return {checks, pairs:measured};
}

export async function render(call, task, parts, dir) {
  const colors = Object.fromEntries(Object.keys(parts).map(n => [n,[182,196,207]]));
  for (const [i,direction] of task.directions.entries()) {
    const preview = {direction, center:task.center, span:task.span, colors};
    if (task.cutaway && i === 1) preview.clip = {normal:[0,-1,0],offset:0};
    const path = join(dir,`view-${i+1}.png`);
    const r = await call('export',{paths:[path],size:768,preview});
    if (r.isError || r.content[1]?.type !== 'image') throw Error(`Missing comparison view: ${JSON.stringify(r.structuredContent.error)}`);
  }
}

export async function grade(exe, id, code, dir) {
  const task = cases[id];
  if (!Object.hasOwn(cases,id)) throw Error('Unknown task');
  const result = {id,sourceSha256:digest(code),failures:[]};
  // No dependency reads, including absolute ones. External declarations are the only
  // file-bearing form; reject them before handing a submission to the interpreter.
  if (/\bexternal\b/.test(code.replace(/#[^\n]*/g,''))) return {...result,failures:['external']};
  for (const stage of ['initial','trial']) {
    const value = stage === 'initial' ? task.nominal : task.trial;
    result[stage] = await withMcp(exe,async call => {
      const args = stage === 'initial' ? {code} : {code,set:{[task.param]:value}};
      const r = await call('eval',args);
      if (!r.structuredContent.valid) return {checks:{build:false},error:r.structuredContent.error?.code};
      const inspect = async (query,part) => {
        const reply = await call('inspect',{query,part});
        if (reply.isError) throw Error(`Verifier query failed: ${JSON.stringify(reply.structuredContent.error)}`);
        return reply.structuredContent;
      };
      const {parts,params} = await inspect();
      if (dir && stage === 'initial') await render(call,task,parts,dir);
      const evidence = await measure(id,value,parts,inspect);
      evidence.checks.parameter = near(params[task.param],value,1e-9);
      evidence.checks.lint = (await call('inspect',{lint:true})).structuredContent.lint === true;
      return {...evidence,value};
    });
    for (const [key,ok] of Object.entries(result[stage].checks)) if (ok !== true) result.failures.push(`${stage}.${key}`);
    if (result[stage].checks.build === false) break;
  }
  return result;
}
