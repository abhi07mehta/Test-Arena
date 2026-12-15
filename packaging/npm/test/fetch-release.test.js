'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { targetFor, archiveName, checksumFor } = require('../lib/fetch-release.js');

test('maps platforms to release targets', () => {
  assert.strictEqual(targetFor('linux', 'x64'), 'x86_64-unknown-linux-gnu');
  assert.strictEqual(targetFor('linux', 'arm64'), 'aarch64-unknown-linux-gnu');
  assert.strictEqual(targetFor('darwin', 'arm64'), 'aarch64-apple-darwin');
  assert.strictEqual(targetFor('win32', 'x64'), 'x86_64-pc-windows-msvc');
  assert.strictEqual(targetFor('win32', 'arm64'), null);
  assert.strictEqual(targetFor('freebsd', 'x64'), null);
});

test('names archives like the release workflow', () => {
  assert.strictEqual(archiveName('1.2.3', 'x86_64-pc-windows-msvc'), 'test-arena-1.2.3-x86_64-pc-windows-msvc.zip');
  assert.strictEqual(archiveName('1.2.3', 'aarch64-apple-darwin'), 'test-arena-1.2.3-aarch64-apple-darwin.tar.gz');
});

test('reads sha256sum output, with or without the binary marker', () => {
  const sums = 'ABC123  a.tar.gz\r\ndef456 *b.zip\n';
  assert.strictEqual(checksumFor(sums, 'a.tar.gz'), 'abc123');
  assert.strictEqual(checksumFor(sums, 'b.zip'), 'def456');
  assert.strictEqual(checksumFor(sums, 'c.zip'), null);
});
