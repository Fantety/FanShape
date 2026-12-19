#!/usr/bin/env node
'use strict';
const { spawn } = require('node:child_process');
const { dirname, join } = require('node:path');
const { version, optionalDependencies } = require('./package.json');
const targets = Object.values(require('./platforms.json'));

function start() {
  const linux = process.platform === 'linux';
  const target = `${process.platform}-${process.arch}${linux ? '-gnu' : ''}`;
  if (!targets.includes(target) || (linux && !process.report.getReport().header.glibcVersionRuntime)) {
    throw new Error(`Unsupported ${process.platform}/${process.arch}. Expected Windows x64, Linux x64 (glibc), or macOS arm64/x64.`);
  }
  const name = `induforge-mcp-${target}`;
  let manifest;
  try {
    manifest = require.resolve(`${name}/package.json`);
  } catch {
    throw new Error(`Missing ${name}@${version}. Reinstall with npm --include=optional on a supported platform.`);
  }
  if (require(manifest).version !== version || optionalDependencies[name] !== version) {
    throw new Error(`Version mismatch: reinstall ${name}@${version}.`);
  }
  const exe = process.platform === 'win32' ? 'induforge.exe' : 'induforge';
  const child = spawn(join(dirname(manifest), 'skills', 'induforge', 'bin', exe), ['mcp'], {
    stdio: 'inherit', windowsHide: true,
  });
  const forward = signal => { if (child.exitCode === null && !child.killed) child.kill(signal); };
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, forward);
  child.once('error', fail);
  child.once('exit', (code, signal) => {
    for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.off(s, forward);
    if (signal && process.platform !== 'win32') process.kill(process.pid, signal);
    else process.exitCode = code ?? 1;
  });
}
function fail(err) {
  console.error(`induforge-mcp: ${err.message}`);
  process.exitCode = 1;
}
try { start(); } catch (err) { fail(err); }
