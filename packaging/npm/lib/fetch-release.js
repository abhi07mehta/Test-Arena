'use strict';
// Downloads the Test-Arena release for this platform, verifies it against the
// release's SHA256SUMS, and unpacks it. No install scripts run at `npm install`
// time: the first `test-arena` command does this once per version.

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const REPO = 'abhi07mehta/Test-Arena';

/** Rust target triple for a Node platform/arch, or null if unsupported. */
function targetFor(platform, arch) {
  const cpu = { x64: 'x86_64', arm64: 'aarch64' }[arch];
  if (!cpu) return null;
  if (platform === 'linux') return `${cpu}-unknown-linux-gnu`;
  if (platform === 'darwin') return `${cpu}-apple-darwin`;
  if (platform === 'win32' && cpu === 'x86_64') return 'x86_64-pc-windows-msvc';
  return null;
}

function archiveName(version, target) {
  const ext = target.includes('windows') ? 'zip' : 'tar.gz';
  return `test-arena-${version}-${target}.${ext}`;
}

/** The checksum for `file` in a SHA256SUMS text, or null. */
function checksumFor(sums, file) {
  for (const line of sums.split(/\r?\n/)) {
    const [hash, name] = line.trim().split(/\s+/);
    if (name && name.replace(/^\*/, '') === file) return hash.toLowerCase();
  }
  return null;
}

function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

function installRoot() {
  if (process.env.TEST_ARENA_HOME) return process.env.TEST_ARENA_HOME;
  if (process.platform === 'win32') return path.join(process.env.LOCALAPPDATA || os.homedir(), 'test-arena');
  const cache = process.env.XDG_CACHE_HOME || path.join(os.homedir(), '.cache');
  return path.join(cache, 'test-arena');
}

async function download(url, dest) {
  if (url.startsWith('file://')) {
    fs.copyFileSync(new URL(url), dest);
    return;
  }
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) throw new Error(`download failed (${res.status}): ${url}`);
  fs.writeFileSync(dest, Buffer.from(await res.arrayBuffer()));
}

/**
 * Ensures release `version` is unpacked under the install root and returns
 * the path of its executable.
 */
async function ensureInstalled(version, log = (m) => process.stderr.write(m + '\n')) {
  const target = targetFor(process.platform, process.arch);
  if (!target) throw new Error(`Test-Arena has no build for ${process.platform}/${process.arch}`);
  const dir = path.join(installRoot(), version);
  const exe = path.join(dir, target.includes('windows') ? 'test-arena.exe' : 'test-arena');
  const marker = path.join(dir, '.installed');
  if (fs.existsSync(marker) && fs.existsSync(exe)) return exe;

  const base = process.env.TEST_ARENA_BASE_URL || `https://github.com/${REPO}/releases`;
  const url = `${base}/download/v${version}`;
  const file = archiveName(version, target);
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'test-arena-'));
  try {
    log(`test-arena: downloading ${file}`);
    await download(`${url}/${file}`, path.join(tmp, file));
    await download(`${url}/SHA256SUMS`, path.join(tmp, 'SHA256SUMS'));
    const expected = checksumFor(fs.readFileSync(path.join(tmp, 'SHA256SUMS'), 'utf8'), file);
    if (!expected) throw new Error(`${file} is not listed in the release's SHA256SUMS`);
    const actual = sha256(path.join(tmp, file));
    if (actual !== expected) throw new Error(`checksum mismatch for ${file}: expected ${expected}, got ${actual}`);

    // bsdtar (macOS, Windows 10+) and GNU tar both unpack .tar.gz; bsdtar also unpacks .zip.
    execFileSync('tar', ['-xf', file], { cwd: tmp, stdio: 'ignore' });
    fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(path.dirname(dir), { recursive: true });
    fs.renameSync(path.join(tmp, `test-arena-${version}-${target}`), dir);

    log('test-arena: installing the browser driver');
    const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
    execFileSync(npm, ['ci', '--omit=dev', '--no-audit', '--no-fund', '--loglevel=error'], {
      cwd: path.join(dir, 'driver'),
      stdio: 'inherit',
      shell: process.platform === 'win32',
    });
    fs.writeFileSync(marker, new Date().toISOString());
    log('test-arena: installed. Install browsers once with:');
    log(`  cd "${path.join(dir, 'driver')}" && npx playwright install chromium firefox webkit`);
    return exe;
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

module.exports = { targetFor, archiveName, checksumFor, installRoot, ensureInstalled };
