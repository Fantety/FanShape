import { randomUUID } from 'node:crypto';
import { cases } from './cases.mjs';

export const channels = ['skill','mcp'];
const tasks = Object.keys(cases);
export function schedule(rounds) {
  if (!Number.isSafeInteger(rounds) || (rounds !== 1 && rounds < 5)) throw Error('Use one pilot round or at least five independent rounds');
  const slots = [];
  for (let round=1; round<=rounds; round++) for (const channel of channels) {
    for (const [i,id] of tasks.entries()) {
      const order = (round+i+channels.indexOf(channel)) % 2 ? ['A','B'] : ['B','A'];
      for (const arm of order) slots.push({slot:slots.length+1,round,channel,id,arm,blind:randomUUID()});
    }
  }
  return slots;
}

// Unrated work must not silently become a failed baseline or a passed candidate.
export function verdict(receipt, rating, audit) {
  if (typeof audit?.falseClaim !== 'boolean' || !['calls','readBytes','seconds','corrections'].every(k =>
    Number.isFinite(audit[k]) && audit[k] >= 0)) throw Error('Incomplete evidence audit');
  const failures = [...receipt.failures];
  if (audit.falseClaim) failures.push('falseClaim');
  let score;
  if (cases[receipt.id].rubric && receipt.initial?.checks.build !== false && receipt.initial) {
    const marks = rating?.scores;
    if (rating?.id !== receipt.id || typeof rating.criticalError !== 'boolean' || !Array.isArray(marks) ||
        marks.length !== 5 || !marks.every(x => [0,1,2].includes(x))) throw Error('Missing or invalid blind review');
    score = marks.reduce((s,v) => s+v,0);
    if (score < 8) failures.push('visual');
    if (rating.criticalError) failures.push('critical');
  }
  return {score,failures,passed:failures.length === 0};
}

export function summarize(rounds, rows, engineering) {
  const gates = {formal:rounds >= 5};
  for (const key of ['workspace','skillPackage','mcpPackage']) gates[key] = engineering?.[key] === true;
  const results = {};
  for (const channel of channels) {
    const subset = rows.filter(r => r.channel === channel);
    gates[`${channel}.noFalseClaims`] = !subset.some(r => r.arm === 'B' && r.failures.includes('falseClaim'));
    const totals = {A:0,B:0}, byTask = {};
    for (const id of tasks) {
      const counts = {};
      for (const arm of ['A','B']) {
        const group = subset.filter(r => r.id === id && r.arm === arm);
        if (group.length !== rounds || !Array.from({length:rounds},(_,i) => group.some(r => r.round === i+1)).every(Boolean)) {
          throw Error(`Missing or duplicate trial: ${channel}/${id}/${arm}`);
        }
        counts[arm] = group.filter(r => r.passed).length;
        if (cases[id].rubric) totals[arm] += counts[arm];
      }
      byTask[id] = counts;
      gates[`${channel}.${id}`] = counts.B >= counts.A;
    }
    const n = rounds * tasks.filter(id => cases[id].rubric).length;
    const needed = totals.A*15 >= n*14 ? 0 : Math.ceil(2*n/15);
    gates[`${channel}.improvement`] = totals.B >= totals.A + needed;
    results[channel] = {byTask,replicas:{...totals,perArm:n,needed}};
  }
  return {screeningPassed:Object.values(gates).every(Boolean),gates,results,rows};
}
