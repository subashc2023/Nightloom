// Claude's browser, the helper (nightshift item 508): one headless WebKit
// for one chat, owned by the Nightloom app and kept between messages.
//
//   node claude-browser-helper.js <install dir> [<saved logins file>]
//
// <install dir> holds the pinned `node_modules/playwright-core` the MCP
// server runs from. Public Playwright calls only. WebKit only: one engine,
// one launch, and none of Playwright's own viewer apps.
//
// Saved logins (nightshift item 1204): with a second argument, the context
// starts from that file (Playwright's storage state: cookies and local
// storage, no profile folder) and writes it back — merged with what other
// chats of the project saved — after a page loads, every few seconds while
// it changes, and at close. The file is 0600; the app made its folder.
//
// One JSON object per line each way.
//   in : {op:"watch",on} {op:"input",input} {op:"nav",action,url}
//        {op:"dialogs",auto} {op:"status"} {op:"close"}
//        {op:"forget",site} (site "" = every site)
//        {op:"fill",id,username,password}; end of stdin closes.
//   out: {ev:"ready",endpoint} {ev:"status",url,title,pages}
//        {ev:"frame",seq,jpeg,w,h} {ev:"dialog",kind,message,answered}
//        {ev:"filled",id,ok,user,pass,why} {ev:"saved"} {ev:"error",message}
// Frames go to the app's window and nowhere else; the model never sees one.
// A fill's values are never written out: not in an event, not in an error.
'use strict';
const fs = require('fs');
const path = require('path');
const readline = require('readline');

const WIDTH = 1280;
const HEIGHT = 800;
// Item 550: the page draws at 2 device pixels per CSS pixel, so the tab can
// be sharp on a Retina display (it showed a 1280-px frame stretched over
// ~3000 device pixels). WebKit's screencast never sends frames larger than
// the CSS viewport (measured: 1280×800 at any size asked, any scale), so
// while the page moves the tab shows those, and once it has been still for
// SETTLE_MS a full-resolution screenshot (2560×1600, ~60–90 ms, ~110 KB)
// replaces the last one. The page and what the model reads are unchanged:
// the viewport is still 1280×800 CSS px, and the MCP server's screenshots
// default to CSS scale. The MCP server attaches with --endpoint and no
// --isolated, so it uses this context (`browser.contexts()[0]`).
const SCALE = 2;
const QUALITY = 80;
const SETTLE_MS = 250;

const out = (o) => {
  try {
    process.stdout.write(JSON.stringify(o) + '\n');
  } catch {}
};
const fail = (what, e) => out({ ev: 'error', message: what + ': ' + ((e && e.message) || e) });

let browser = null;
let active = null; // the page shown and acted on
let watching = false;
let casting = null; // the page whose screencast runs
let seq = 0;
let autoDialogs = true;
let last = '';
let closing = false;
const seenContexts = new Set();
const seenPages = new Set();

// ---- saved logins (item 1204) ----------------------------------------------
const STATE = process.argv[3] || '';
let context = null;
let lastSaved = '';
let saveTimer = null;
// Sites this browser went to: their cookies on disk are replaced by this
// browser's own, so a site that logged out stays logged out.
const touched = new Set();
// Sites he told the app to forget: never written again by this browser
// until a page of the site is opened again. `null` site = all of them.
const forgotten = new Set();
let forgotAll = false;

const site = (d) => String(d || '').toLowerCase().replace(/^\./, '').replace(/^www\./, '');
const hostOf = (u) => {
  try {
    return site(new URL(u).hostname);
  } catch {
    return '';
  }
};
// `host` is `s` or one of its subdomains, or the other way round.
const sameSite = (a, b) => a === b || a.endsWith('.' + b) || b.endsWith('.' + a);
const inSet = (set, d) => [...set].some((x) => sameSite(x, d));

function readState() {
  if (!STATE) return null;
  try {
    const v = JSON.parse(fs.readFileSync(STATE, 'utf8'));
    return { cookies: Array.isArray(v.cookies) ? v.cookies : [], origins: Array.isArray(v.origins) ? v.origins : [] };
  } catch {
    return null;
  }
}

function merged(mine) {
  const disk = readState() || { cookies: [], origins: [] };
  const keep = (d) => !forgotAll && !inSet(forgotten, d);
  const ck = (c) => c.name + '|' + site(c.domain) + '|' + c.path;
  const cookies = new Map();
  for (const c of disk.cookies) if (keep(site(c.domain)) && !inSet(touched, site(c.domain))) cookies.set(ck(c), c);
  for (const c of mine.cookies) if (keep(site(c.domain))) cookies.set(ck(c), c);
  const origins = new Map();
  for (const o of disk.origins) if (keep(hostOf(o.origin)) && !inSet(touched, hostOf(o.origin))) origins.set(o.origin, o);
  for (const o of mine.origins) if (keep(hostOf(o.origin))) origins.set(o.origin, o);
  return { cookies: [...cookies.values()], origins: [...origins.values()] };
}

async function save() {
  if (!STATE || !context) return;
  let mine;
  try {
    mine = await context.storageState();
  } catch {
    return;
  }
  const text = JSON.stringify(merged(mine));
  if (text === lastSaved) return;
  const tmp = STATE + '.' + process.pid + '.tmp';
  try {
    fs.writeFileSync(tmp, text, { mode: 0o600 });
    fs.chmodSync(tmp, 0o600);
    fs.renameSync(tmp, STATE);
    lastSaved = text;
    out({ ev: 'saved' });
  } catch {
    try {
      fs.unlinkSync(tmp);
    } catch {}
  }
}

function saveSoon() {
  if (!STATE) return;
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    saveTimer = null;
    save().catch(() => {});
  }, 1500);
}

function visited(url) {
  const h = hostOf(url);
  if (!h) return;
  touched.add(h);
  // Opening the site again is using it again.
  for (const f of [...forgotten]) if (sameSite(f, h)) forgotten.delete(f);
}

async function forget(s) {
  const want = site(s);
  if (!context) return;
  if (!want) {
    forgotAll = true;
    forgotten.clear();
    await context.clearCookies().catch(() => {});
  } else {
    forgotten.add(want);
    const esc = want.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    await context.clearCookies({ domain: new RegExp('(^|\\.)' + esc + '$') }).catch(() => {});
  }
  lastSaved = '';
  await save();
  forgotAll = false;
}

// ---- fill a login (item 1204) -----------------------------------------------
const USER_SEL = [
  'input[autocomplete~="username" i]',
  'input[type="email"]',
  'input[name*="user" i]',
  'input[name*="email" i]',
  'input[name*="login" i]',
  'input[id*="user" i]',
  'input[id*="email" i]',
  'input[id*="login" i]',
]
  .map((s) => s + ':not([type="hidden"]):not([type="password"]):visible')
  .join(', ');
const PASS_SEL = 'input[type="password"]:not([data-nightloom-filled]):visible';

// Mark, in one frame, the text field just before the first password field:
// the username of a form that names it nothing we know.
function markBeforePassword() {
  const all = [...document.querySelectorAll('input')];
  const shown = (e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden';
  };
  const i = all.findIndex((e) => e.type === 'password' && shown(e));
  if (i < 0) return false;
  for (let j = i - 1; j >= 0; j--) {
    const e = all[j];
    if (['text', 'email', 'tel', ''].includes(e.type) && shown(e)) {
      e.setAttribute('data-nightloom-user', '1');
      return true;
    }
  }
  return false;
}

// After a fill, in the page: the real password field is hidden and a
// read-only look-alike shows dots in its place. Measured 2026-12-06 (item
// 1204): Playwright's snapshot for the model prints a password field's
// value, from an isolated world a page-side mask cannot reach — but it
// leaves out a field that is not displayed. The hidden field is still the
// form's: a submit, or the page's own script, reads the real value.
function maskPassword(el) {
  if (el.getAttribute('data-nightloom-filled') === '1') return;
  const look = document.createElement('input');
  look.type = 'text';
  look.readOnly = true;
  look.tabIndex = -1;
  look.className = el.className;
  look.setAttribute('style', el.getAttribute('style') || '');
  look.setAttribute('aria-label', 'Password (filled from your saved login)');
  look.setAttribute('data-nightloom-mask', '1');
  look.value = '\u2022'.repeat(10);
  el.parentNode.insertBefore(look, el);
  el.setAttribute('data-nightloom-filled', '1');
  el.style.setProperty('display', 'none', 'important');
}

async function fill(m) {
  const reply = (o) => out(Object.assign({ ev: 'filled', id: m.id }, o));
  const p = active;
  if (!p || p.isClosed()) return reply({ ok: false, why: 'no page is open' });
  const username = String(m.username || '');
  const password = String(m.password || '');
  for (const f of p.frames()) {
    try {
      const pass = f.locator(PASS_SEL).first();
      const hasPass = (await pass.count()) > 0;
      let user = f.locator(USER_SEL).first();
      let hasUser = (await user.count()) > 0;
      if (!hasUser && hasPass && (await f.evaluate(markBeforePassword).catch(() => false))) {
        user = f.locator('input[data-nightloom-user="1"]').first();
        hasUser = (await user.count()) > 0;
      }
      if (!hasUser && !hasPass) continue;
      let didUser = false;
      let didPass = false;
      if (hasUser && username) {
        await user.fill(username, { timeout: 5000 });
        didUser = true;
      }
      if (hasPass && password) {
        await pass.fill(password, { timeout: 5000 });
        await pass.evaluate(maskPassword);
        didPass = true;
      }
      if (!didUser && !didPass) continue;
      return reply({ ok: true, user: didUser, pass: didPass });
    } catch {
      // Never the error's words: Playwright's may quote what it typed.
      return reply({ ok: false, why: 'the page would not take the login' });
    }
  }
  reply({ ok: false, why: 'no sign-in field on this page' });
}

function pages() {
  return browser ? browser.contexts().flatMap((c) => c.pages()) : [];
}

async function status(force) {
  const all = pages();
  if (active && (active.isClosed() || !all.includes(active))) active = null;
  if (!active) active = all[all.length - 1] || null;
  let url = '';
  let title = '';
  if (active) {
    url = active.url();
    title = await active.title().catch(() => '');
  }
  const line = JSON.stringify({ url, title, pages: all.length });
  if (force || line !== last) {
    last = line;
    out({ ev: 'status', url, title, pages: all.length });
  }
  await recast();
}

// The screencast follows the active page, and runs only while watched.
async function recast() {
  const want = watching ? active : null;
  if (casting === want) return;
  const old = casting;
  casting = want;
  if (old && !old.isClosed()) await old.screencast.stop().catch(() => {});
  if (!want) return;
  let got = false;
  let settle = null;
  let shooting = false;
  // The sharp still: taken once the page has stopped changing. A frame the
  // shot itself causes (WebKit repaints for it) does not start another.
  const sharp = async () => {
    settle = null;
    if (casting !== want || want.isClosed()) return;
    shooting = true;
    try {
      const data = await want.screenshot({ type: 'jpeg', quality: QUALITY });
      if (casting === want) out({ ev: 'frame', seq: ++seq, jpeg: data.toString('base64'), w: WIDTH, h: HEIGHT });
    } catch {}
    setTimeout(() => (shooting = false), 60);
  };
  const onFrame = ({ data }) => {
    if (casting !== want) return;
    got = true;
    if (shooting) return;
    out({ ev: 'frame', seq: ++seq, jpeg: data.toString('base64'), w: WIDTH, h: HEIGHT });
    if (settle) clearTimeout(settle);
    settle = setTimeout(sharp, SETTLE_MS);
  };
  try {
    await want.screencast.start({ size: { width: WIDTH * SCALE, height: HEIGHT * SCALE }, quality: QUALITY, onFrame });
  } catch (e) {
    casting = null;
    return fail('screencast', e);
  }
  // A still page sends nothing: one picture so the tab is never blank.
  setTimeout(async () => {
    if (got || casting !== want || want.isClosed()) return;
    try {
      const data = await want.screenshot({ type: 'jpeg', quality: QUALITY });
      if (!got && casting === want)
        out({ ev: 'frame', seq: ++seq, jpeg: data.toString('base64'), w: WIDTH, h: HEIGHT });
    } catch {}
  }, 400);
}

function trackPage(p) {
  if (seenPages.has(p)) return;
  seenPages.add(p);
  active = p; // a new page (target=_blank, the model's new tab) is the one shown
  p.on('close', () => {
    seenPages.delete(p);
    if (casting === p) casting = null;
    status().catch(() => {});
  });
  p.on('framenavigated', (f) => {
    if (f === p.mainFrame()) {
      visited(f.url());
      status().catch(() => {});
    }
  });
  p.on('load', () => {
    status().catch(() => {});
    saveSoon();
  });
  p.on('dialog', async (d) => {
    const kind = d.type() === 'beforeunload' ? 'confirm' : d.type();
    out({ ev: 'dialog', kind, message: d.message(), answered: autoDialogs });
    // Answered here only when nobody else will: the user holds the browser,
    // or no message is running. Otherwise it is the model's to handle.
    if (!autoDialogs) return;
    try {
      if (kind === 'prompt') await d.accept('');
      else await d.accept();
    } catch {}
  });
  p.on('filechooser', async (fc) => {
    out({ ev: 'dialog', kind: 'file', message: '', answered: autoDialogs });
    if (!autoDialogs) return;
    try {
      await fc.setFiles([]);
    } catch {}
  });
}

function sweep() {
  if (!browser) return;
  for (const c of browser.contexts()) {
    if (!seenContexts.has(c)) {
      seenContexts.add(c);
      c.on('page', (p) => {
        trackPage(p);
        status().catch(() => {});
      });
      c.on('close', () => seenContexts.delete(c));
    }
    for (const p of c.pages()) trackPage(p);
  }
}

const MODS = new Set(['Alt', 'Control', 'Meta', 'Shift']);

async function input(i) {
  const p = active;
  if (!p || p.isClosed()) return;
  const mods = (i.modifiers || []).filter((m) => MODS.has(m));
  switch (i.kind) {
    case 'click': {
      for (const m of mods) await p.keyboard.down(m);
      try {
        await p.mouse.click(i.x, i.y, {
          button: ['left', 'right', 'middle'].includes(i.button) ? i.button : 'left',
          clickCount: i.clicks === 2 ? 2 : 1,
        });
      } finally {
        for (const m of mods.reverse()) await p.keyboard.up(m).catch(() => {});
      }
      break;
    }
    case 'move':
      await p.mouse.move(i.x, i.y);
      break;
    case 'wheel':
      await p.mouse.move(i.x, i.y);
      await p.mouse.wheel(i.dx || 0, i.dy || 0);
      break;
    case 'key': {
      const key = String(i.key || '');
      if (!key) break;
      await p.keyboard.press(mods.length && !key.includes('+') ? mods.concat(key).join('+') : key);
      break;
    }
    case 'text':
      await p.keyboard.insertText(String(i.text || ''));
      break;
    default:
      throw new Error('unknown input kind ' + i.kind);
  }
}

async function nav(action, url) {
  const p = active;
  if (!p || p.isClosed()) return;
  const opts = { waitUntil: 'commit', timeout: 30000 };
  if (action === 'back') await p.goBack(opts);
  else if (action === 'forward') await p.goForward(opts);
  else if (action === 'reload') await p.reload(opts);
  else if (action === 'goto') {
    let u = String(url || '').trim();
    if (!u) return;
    if (!/^[a-z][a-z0-9+.-]*:/i.test(u)) u = 'https://' + u;
    await p.goto(u, opts);
  } else throw new Error('unknown navigation ' + action);
}

async function close() {
  if (closing) return;
  closing = true;
  try {
    await save();
  } catch {}
  try {
    if (browser) await browser.close();
  } catch {}
  process.exit(0);
}

// One command at a time, in the order they arrived.
let chain = Promise.resolve();
function handle(line) {
  let m;
  try {
    m = JSON.parse(line);
  } catch {
    return;
  }
  chain = chain
    .then(async () => {
      switch (m.op) {
        case 'watch':
          watching = !!m.on;
          await recast();
          break;
        case 'input':
          await input(m.input || {});
          break;
        case 'nav':
          await nav(m.action, m.url);
          break;
        case 'dialogs':
          autoDialogs = !!m.auto;
          break;
        case 'status':
          await status(true);
          break;
        case 'close':
          await close();
          break;
        case 'forget':
          await forget(m.site);
          break;
        case 'fill':
          await fill(m);
          break;
      }
    })
    .catch((e) => (m.op === 'fill' ? out({ ev: 'filled', id: m.id, ok: false, why: 'the fill failed' }) : fail(m.op || 'command', e)));
}

(async () => {
  const pw = require(path.join(process.argv[2], 'node_modules', 'playwright-core'));
  browser = await pw.webkit.launch({ headless: true });
  browser.on('disconnected', () => process.exit(0));
  const saved = readState();
  const keep = saved ? { storageState: saved } : {};
  context = await browser.newContext({ viewport: { width: WIDTH, height: HEIGHT }, deviceScaleFactor: SCALE, ...keep });
  if (saved) lastSaved = JSON.stringify(saved);
  await context.newPage();
  sweep();
  const { endpoint } = await browser.bind('nightloom-claude-browser-' + process.pid, {
    workspaceDir: process.argv[2],
  });
  out({ ev: 'ready', endpoint });
  await status(true);
  // Contexts the MCP server makes are not announced; look once a second,
  // and catch a title that changed without a navigation.
  let ticks = 0;
  setInterval(() => {
    sweep();
    status().catch(() => {});
    // A login that sets its cookie without a page load is still kept.
    if (++ticks % 10 === 0) save().catch(() => {});
  }, 1000);
  const rl = readline.createInterface({ input: process.stdin });
  rl.on('line', handle);
  rl.on('close', close);
  process.on('SIGTERM', close);
  process.on('SIGINT', close);
})().catch((e) => {
  fail('start', e);
  process.exit(1);
});
