// Tests ui/index.html in headless Edge with a fake engine: no graphics card needed.
// Run with: node tests/page.mjs [folder for screenshots]
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import assert from 'node:assert/strict';

const root = join(import.meta.dirname, '..');
const page = readFileSync(join(root, 'ui/index.html')), logo = readFileSync(join(root, 'assets/logo.png'));
const wait = ms => new Promise(r => setTimeout(r, ms));

const job = { running: false, step: 0, steps: 3, error: null, ready: false, missing: [] };
let hold = false; // true: the skin does not finish by itself
const api = {
  '/api/status': () => job,
  '/api/warm': () => ({ ok: true }),
  '/api/generate': () => {
    Object.assign(job, { running: true, step: 1, ready: false });
    if (!hold) setTimeout(() => Object.assign(job, { running: false, ready: true }), 200);
    return { ok: true };
  },
  '/api/cancel': () => { job.running = false; return { ok: true }; },
};
const server = createServer((request, response) => {
  const path = request.url.split('?')[0];
  request.resume();
  if (api[path]) return response.setHeader('Content-Type', 'application/json').end(JSON.stringify(api[path]()));
  response.setHeader('Content-Type', path === '/' ? 'text/html' : 'image/png').end(path === '/' ? page : logo);
}).listen(0, '127.0.0.1');
await new Promise(r => server.once('listening', r));

const edge = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].map(p => join(p, 'Microsoft/Edge/Application/msedge.exe')).find(existsSync);
const profile = mkdtempSync(join(tmpdir(), 'skinkiln-test-'));
const browser = spawn(edge, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run',
  '--window-size=980,720', `http://127.0.0.1:${server.address().port}/`], { stdio: 'ignore' });
let failed = 0;
try {
  const portFile = join(profile, 'DevToolsActivePort');
  let target;
  for (let i = 0; i < 100 && !target; i++) {
    await wait(200);
    if (!existsSync(portFile)) continue;
    const list = await fetch(`http://127.0.0.1:${readFileSync(portFile, 'utf8').split('\n')[0]}/json`).then(r => r.json()).catch(() => []);
    target = list.find(t => t.url.startsWith('http://127.0.0.1'));
  }
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise(r => socket.onopen = r);
  let id = 0; const answers = new Map(), errors = [];
  socket.onmessage = m => {
    const d = JSON.parse(m.data);
    if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description);
    answers.get(d.id)?.(d.result);
  };
  const send = (method, params = {}) => new Promise(r => { answers.set(++id, r); socket.send(JSON.stringify({ id, method, params })); });
  const js = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
    return result.value;
  };
  const shot = async name => process.argv[2] && writeFileSync(join(process.argv[2], `${name}.png`), Buffer.from((await send('Page.captureScreenshot')).data, 'base64'));
  const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  const pick = (width, height, name = 'My cat!.jpg') => js(`(async () => {
    const c = document.createElement('canvas'); c.width = ${width}; c.height = ${height};
    const g = c.getContext('2d'); g.fillStyle = '#c33'; g.fillRect(0, 0, c.width, c.height);
    await pick(new File([await new Promise(r => c.toBlob(r))], ${JSON.stringify(name)}));
    if (photo) { const b = await createImageBitmap(photo); return [b.width, b.height]; }
  })()`);
  const idle = async () => { do await wait(100); while (await js('running')); await wait(300); };
  const make = async () => { await js(`$('make').click()`); await idle(); };
  const message = () => js(`$('message').textContent`);
  const saved = () => js(`$('save').hidden ? null : $('save').download`);
  const test = async (name, run) => {
    try { await run(); console.log('ok  ', name); } catch (e) { failed++; console.log('FAIL', name, '\n', e.message); }
  };
  await send('Runtime.enable'); await size(980, 720);
  // A slow machine can still be loading the page.
  const loaded = () => js(`document.readyState === 'complete' && typeof pick === 'function'`);
  for (let i = 0; i < 100 && !await loaded(); i++) await wait(100);
  await wait(500);

  await test('photo sizes', async () => {
    assert.equal(await pick(20, 20), undefined); assert.match(await message(), /too small/);
    assert.deepEqual(await pick(3000, 3000), [768, 768]);
    assert.deepEqual(await pick(480, 720), [480, 720]);
    const [w, h] = await pick(4000, 300); assert.ok(w * h <= 768 * 768 && w / h < 3.1 && w / h > 2.9, `${w}x${h}`);
    const [a, b] = await pick(100, 30); assert.ok(a % 16 === 0 && b % 16 === 0 && a / b < 3.3, `${a}x${b}`);
  });
  await test('a refused photo leaves the previous one', async () => {
    await pick(480, 720); await pick(20, 20);
    assert.match(await message(), /previous photo is kept/); assert.equal(await js(`$('make').disabled`), false);
  });
  await test('making a skin', async () => {
    await pick(480, 720); await js(`$('make').focus()`); await make();
    assert.equal(await saved(), 'My-cat-skin-1.png'); assert.match(await message(), /^Ready/);
    assert.equal(await js('document.activeElement.id'), 'make', 'keyboard focus'); assert.equal(await js(`$('tries').children.length`), 0);
  });
  await test('trying again, then cancelling, keeps the last skin', async () => {
    hold = true; await js(`$('make').focus(); $('make').click()`); await wait(400);
    assert.equal(await saved(), 'My-cat-skin-1.png', 'while running'); assert.equal(await js('document.activeElement.id'), 'cancel');
    await pick(300, 300); await wait(400); assert.match(await message(), /Wait for this skin/);
    await js(`$('cancel').click()`); await idle(); hold = false;
    assert.match(await message(), /still here/); assert.equal(await saved(), 'My-cat-skin-1.png'); assert.ok(await js('!!image'));
  });
  await test('an error keeps the last skin', async () => {
    job.error = 'Not enough graphics memory.'; await make(); job.error = null;
    assert.match(await message(), /graphics memory/); assert.equal(await saved(), 'My-cat-skin-1.png');
  });
  await test('the last four skins can be compared', async () => {
    for (let i = 0; i < 4; i++) await make();
    assert.equal(await js(`$('tries').children.length`), 4); assert.equal(await saved(), 'My-cat-skin-5.png');
    await js(`$('tries').children[0].click()`);
    assert.equal(await saved(), 'My-cat-skin-2.png'); assert.equal(await js(`$('tries').querySelector('[aria-pressed=true]').title`), 'My-cat-skin-2.png');
    assert.equal(await js(`fetch($('save').href).then(r => r.status)`), 200);
    await shot('compare');
  });
  await test('a new photo keeps the skins at hand', async () => {
    await pick(600, 600, 'dog.png');
    assert.equal(await saved(), null); assert.equal(await js(`$('tries').children.length`), 4);
    await make(); assert.equal(await saved(), 'dog-skin-1.png');
  });
  await test('the preview stops turning after a gesture and obeys the arrow keys', async () => {
    // The machine may have animations turned off, so both settings are forced.
    const motion = value => send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
    await motion('reduce'); await wait(100);
    const still = await js('yaw'); await wait(300); assert.equal(await js('yaw'), still, 'reduced motion');
    await motion('no-preference');
    await wait(300); assert.notEqual(await js('yaw'), still);
    const [x, y] = await js(`(r => [r.x + 100, r.y + 200])($('view').getBoundingClientRect())`);
    const mouse = (type, dx) => send('Input.dispatchMouseEvent', { type, x: x + dx, y, button: 'left', buttons: 1, clickCount: 1 });
    await mouse('mousePressed', 0); await mouse('mouseMoved', 50); await mouse('mouseReleased', 50);
    const y1 = await js('yaw'); await wait(400); assert.equal(await js('yaw'), y1);
    await js(`$('view').focus()`); await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'ArrowRight', code: 'ArrowRight', windowsVirtualKeyCode: 39 });
    assert.equal(await js('yaw'), y1 + 15);
  });
  await test('the smallest window shows the skin and the buttons', async () => {
    await size(380, 560); await wait(300);
    const [stage, save, height, wide] = await js(`[$('stage').getBoundingClientRect().bottom, $('save').getBoundingClientRect().bottom, innerHeight, document.documentElement.scrollWidth <= innerWidth]`);
    const top = await js(`document.querySelector('footer').getBoundingClientRect().top`);
    await shot('small'); assert.ok(stage <= top + 1 && save <= height && wide, `${stage} ${top} ${save} ${height} ${wide}`);
  });
  await test('no script error', () => assert.deepEqual(errors, []));
  await send('Browser.close');
} finally {
  browser.kill(); server.close(); await wait(800);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
}
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
