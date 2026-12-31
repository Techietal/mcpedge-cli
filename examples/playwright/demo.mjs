// A live tools/list comparison. All three runs use the same Playwright installation.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const exe = process.platform === 'win32' ? 'mcpedge.exe' : 'mcpedge';
const cli = process.argv[2] ? resolve(process.argv[2]) : resolve(here, '../../target/release', exe);
if (!existsSync(cli)) {
  console.error('Build MCPedge or pass the executable path to node examples/playwright/demo.mjs.');
  process.exit(2);
}

// Keep local project settings, credentials and PLAYWRIGHT_MCP_* overrides out of the demo.
const home = mkdtempSync(join(tmpdir(), 'mcpedge-playwright-'));
const server = join(home, 'node_modules/@playwright/mcp/cli.js');
const baseline = join(home, 'tools.json');
const env = { PATH: process.env.PATH, HOME: home, TMPDIR: home, LANG: 'en_US.UTF-8' };
if (process.platform === 'win32') {
  Object.assign(env, { SystemRoot: process.env.SystemRoot, USERPROFILE: home, TEMP: home, TMP: home });
}

function edge(args, expected = 0) {
  const run = spawnSync(cli, args, { cwd: home, env, encoding: 'utf8', timeout: 20000 });
  if (run.error) throw run.error;
  if (run.status !== expected) {
    throw Error(`Expected exit ${expected}, got ${run.status}. ${run.stderr || run.stdout}`);
  }
  return run.stdout.trim();
}

// The OS assigns a free loopback port. Only accept this child's listening URL.
function listening(child) {
  return new Promise((accept, reject) => {
    let log = '';
    const timer = setTimeout(() => reject(Error('Playwright MCP startup timed out')), 15000);
    child.stderr.setEncoding('utf8').on('data', chunk => {
      log = (log + chunk).slice(-4096);
      const match = log.match(/^Listening on (http:\/\/127\.0\.0\.1:\d+)\r?\n/m);
      if (match) {
        clearTimeout(timer);
        accept(match[1] + '/mcp');
      }
    });
    child.once('error', error => { clearTimeout(timer); reject(error); });
    child.once('close', () => { clearTimeout(timer); reject(Error('Playwright MCP stopped. ' + log)); });
  });
}

async function withServer(pdf, inspect) {
  const args = [server, '--host', '127.0.0.1', '--port', '0'];
  if (pdf) args.push('--caps', 'pdf');
  const child = spawn(process.execPath, args, { cwd: home, env, stdio: ['pipe', 'ignore', 'pipe'] });
  const stop = () => child.kill();
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);
  try {
    const url = await listening(child);
    const inventory = JSON.parse(edge(['inventory', '--direct', url, '--json']));
    assert.equal(inventory.excluded, 0);
    inspect(url, inventory.tools.sort());
  } finally {
    process.off('SIGINT', stop);
    process.off('SIGTERM', stop);
    if (child.pid && child.exitCode === null && child.signalCode === null) {
      const done = once(child, 'close');
      const timer = setTimeout(() => child.kill('SIGKILL'), 3000);
      stop();
      await done;
      clearTimeout(timer);
    }
  }
}

try {
  console.log(edge(['--version']));
  console.log('Installing pinned Playwright MCP dependencies in a temporary directory…');
  for (const file of ['package.json', 'package-lock.json']) {
    copyFileSync(join(here, file), join(home, file));
  }
  const install = spawnSync('npm', ['ci', '--ignore-scripts', '--no-audit', '--no-fund'], {
    cwd: home, stdio: 'inherit', timeout: 120000, shell: process.platform === 'win32',
  });
  if (install.error) throw install.error;
  if (install.status !== 0) throw Error('npm ci failed. Check npm and registry access.');

  let reference, snapshot;
  await withServer(true, (url, tools) => {
    snapshot = edge(['snapshot', '--direct', url]);
    writeFileSync(baseline, snapshot, { flag: 'wx', mode: 0o400 });
    reference = tools;
    assert.equal(tools.length, 26);
    assert.deepEqual(JSON.parse(snapshot).required_tools.sort(), tools);
    console.log('1. PDF enabled. Saved a baseline of 26 tools.');
  });

  for (const pdf of [false, true]) {
    await withServer(pdf, (url, tools) => {
      const expected = pdf ? 0 : 1;
      console.log(pdf ? '\n3. PDF restored' : '\n2. Default capabilities');
      const args = ['check', '--direct', url, '--baseline', baseline];
      const result = JSON.parse(edge([...args, '--json'], expected)).evidence.baseline.direct;
      assert.equal(result.observed, tools.length);
      assert.equal(result.passed, pdf);
      assert.deepEqual(result.missing_required, pdf ? [] : ['browser_pdf_save']);
      assert.deepEqual(tools, pdf ? reference : reference.filter(t => t !== 'browser_pdf_save'));
      assert.equal(readFileSync(baseline, 'utf8'), snapshot);
      console.log(edge(args, expected));
      console.log(`Exit ${expected} (expected)`);
    });
  }
  console.log('\nVerified 26 → 25 → 26 against one baseline. No browser tools called.');
} finally {
  rmSync(home, { recursive: true, force: true });
}
