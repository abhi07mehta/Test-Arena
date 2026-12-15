#!/usr/bin/env node
'use strict';
const { spawnSync } = require('node:child_process');
const { ensureInstalled } = require('../lib/fetch-release.js');
const { version } = require('../package.json');

ensureInstalled(process.env.TEST_ARENA_VERSION || version)
  .then((exe) => {
    const r = spawnSync(exe, process.argv.slice(2), { stdio: 'inherit' });
    if (r.error) throw r.error;
    process.exit(r.status === null ? 1 : r.status);
  })
  .catch((e) => {
    process.stderr.write(`test-arena: ${e.message}\n`);
    process.exit(1);
  });
