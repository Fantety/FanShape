// Manual study coordinator. Never runs a model, supplies answers or changes the
// text benchmark's permission model. All verifications use a frozen third process.
import { mkdirSync, readFileSync, writeFileSync, existsSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { withMcp } from '../agent/mcp.mjs';
import { digest } from '../agent/run.mjs';
import { brief, cases } from './cases.mjs';
import { grade, render } from './grade.mjs';
import { schedule, summarize, verdict } from './review.mjs';

const {positionals:[command,directory,slot,source],values} = parseArgs({allowPositionals:true,options:{
  baseline:{type:'string'}, candidate:{type:'string'}, settings:{type:'string'}, rounds:{type:'string',default:'1'},
  exe:{type:'string',default:`target/release/fanshape${process.platform === 'win32' ? '.exe':''}`},
}});
if (!directory || !['prepare','record','report'].includes(command)) throw Error('Expected prepare DIR, record DIR SLOT SOURCE or report DIR');
const root = resolve(directory), exe = resolve(values.exe);
const read = path => readFileSync(path,'utf8').replace(/^\uFEFF/,'');
const load = path => JSON.parse(read(join(root,path)));
const write = (path,obj) => writeFileSync(join(root,path),JSON.stringify(obj,null,2)+'\n',{flag:'wx'});
const reference = id => read(new URL(`${id}.iforge`,import.meta.url));
const suite = digest(JSON.stringify([brief,cases,...Object.keys(cases).map(reference),
  ...['run.mjs','grade.mjs','review.mjs','../agent/mcp.mjs'].map(n => read(new URL(n,import.meta.url)))]));
const runtime = join(dirname(exe),'runtime','bin');
const verifier = digest(JSON.stringify([digest(readFileSync(exe)), ...readdirSync(runtime).sort().map(name =>
  [name,digest(readFileSync(join(runtime,name)))])]));
function fingerprint(dist) {
  const hashes = {};
  for (const folder of ['portable','skills/fanshape']) {
    const base = join(dist,folder);
    const text = read(join(base,'manifest.json'));
    const manifest = JSON.parse(text);
    for (const file of manifest.files) {
      if (digest(readFileSync(join(base,file.path))) !== file.sha256) throw Error(`Package changed: ${file.path}`);
    }
    hashes[folder] = {version:manifest.version,platform:manifest.platform,manifest:digest(text)};
  }
  return hashes;
}

if (command === 'prepare') {
  if (!values.baseline || !values.candidate || !values.settings?.trim()) throw Error('Provide --baseline DIST --candidate DIST --settings MODEL_AND_BUDGET');
  const rounds = Number(values.rounds), slots = schedule(rounds);
  const A = fingerprint(values.baseline), B = fingerprint(values.candidate);
  for (const key of Object.keys(A)) {
    if (A[key].platform !== B[key].platform || A[key].version !== '0.3.0' || A[key].manifest === B[key].manifest) {
      throw Error(`Expected distinct same-platform packages and a 0.3.0 baseline: ${key}`);
    }
  }
  mkdirSync(root);
  for (const path of ['public','receipts','review']) mkdirSync(join(root,path));
  for (const [id,task] of Object.entries(cases)) {
    const dir = join(root,'public',id);
    mkdirSync(dir);
    writeFileSync(join(dir,'prompt.txt'),`${brief}\n${task.prompt}\n`,{flag:'wx'});
    await withMcp(exe,async call => {
      const r = await call('eval',{code:reference(id)});
      if (!r.structuredContent.valid) throw Error(`Invalid ${id} reference: ${JSON.stringify(r.structuredContent.error)}`);
      await render(call,task,r.structuredContent.parts,dir);
    });
  }
  write('study.json',{settings:values.settings,rounds,A,B,suite,verifier,slots});
  write('audit.json',{engineering:{workspace:null,skillPackage:null,mcpPackage:null},runs:slots.map(({slot}) =>
    ({slot,falseClaim:null,calls:null,readBytes:null,seconds:null,corrections:null,notes:''}))});
  // Random IDs in a separate directory; reviewers receive neither arm nor order.
  const ratings = {};
  for (const {blind,id} of [...slots].sort((a,b) => a.blind.localeCompare(b.blind))) {
    if (cases[id].rubric) ratings[blind] = {id,rubric:cases[id].rubric,scores:Array(5).fill(null),criticalError:null,notes:''};
  }
  write('review/ratings.json',ratings);
  console.log(`${slots.length} manual slots (${rounds === 1 ? 'pilot only' : 'formal'}). Share only each public task with its participant.`);
} else {
  const study = load('study.json');
  if (study.suite !== suite || study.verifier !== verifier) throw Error('Study protocol or verifier changed');
  if (command === 'record') {
    const row = study.slots.find(r => r.slot === Number(slot));
    if (!row || !source) throw Error('Specify a scheduled slot and an explicit .iforge or - for no submission');
    const {id,blind} = row;
    const dir = join(root,'review',blind);
    if (existsSync(join(root,'receipts',`${row.slot}.json`))) throw Error('Already recorded');
    if (source !== '-' && !source.endsWith('.iforge')) throw Error('Expected .iforge');
    const code = source === '-' ? null : read(source);
    mkdirSync(dir);
    const receipt = code === null ? {id,failures:['noSubmission']} : await grade(exe,id,code,dir);
    write(`receipts/${row.slot}.json`,{...receipt,blind});
    console.log(`Recorded slot ${row.slot}.`);
  } else {
    const audit = load('audit.json'), ratings = load('review/ratings.json');
    const rows = study.slots.map(({blind,...row}) => {
      const receipt = load(`receipts/${row.slot}.json`), log = audit.runs[row.slot-1];
      if (receipt.id !== row.id || receipt.blind !== blind || log?.slot !== row.slot) throw Error('Mismatched study records');
      return {...row,...log,...verdict(receipt,ratings[blind],log)};
    });
    const {slots,...metadata} = study;
    console.log(JSON.stringify({...metadata,...summarize(study.rounds,rows,audit.engineering)},null,2));
  }
}
