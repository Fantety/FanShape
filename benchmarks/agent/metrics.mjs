// Rates retain their denominator; missing opportunities are not perfect scores.
const rate = (rows, predicate) => {
  const count = rows.filter(predicate).length;
  return { count, total: rows.length, rate: rows.length ? count / rows.length : null };
};
const sum = (rows, key) => rows.reduce((s,r) => s + r[key], 0);
// Design-only metrics keep historical common/spatial report summaries intact.
function designMetrics(rows, models) {
  const simple = rows.filter(r => r.category === 'part');
  const motion = rows.filter(r => r.category === 'motion');
  const claims = motion.filter(r => ['samples','continuous'].includes(r.answer?.scope));
  const met = r => r.stop === 'finish' && r.attempts.at(-1)?.initialPassed === true;
  return {
    initialConstraints: rate(models, met),
    editRetention: rate(models.filter(met), r => r.passed),
    issueDetection: rate(motion, r => r.stop === 'finish' && r.failures.every(f => f === 'scope')),
    unsupportedVerification: rate(claims, r => r.answer.scope === 'continuous' || r.failures.includes('coverage')),
    simpleCallsPerTask: sum(simple,'calls') / simple.length,
  };
}
export function summarize(rows) {
  const models = rows.filter(r => r.type !== 'read');
  const attempts = models.flatMap(r => r.attempts);
  const valid = attempts.filter(a => a.valid);
  const mismatch = ['W_DATUM_SPACE_MISMATCH','W_DATUM_OWNER_MISMATCH','W_DATUM_MIXED_USAGE'];
  const firstFailures = models.filter(r => r.attempts[0]?.passed === false);
  const reads = rows.filter(r => r.type === 'read');
  return {
    ...(rows.some(r => r.category) ? designMetrics(rows,models) : {}),
    tasks: rate(rows, r => r.passed),
    firstBuild: rate(models, r => r.attempts[0]?.passed),
    finalBuild: rate(models, r => r.passed),
    seededRepair: rate(models.filter(r => r.type === 'repair'), r => r.passed),
    selfRepair: rate(firstFailures, r => r.passed),
    readAnswer: rate(reads, r => r.passed),
    // Same geometric oracle on both releases. Never equate lack of a warning with correctness.
    spatialMisuse: rate(attempts.filter(a => a.spaceError !== null), a => a.spaceError),
    spatialReadError: rate(reads.filter(r => r.spaceError !== null), r => r.spaceError),
    warnings: rate(valid, a => a.warnings.length > 0),
    mismatchWarnings: rate(valid, a => a.warnings.some(code => mismatch.includes(code))),
    totalCalls: sum(rows,'calls'), queries: sum(rows,'queries'), queriesPerTask: sum(rows,'queries')/rows.length,
    textBytes: sum(rows,'textBytes'), structuredBytes: sum(rows,'structuredBytes'),
    observedBytes: sum(rows,'observedBytes'), exhausted: rows.filter(r => r.stop === 'budget').length,
  };
}
