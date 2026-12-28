// Runs the browser for Vriksh, with Playwright. It only talks to the app that started it: one JSON message a line, both
// ways. What may be done is decided in browse.rs. Here is only what needs the page itself.
'use strict';
const [playwright, program, profile, ownPort] = process.argv.slice(2);
const { chromium } = require(playwright);
const dns = require('dns').promises, fs = require('fs'), path = require('path');

// The size of a page that nobody looks at in the large view.
const SMALL = { width: 1280, height: 800, scale: 1 };
const MOST_TABS = 12, MOST_LOADS = 10, PATIENCE = 30000, STALLED = 45000;
// Files wait here until it is clear where they go.
const waiting = path.join(path.dirname(profile), 'downloads');
// Fields that hold something only the user should know.
const SECRET = ['input[type=password]', 'input[autocomplete*="password" i]', 'input[autocomplete^="cc-" i]', 'input[autocomplete="one-time-code" i]']
  .concat(['name', 'id', 'aria-label', 'placeholder'].flatMap(where =>
    ['passw', 'passcode', 'passphrase', 'pwd', 'otp', 'one-time', 'verification', 'cvc', 'cvv', 'cardnumber', 'card-number', 'card number', 'security code', 'iban', '2fa', 'secret']
      .map(word => `input[${where}*="${word}" i]`))).join(',');

const chats = new Map(); // id -> see chatOf
const underWay = new WeakMap(); // page -> the request that will change it
const popups = new WeakSet(); // pages that a page has opened
const openedBy = new WeakMap(); // page -> the page that opened it
const homes = new WeakMap(); // page -> its chat, also after it was closed
const wires = new WeakMap(); // page -> its connection, once redirects are stopped there
const loads = new Map(); // number -> { chat, download, guid, got, total, since, told }
const begun = []; // downloads that Edge has begun, until Playwright tells of them
let context, opening, sites = new Map(), siteCount = 0, loadCount = 0, told = 0;

const say = message => process.stdout.write(JSON.stringify(message) + '\n');
const chatOf = id => {
  if (!chats.has(id)) chats.set(id, { id, pages: [], active: undefined, looked: undefined, taken: false, busy: 0, notes: [], view: undefined, added: 0, refused: 0, thinking: 0, loaded: 0 });
  return chats.get(id);
};
/** The tab that the user sees. It is the one of the agent, unless they chose another. */
const seen = chat => chat.looked || chat.active;
const owner = page => [...chats.values()].find(chat => chat.pages.includes(page));
const empty = page => ['', 'about:blank', ':'].includes(page.url());
const plain = error => String(error && error.message || error).split('\n')[0].replace(/\u001b\[\d+m/g, '').slice(0, 300);

async function browser() {
  if (context) return context;
  opening ??= launch().then(ready).finally(() => { opening = undefined; });
  return opening;
}

/** The one before may still be writing its sign-ins down, so this tries for a moment. */
async function launch() {
  for (let tries = 0; ; tries++) {
    // Sign-ins without an end date are only kept for a browser that goes on where it was. Its old tabs are not wanted.
    fs.rmSync(path.join(profile, 'Default', 'Sessions'), { recursive: true, force: true, maxRetries: 3 });
    fs.rmSync(waiting, { recursive: true, force: true, maxRetries: 3 });
    try {
      return await chromium.launchPersistentContext(profile, {
        executablePath: program, headless: true, acceptDownloads: true, downloadsPath: waiting, viewport: null, args: ['--restore-last-session'],
        permissions: [], chromiumSandbox: true, handleSIGHUP: false, handleSIGINT: false, handleSIGTERM: false,
      });
    } catch (error) {
      if (tries >= 8) throw error;
      await new Promise(next => setTimeout(next, 500));
    }
  }
}

async function ready(opened) {
  opened.setDefaultTimeout(15000);
  opened.on('close', () => { context = undefined; });
  // The browser needs one page to stay, and nothing in it.
  const [first, ...others] = opened.pages();
  await Promise.all([first && first.goto('about:blank').catch(() => {}), ...others.map(page => page.close().catch(() => {}))]);
  // Its own pages, such as the list of downloads.
  opened.on('page', page => { if (/^(edge|chrome):/.test(page.url())) page.close().catch(() => {}); });
  const control = await opened.browser().newBrowserCDPSession();
  control.on('Browser.downloadWillBegin', ({ guid, url }) => begun.push({ guid, url, got: 0, total: 0 }));
  control.on('Browser.downloadProgress', ({ guid, receivedBytes, totalBytes }) => {
    const load = [...loads.values()].find(load => load.guid === guid) || begun.find(load => load.guid === guid);
    if (load && receivedBytes > load.got) load.since = Date.now();
    if (load) { load.got = Math.max(load.got, receivedBytes); load.total = totalBytes || load.total; progress(load); }
  });
  await control.send('Browser.setDownloadBehavior', { behavior: 'allowAndName', downloadPath: waiting, eventsEnabled: true });
  // Every page that wants to open is looked at first, also in a new tab. Pages inside a page are not asked about.
  await opened.route('**/*', async route => {
    const request = route.request();
    if (!request.isNavigationRequest()) return route.continue();
    let frame;
    try { frame = request.frame(); } catch { /* A new tab that has no page yet. */ }
    if (frame && frame.parentFrame()) return route.continue();
    const page = frame && frame.page();
    // Without a page nothing says whose it is, unless only one chat is doing something.
    const doing = [...chats.values()].filter(chat => chat.busy || chat.taken);
    const chat = page ? owner(page) || await opener(page) : doing.length === 1 ? doing[0] : undefined;
    const tabs = chat && chat.added;
    if (chat && !page) chat.newTab = Date.now();
    // "aborted" leaves the page that is there, instead of showing an error page in its place.
    if (!await mayOpen(chat, request.url())) {
      // The tab for it may be here already, or come in a moment. There is nothing in it, so it goes.
      const tab = page || chat && chat.pages.findLast(tab => popups.has(tab) && empty(tab));
      if (tab && popups.has(tab) && empty(tab)) tab.close().catch(() => {});
      else if (chat && !page) chat.refused = Date.now();
      return route.abort('aborted');
    }
    if (chat && !page && chat.added === tabs) chat.newTab = Date.now();
    return route.continue();
  });
  return context = opened;
}

/** The chat that a new tab belongs to: the one whose page opened it. */
async function opener(page) {
  const from = await page.opener().catch(() => null);
  const chat = from && owner(from);
  if (chat) add(chat, page, from);
  return chat;
}

/** Whether a name leads to this PC or the network at home, although it does not look like it. */
async function leadsHome(host) {
  const bare = host.replace(/^\[|\]$/g, '');
  const found = await Promise.race([dns.lookup(bare, { all: true }).catch(() => []), new Promise(next => setTimeout(next, 3000, []))]);
  return found.some(({ address }) => /^(0|10|127|169\.254|192\.168|172\.(1[6-9]|2\d|3[01]))\.|^::1?$|^f[cd]|^fe[89ab]|^::ffff:(10|127|192\.168)\./i.test(address));
}

async function mayOpen(chat, url) {
  let address;
  try { address = new URL(url); } catch { return false; }
  if (url === 'about:blank') return true;
  if (!['http:', 'https:'].includes(address.protocol) || address.port === ownPort) return false;
  if (chat && chat.taken) return true;
  const site = ++siteCount;
  const near = await leadsHome(address.hostname);
  const answer = new Promise(answer => sites.set(site, answer));
  say({ site, chat: chat ? chat.id : 0, url, near });
  if (!chat || !chat.busy) {
    // Nobody can be asked now, so only what needs no question is opened.
    const yes = await answer;
    if (!yes && chat) chat.notes.push(`The page wanted to go to ${url.slice(0, 200)} by itself. That was stopped.`);
    return yes;
  }
  // The action that led there is not over before this is decided.
  chat.asking = Promise.all([chat.asking, answer]);
  chat.thinking++;
  const yes = await answer;
  chat.thinking--;
  if (!yes) chat.notes.push(`The user did not allow ${address.host}.`);
  return yes;
}

function add(chat, page, from) {
  const popup = !!from;
  if (chat.pages.includes(page)) return;
  chat.newTab = 0;
  chat.added++;
  homes.set(page, chat);
  if (popup) { popups.add(page); openedBy.set(page, from); }
  const refused = Date.now() - chat.refused < 3000;
  chat.refused = 0;
  if (popup && refused && empty(page)) {
    // Its page was not allowed, so nothing is in it.
    page.close().catch(() => {});
    return;
  }
  wires.set(page, redirects(chat, page));
  if (chat.pages.length >= MOST_TABS) {
    chat.notes.push('A new tab was closed again, because there are too many.');
    page.close().catch(() => {});
    return;
  }
  chat.pages.push(page);
  if (chat.taken) chat.looked = page;
  else chat.active = page;
  chat.active ||= page;
  measure(chat, page);
  page.on('popup', other => add(chat, other, page));
  page.on('dialog', dialog => {
    chat.notes.push(`The page showed a message, which was closed: ${dialog.message().slice(0, 300)}`);
    (dialog.type() === 'beforeunload' ? dialog.accept() : dialog.dismiss()).catch(() => {});
  });
  page.on('download', download => take(chat, page, download));
  page.on('filechooser', () => chat.notes.push('The page asks for a file. Only the user can give it one, outside of this browser.'));
  const main = request => { try { return request.isNavigationRequest() && request.frame() === page.mainFrame(); } catch { return false; } };
  page.on('request', request => { if (main(request)) underWay.set(page, request); });
  page.on('requestfailed', request => { if (underWay.get(page) === request) underWay.delete(page); });
  page.on('framenavigated', frame => { if (frame === page.mainFrame()) { underWay.delete(page); tell(chat); } });
  page.on('load', () => tell(chat));
  page.on('close', () => {
    const at = chat.pages.indexOf(page);
    if (at < 0) return;
    chat.pages.splice(at, 1);
    // Back to where it came from, as after a sign-in in a window of its own.
    const from = openedBy.get(page);
    const next = chat.pages.includes(from) ? from : chat.pages[Math.min(at, chat.pages.length - 1)];
    if (chat.active === page) chat.active = next;
    if (chat.looked === page) chat.looked = chat.taken ? next : undefined;
    show(chat);
  });
  show(chat);
}

/** Playwright follows a redirect without a word, so this stops at each one before the other site is reached. */
async function redirects(chat, page) {
  let session;
  try {
    session = await page.context().newCDPSession(page);
    const top = (await session.send('Page.getFrameTree')).frameTree.frame.id;
    session.on('Fetch.requestPaused', async paused => {
      const { requestId, request, frameId, redirectedRequestId } = paused;
      const fine = !redirectedRequestId || frameId !== top || await mayOpen(chat, request.url);
      (fine ? session.send('Fetch.continueRequest', { requestId }) : session.send('Fetch.failRequest', { requestId, errorReason: 'Aborted' })).catch(() => {});
    });
    await session.send('Fetch.enable', { patterns: [{ resourceType: 'Document', requestStage: 'Request' }] });
  } catch { /* The page is closed again. What is reached is checked once more before an agent sees it. */ }
  return session;
}

/** A page is as large as the place where it is drawn, and as sharp as the screen. */
async function measure(chat, page) {
  const { width, height, scale } = chat.view && chat.view.large ? chat.view : SMALL;
  const session = await wires.get(page);
  if (session) await session.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false }).catch(() => {});
}

/** A file comes in. It waits in a folder of its own, and Vriksh puts it where the user wants it. */
async function take(chat, page, download) {
  const open = [...loads.values()].filter(load => load.chat === chat).length;
  if (open >= MOST_LOADS) {
    chat.notes.push('A download was stopped, because too many are open.');
    return download.cancel().catch(() => {});
  }
  chat.loaded = Date.now();
  const at = begun.findIndex(load => load.url === download.url());
  const load = Object.assign(at < 0 ? { got: 0, total: 0 } : begun.splice(at, 1)[0], { chat, download, number: ++loadCount, since: Date.now(), told: 0 });
  loads.set(load.number, load);
  // What a page made itself has no address of its own.
  const from = [download.url(), page.isClosed() ? '' : page.url(), seen(chat) ? seen(chat).url() : ''].find(url => /^https?:/.test(url)) || '';
  say({ download: load.number, chat: chat.id, name: download.suggestedFilename(), from, total: load.total });
  const watch = setInterval(() => {
    if (Date.now() - load.since > STALLED) { load.cut = true; download.cancel().catch(() => {}); }
  }, 1000);
  const why = await download.failure().catch(error => plain(error));
  clearInterval(watch);
  const file = why ? '' : await download.path().catch(() => '');
  if (file) return say({ download: load.number, chat: chat.id, done: file });
  loads.delete(load.number);
  say({ download: load.number, chat: chat.id, failed: load.cut ? 'The connection was cut.' : why === 'canceled' ? '' : 'The file could not be loaded.' });
}

function progress(load) {
  if (!load.number || Date.now() - load.told < 250) return;
  load.told = Date.now();
  say({ download: load.number, chat: load.chat.id, got: load.got, total: load.total });
}

async function current(chat, make) {
  if (!chat.pages.length) {
    if (!make) throw new Error('No page is open yet. Open one first.');
    const page = await (await browser()).newPage();
    add(chat, page);
    await wires.get(page);
    await measure(chat, page);
  }
  return chat.taken ? seen(chat) : chat.active;
}

const list = chat => Promise.all(chat.pages.map(async page => ({
  title: (await soon(page.title(), '')).slice(0, 100), url: page.url(),
})));
/** What a page answers, unless it is too busy to. */
const soon = (answer, otherwise) => Promise.race([answer.catch(() => otherwise), new Promise(next => setTimeout(next, 1000, otherwise))]);

/** What the window shows above the picture. */
async function tell(chat) {
  const serial = chat.serial = ++told;
  const page = seen(chat);
  // A PDF or a picture stands alone in its tab, and can be saved.
  const [tabs, kind] = await Promise.all([list(chat), page && soon(page.evaluate(() => document.contentType), '')]);
  if (chat.serial !== serial) return;
  const file = !!kind && !/html|xml/.test(kind);
  say({ page: chat.id, tabs, seen: Math.max(chat.pages.indexOf(page), 0), active: Math.max(chat.pages.indexOf(chat.active), 0), file });
}

/** Sends pictures of the tab that is looked at, while somebody looks, and only then. */
async function show(chat) {
  tell(chat);
  const page = chat.view && seen(chat), large = chat.view && chat.view.large;
  if (chat.castOf === page && chat.castAs === chat.view) return;
  const old = chat.cast, view = chat.view;
  chat.cast = undefined;
  [chat.castOf, chat.castAs] = [page, view];
  clearTimeout(chat.still);
  if (old) old.detach().catch(() => {});
  if (!page) return;
  try {
    const cast = await page.context().newCDPSession(page);
    await measure(chat, page);
    if (chat.castOf !== page || chat.castAs !== view) return cast.detach().catch(() => {});
    chat.cast = cast;
    // Only the connection that has set the scale gets a picture with it.
    cast.eye = await wires.get(page);
    let last = '';
    cast.on('Page.screencastFrame', frame => {
      // The next one comes after this answer, so this is how often.
      setTimeout(() => cast.send('Page.screencastFrameAck', { sessionId: frame.sessionId }).catch(() => {}), large ? 40 : 100);
      if (chat.cast !== cast || frame.data === last) return;
      last = frame.data;
      // These know nothing of the scale of the screen. So in the large view they only tell that something changed.
      if (large) draw(chat, cast);
      else say({ frame: chat.id, picture: frame.data });
    });
    const most = large ? { quality: 60, maxWidth: view.width, maxHeight: view.height } : { quality: 80, maxWidth: SMALL.width / 2, maxHeight: SMALL.height / 2 };
    await cast.send('Page.startScreencast', { format: 'jpeg', ...most });
    if (large) draw(chat, cast);
  } catch { chat.castOf = undefined; }
}

/** One pixel of the picture for each of the screen. What moves is sent as JPEG, and what stands still without any loss. */
async function draw(chat, cast) {
  cast.fresh = true;
  if (cast.drawing) return;
  cast.drawing = true;
  clearTimeout(chat.still);
  try {
    while (cast.fresh && chat.cast === cast) {
      cast.fresh = false;
      const since = Date.now(), moves = since - (cast.drawn || 0) < 250;
      const { data } = await cast.eye.send('Page.captureScreenshot', moves ? { format: 'jpeg', quality: 90 } : { format: 'png', optimizeForSpeed: true });
      if (chat.cast !== cast) return;
      say({ frame: chat.id, picture: data });
      cast.drawn = Date.now();
      if (moves) {
        clearTimeout(chat.still);
        chat.still = setTimeout(() => draw(chat, cast), 300);
      }
      await new Promise(next => setTimeout(next, Math.max(5, 60 - (cast.drawn - since))));
    }
  } catch { /* The page is gone, and with it the picture. */ } finally { cast.drawing = false; }
}

const find = (page, ref) => {
  if (!/^[a-z]*\d+[a-z]*\d*$/i.test(ref || '')) throw new Error('This is not a ref. Take one from read, such as e12.');
  return page.locator('aria-ref=' + ref);
};

/** What an element is, for deciding whether the user must be asked. */
const describe = (element, secret) => {
  const name = e => [e.getAttribute('aria-label'), e.innerText, e.tagName === 'INPUT' && ['submit', 'button', 'image'].includes(e.type) ? e.value || e.alt || e.type : '',
    e.title, e.querySelector && e.querySelector('svg title') && e.querySelector('svg title').textContent, e.querySelector && e.querySelector('img[alt]') && e.querySelector('img[alt]').alt].map(t => (t || '').trim()).find(Boolean) || '';
  const control = element.closest('a,button,input,select,textarea,summary,label,[role=button],[role=link],[role=menuitem],[role=checkbox],[role=switch]') || element;
  const form = control.form || control.closest('form');
  const sends = form ? [...form.querySelectorAll('button:not([type=button]):not([type=reset]),input[type=submit],input[type=image]')].map(name) : [];
  return {
    name: name(control).replace(/\s+/g, ' ').slice(0, 120),
    kind: control.tagName.toLowerCase(),
    secret: control.matches(secret),
    // Pressing Enter in a field is the same as pressing these.
    sends: sends.map(s => s.replace(/\s+/g, ' ').slice(0, 120)).slice(0, 5),
    // Forms with a password sign somebody in, whatever their button is called.
    signs: !!(form && form.querySelector('input[type=password]')),
  };
};

/** Waits for what an action has set off: a page that is on its way, or a new tab. */
async function settle(page, chat) {
  const pause = time => new Promise(done => setTimeout(done, time));
  await pause(250);
  const until = Date.now() + 10000;
  const newTab = () => chat && chat.newTab && Date.now() - chat.newTab < 10000;
  while (Date.now() < until && !page.isClosed() && (underWay.has(page) || newTab())) await pause(50);
  if (chat && chat.active) page = chat.active;
  if (!page || page.isClosed()) return;
  await page.waitForLoadState('domcontentloaded', { timeout: 10000 }).catch(() => {});
}

/** The parts of a page, without the browser's own viewer for files. */
const parts = page => page.frames().filter(frame => !/^(chrome-extension|edge|chrome):/.test(frame.url()));

/** The page as text, without what is in secret fields. */
async function read(page) {
  const kind = await soon(page.evaluate(() => document.contentType), '');
  if (kind && !/html|xml|^text\//.test(kind)) return `This tab shows a file (${kind}) and no page. do=download saves it.`;
  let text = await page.ariaSnapshot({ mode: 'ai' });
  const hidden = [];
  for (const frame of parts(page)) {
    const fields = await frame.locator(SECRET).evaluateAll(all => all.map(e => e.value).filter(Boolean)).catch(() => null);
    if (fields === null && frame.isDetached()) continue;
    if (fields === null) throw new Error('A part of the page could not be checked for passwords. Try again.');
    hidden.push(...fields);
  }
  const lines = text.split('\n');
  for (let at = 0; at < lines.length; at++) {
    const field = /^(\s*- (?:textbox|searchbox|spinbutton|combobox)\b.*?\[ref=(\w+)\][^:]*):(?: .*)?$/.exec(lines[at]);
    if (!field) continue;
    if (await page.locator('aria-ref=' + field[2]).evaluate((e, secret) => e.matches(secret), SECRET, { timeout: 2000 }).catch(() => true)) {
      lines[at] = field[1] + ': (hidden)';
      const indent = /^\s*/.exec(field[1])[0].length;
      while (at + 1 < lines.length && /^\s*/.exec(lines[at + 1])[0].length > indent) lines.splice(at + 1, 1);
    }
  }
  text = lines.join('\n').replace(/ \[cursor=pointer\]/g, '');
  // A page can repeat what was typed somewhere else.
  for (const value of hidden.filter(v => v.length > 3)) {
    text = text.split(value).join('(hidden)').split(JSON.stringify(value).slice(1, -1)).join('(hidden)');
  }
  return text;
}

/** Lets the browser itself load what the tab shows, with its own sign-ins. */
const save = page => page.evaluate(() => {
  const link = document.createElement('a');
  [link.href, link.download] = [location.href, ''];
  document.documentElement.append(link);
  link.click();
  link.remove();
});

const actions = {
  async open(chat, { url, fresh }) {
    let page = await current(chat, true);
    const begin = Date.now();
    if (fresh && !empty(page)) {
      if (chat.pages.length >= MOST_TABS) throw new Error(`There are ${MOST_TABS} tabs. Close one first.`);
      page = await context.newPage();
      add(chat, page);
      await wires.get(page);
      await measure(chat, page);
    }
    let done;
    const going = page.goto(url, { waitUntil: 'domcontentloaded', timeout: 0 }).finally(() => { done = true; });
    going.catch(() => {});
    // How long the user thinks about a new site does not count.
    for (let waited = 0; !done && waited < PATIENCE; waited += chat.thinking ? 0 : 100) {
      await Promise.race([going.catch(() => {}), new Promise(next => setTimeout(next, 100))]);
    }
    if (!done) {
      const session = await page.context().newCDPSession(page);
      await session.send('Page.stopLoading').catch(() => {});
      session.detach().catch(() => {});
      throw new Error(`The site did not answer within ${PATIENCE / 1000} seconds.`);
    }
    try {
      await going;
    } catch (error) {
      // An address that is a file loads it, and the page stays as it was.
      if (chat.loaded < begin && !/Download is starting/.test(error.message)) throw error;
      if (fresh && empty(page) && chat.pages.length > 1) await page.close().catch(() => {});
      return { loading: true };
    }
    await settle(page, chat);
  },
  /** Saves the file at an address, or the one that the open tab shows. */
  async download(chat, { url }) {
    const tabs = chat.added;
    if (url && ((await actions.open(chat, { url, fresh: true })) || {}).loading) return { loading: true };
    const page = await current(chat), begin = Date.now();
    await save(page);
    while (chat.loaded < begin && Date.now() - begin < 10000) await new Promise(next => setTimeout(next, 50));
    if (chat.loaded < begin) throw new Error('This could not be saved as a file.');
    if (url && chat.added > tabs && chat.pages.length > 1) await page.close().catch(() => {});
    return { loading: true };
  },
  async look(chat, { ref }) {
    return { about: await find(await current(chat), ref).evaluate(describe, SECRET) };
  },
  /** What has the focus, as Enter or Space would press it. */
  async focused(chat) {
    const page = await current(chat);
    let frame = page.mainFrame();
    for (;;) {
      const element = (await frame.evaluateHandle(() => { let e = document.activeElement; while (e && e.shadowRoot && e.shadowRoot.activeElement) e = e.shadowRoot.activeElement; return e; })).asElement();
      const inside = element && await element.contentFrame();
      if (inside) { frame = inside; continue; }
      return { about: element ? await element.evaluate(describe, SECRET) : null };
    }
  },
  async read(chat) {
    return { text: await read(await current(chat)) };
  },
  async click(chat, { ref, name }) {
    const page = await current(chat), target = find(page, ref);
    await same(target, name);
    await target.click({ noWaitAfter: true });
    await settle(page, chat);
  },
  async type(chat, { ref, text, enter }) {
    const page = await current(chat), target = find(page, ref);
    const about = await target.evaluate(describe, SECRET);
    if (about.secret) throw new Error('Only the user types here.');
    if (about.kind === 'select') await choose(target, text);
    else await target.fill(text);
    if (enter) await target.press('Enter', { noWaitAfter: true });
    await settle(page, chat);
  },
  async key(chat, { key }) {
    const page = await current(chat);
    await page.keyboard.press(key);
    await settle(page, chat);
  },
  async tabs(chat, { tab, close }) {
    if (tab === undefined) return;
    const page = chat.pages[tab];
    if (!page) throw new Error('There is no such tab.');
    if (close) return page.close();
    chat.active = page;
    show(chat);
  },
  async picture(chat) {
    const page = await current(chat);
    const mask = parts(page).map(frame => frame.locator(SECRET));
    return { jpeg: (await page.screenshot({ type: 'jpeg', quality: 55, scale: 'css', mask, maskColor: '#444444' })).toString('base64') };
  },
  async wait(chat, { text, seconds }) {
    const page = await current(chat), timeout = Math.min(seconds || 10, 30) * 1000;
    if (text) await page.getByText(text).first().waitFor({ timeout });
    else await page.waitForTimeout(timeout);
  },
};

/** Takes one entry of a list, by its words. */
async function choose(target, text) {
  const all = await target.evaluate(e => [...e.options || []].map(o => o.label.trim()));
  const wanted = text.trim().toLowerCase();
  const index = all.findIndex(label => label.toLowerCase() === wanted);
  if (index < 0) throw new Error(`The list has no “${text.slice(0, 60)}”. It has: ${all.slice(0, 40).join(', ')}`.slice(0, 290));
  await target.selectOption({ index });
}

async function same(target, name) {
  const now = (await target.evaluate(describe, SECRET)).name;
  if (now !== name) throw new Error('The page changed meanwhile. Read it again.');
}

/** What the user does in the picture. None of it is ever written anywhere. */
async function user(chat, { kind, x, y, dx, dy, text, key, clicks, tab }) {
  if (kind === 'look' && chat.pages[tab]) {
    chat.looked = chat.taken || chat.pages[tab] !== chat.active ? chat.pages[tab] : undefined;
    return show(chat);
  }
  if (!chat.taken) return;
  if (kind === 'shut' && chat.pages[tab]) return chat.pages[tab].close();
  if (kind === 'fresh') {
    if (chat.pages.length < MOST_TABS) add(chat, await (await browser()).newPage());
    return;
  }
  const page = await current(chat, kind === 'goto');
  if (kind === 'move') await page.mouse.move(x, y);
  if (kind === 'down') { await page.mouse.move(x, y); await page.mouse.down({ clickCount: clicks || 1 }); }
  if (kind === 'up') { await page.mouse.move(x, y); await page.mouse.up({ clickCount: clicks || 1 }); }
  if (kind === 'wheel') { await page.mouse.move(x, y); await page.mouse.wheel(dx, dy); }
  if (kind === 'text') await page.keyboard.insertText(text);
  if (kind === 'key') await page.keyboard.press(key);
  if (kind === 'goto') await page.goto(/^[a-z]+:\/\//i.test(text) ? text : 'https://' + text, { waitUntil: 'commit' });
  if (kind === 'save') await save(page);
  if (kind === 'back') await page.goBack({ waitUntil: 'commit' });
  if (kind === 'reload') await page.reload({ waitUntil: 'commit' });
}

/** Closes the browser in peace, so that the newest sign-ins are written down. */
async function end() {
  const open = context || await Promise.resolve(opening).catch(() => {});
  if (open) await open.close().catch(() => {});
  process.exit(0);
}

async function heard(message) {
  if (message.do === 'end') return end();
  if (message.site) {
    const answer = sites.get(message.site);
    sites.delete(message.site);
    return answer && answer(message.yes);
  }
  if (message.do === 'cancel' || message.do === 'forget') {
    const load = loads.get(message.download);
    if (!load) return;
    if (message.do === 'cancel') await load.download.cancel().catch(() => {});
    loads.delete(message.download);
    return load.download.delete().catch(() => {});
  }
  const chat = chatOf(message.chat);
  if (message.do === 'view') {
    chat.view = message.on ? { large: message.large, width: message.width, height: message.height, scale: message.scale } : undefined;
    chat.pages.forEach(page => measure(chat, page));
    return show(chat);
  }
  if (message.do === 'taken') {
    // What the user still does comes first, and the agent goes on in the tab where they were.
    return chat.handing = Promise.resolve(message.on || chat.hands).then(() => {
      if (message.on) chat.looked = seen(chat);
      else [chat.active, chat.looked] = [seen(chat), undefined];
      chat.taken = message.on;
      show(chat);
    });
  }
  if (message.do === 'user') {
    // One after the other, in the order they were made.
    chat.hands = (chat.hands || Promise.resolve()).then(() => user(chat, message)).catch(() => {});
    return;
  }
  if (message.do === 'close') {
    const pages = chat.pages.splice(0);
    chats.delete(message.chat);
    await Promise.all(pages.map(page => page.close().catch(() => {})));
    return;
  }
  await chat.handing;
  chat.busy++;
  try {
    if (chat.taken) throw new Error('The user is using the browser.');
    const result = await actions[message.do](chat, message) || {};
    while (chat.asking) {
      const asking = chat.asking;
      await asking;
      if (chat.asking === asking) chat.asking = undefined;
      if (chat.active) await settle(chat.active, chat);
    }
    result.tabs = await list(chat);
    result.at = Math.max(chat.pages.indexOf(chat.active), 0);
    [result.url, result.title] = chat.active ? [chat.active.url(), result.tabs[result.at].title] : ['', ''];
    say({ id: message.id, ok: result, notes: chat.notes.splice(0) });
  } catch (error) {
    say({ id: message.id, error: plain(error), notes: chat.notes.splice(0) });
  } finally {
    chat.busy--;
    tell(chat);
  }
}

process.on('unhandledRejection', () => {});
let rest = '';
process.stdin.setEncoding('utf8').on('data', part => {
  const lines = (rest + part).split('\n');
  rest = lines.pop();
  for (const line of lines) if (line.trim()) heard(JSON.parse(line)).catch(() => {});
// The app is gone, or needs no browser any more.
}).on('end', end);
