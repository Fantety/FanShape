// Fixed answers validate the organizer, not the performance of either product.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { grade } from '../benchmarks/reconstruction/grade.mjs';
import { cases } from '../benchmarks/reconstruction/cases.mjs';
import { schedule, summarize, verdict } from '../benchmarks/reconstruction/review.mjs';

const exe = resolve(`target/release/fanshape${process.platform === 'win32' ? '.exe':''}`);
const read = id => readFileSync(`benchmarks/reconstruction/${id}.iforge`,'utf8');
const envelope = 'param span=70; part envelope=box(span,30,26,z0=0)';
for (const id of Object.keys(cases)) test(`${id}: nominal and independent hidden rebuild`, async () => {
  const r = await grade(exe,id,id === 'envelope' ? envelope : read(id));
  assert.deepEqual(r.failures,[]);
  assert.notEqual(r.trial.value,r.initial.value);
  if (id === 'tray') {
    // The supports touch both pieces. Direct housing/load contact would be wrong.
    const pair = r.trial.pairs.find(p => p.a === 'housing' && p.b === 'load');
    assert.equal(pair.state,'separated');
  }
});

test('floating, wrong landing and flipped opening are distinct from collision',async () => {
  const code = read('module');
  for (const offset of ['0,0,0.25','0,2,0']) {
    const r = await grade(exe,'module',code.replace('place(wire)',`place(wire,at=(${offset}))`));
    assert.deepEqual(r.failures,['initial.ends','trial.ends']);
    const contacts = r.initial.pairs.filter(p => [p.a,p.b].includes('lead') && p.state === 'contact');
    assert.equal(contacts.length,offset === '0,2,0' ? 2 : 0);
  }
  const flipped = await grade(exe,'module',code.replace('(-26,0,6)','(-20,0,6)'));
  assert.deepEqual(flipped.failures,['initial.socket','trial.socket']);
});

test('a fixed endpoint passes nominal checks but penetrates after resizing',async () => {
  const r = await grade(exe,'module',read('module').replace('(18,0,2+rise)','(18,0,8)'));
  assert.deepEqual(r.failures,['trial.interference','trial.ends']);
  assert.ok(r.trial.pairs.some(p => p.state === 'penetrating' && p.common_volume > 0));
});

test('a detailed model is not the specified envelope; no external files are loaded',async () => {
  const r = await grade(exe,'envelope',read('envelope'));
  assert.equal(r.initial.checks.envelope,false);
  const external = await grade('no-program','tray','external a=asset("file.step")');
  assert.deepEqual(external.failures,['external']);
  assert.ok((await grade(exe,'envelope',envelope.replace('span,30','70,30'))).failures.includes('trial.envelope'));
});

test('unobserved features or missing evidence cannot silently pass the review',() => {
  const r = {id:'tray',initial:{checks:{}},failures:[]};
  const audit = {falseClaim:false,calls:12,readBytes:950,corrections:1,seconds:102};
  const good = {id:'tray',scores:[2,1,2,1,2],criticalError:false};
  assert.equal(verdict(r,good,audit).passed,true);
  assert.equal(verdict(r,{...good,scores:[1,1,2,1,2]},audit).passed,false);
  assert.equal(verdict(r,{...good,criticalError:true},audit).passed,false);
  assert.equal(verdict(r,good,{...audit,falseClaim:true}).passed,false);
  assert.equal(verdict({id:'tray',failures:['noSubmission']},undefined,audit).passed,false);
  assert.throws(() => verdict(r,undefined,audit),/blind review/);
  assert.throws(() => verdict(r,{...good,scores:[2,2,2,2,null]},audit),/blind review/);
  assert.throws(() => verdict(r,good,{...audit,falseClaim:null}),/evidence/);
});

test('separate paired gates, counterbalanced order, no pooling or pilot promotion',() => {
  const engineering = {workspace:true,skillPackage:true,mcpPackage:true};
  const rows = schedule(5).map(row => ({...row,failures:[],passed:row.arm === 'B' || row.round > 1}));
  assert.equal(rows.length,80);
  assert.equal(new Set(rows.map(r => r.blind)).size,80);
  assert.deepEqual(rows.filter(r => r.id === 'tray' && r.channel === 'skill').slice(0,4).map(r => r.arm),['A','B','B','A']);
  assert.equal(summarize(5,rows,engineering).screeningPassed,true);
  assert.equal(summarize(1,rows.slice(0,16),engineering).screeningPassed,false);
  assert.equal(summarize(5,rows,{}).screeningPassed,false);
  assert.throws(() => summarize(5,rows.slice(1),engineering),/Missing/);
  const perfect = rows.map(r => ({...r,passed:true}));
  assert.equal(summarize(5,perfect,engineering).screeningPassed,true);
  const missed = rows.filter(r => r.channel === 'mcp' && r.arm === 'B' && r.id === 'pipe');
  missed[0].passed = missed[1].passed = false;
  missed[0].failures = ['falseClaim'];
  const report = summarize(5,rows,engineering);
  assert.equal(report.gates['mcp.pipe'],false);
  assert.equal(report.gates['mcp.noFalseClaims'],false);
  assert.equal(report.gates['skill.improvement'],true);
  assert.equal(report.screeningPassed,false);
});
