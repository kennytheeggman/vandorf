// How grove's section pages read their streams, run by `sections_poll` in
// grove.rs: node grove_poll.js <path to web/>. It takes the reading code of
// grove_agent.html and grove_terminal.html, with the page's other names
// stubbed and a fake server that holds long polls, and checks that a
// section holds one only while it's on screen, that hiding it frees the
// connection at once, and that however it's hidden and shown its output
// comes whole, in order and once. From grove.html, it checks which
// sections are told they're on screen as the view shown changes.
'use strict';
const fs = require('fs'), path = require('path');
const web = process.argv[2];
const text = f => fs.readFileSync(path.join(web, f), 'utf8');
function cut(html, from, to){
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('not in the page: ' + from);
  return html.slice(a, b);
}
let failed = 0;
function check(ok, what){ if (!ok){ failed++; console.error('FAIL: ' + what); } }
const sleep = ms => new Promise(r => setTimeout(r, ms));
const PEEK = 20;

/* A stream of numbers, and its reads as fetch gives them. `lag` ms pass
   before an answer's body arrives, as over a connection. */
function server(){
  const s = { log: [], epoch: 1, closed: false, down: false, lag: 0, held: 0, most: 0, reads: 0, wake: [] };
  s.push = x => { s.log.push(x); s.wake.splice(0).forEach(f => f()); };
  s.close = () => { s.closed = true; s.wake.splice(0).forEach(f => f()); };
  s.fetch = (url, opts) => new Promise((ok, no) => {
    const q = new URL(url, 'http://x').searchParams, sig = opts.signal, gone = () => no(new Error('AbortError'));
    if (url.startsWith('/api/term/list')) return ok({ ok: true, json: async () => ({ ids: s.closed ? [] : [7] }) });
    s.reads++;
    if (sig.aborted) return gone();
    let held = false;
    const free = () => { if (held){ held = false; s.held--; } };
    sig.addEventListener('abort', () => { free(); gone(); });
    const answer = () => {
      free();
      if (sig.aborted) return;
      if (s.down) return no(new Error('down'));
      const from = +q.get('epoch') && +q.get('epoch') !== s.epoch ? 0 : +q.get('from');
      const xs = s.log.slice(from), next = s.log.length, closed = s.closed, epoch = s.epoch;
      const body = v => () => sleep(s.lag).then(() => v);          // even if it's been given up since
      ok({ ok: true, headers: { get: h => h === 'X-Next' ? String(next) : closed ? '1' : '0' },
           arrayBuffer: body(Uint8Array.from(xs).buffer),
           json: body({ ok: true, events: xs, next: next, epoch: epoch, closed: closed }) });
    };
    if (q.get('wait') === '0' || s.down || s.closed || s.log.length > +q.get('from')) return void setTimeout(answer, 0);
    held = true; s.held++; s.most = Math.max(s.most, s.held);
    s.wake.push(answer);
  });
  return s;
}

const kinds = {
  terminal: { file: 'grove_terminal.html', to: 'function dead(why)', make: (code, s, p) => {
    const t = { id: 7, from: 0, alive: true };
    return new Function('window', 'document', 'api', 't', 'xt', 'dead', code + '\nreturn poll;')(
      p.window, p.document, s.fetch, t, { write: b => p.got.push(...b) }, why => p.ends.push(why));
  } },
  agent: { file: 'grove_agent.html', to: 'function gone(){', make: (code, s, p) =>
    new Function('window', 'document', 'fetch', 'st', 'event', 'gone', 'open', 'waiting', 'idea', 'agent', 'session', 'TOKEN', code + '\nreturn poll;')(
      p.window, p.document, s.fetch, { from: 0, epoch: 0 }, x => p.got.push(x), () => p.ends.push('gone'), () => p.ends.push('open'), () => {}, 'i', 'a', 's', 't') },
};
const source = k => cut(text(kinds[k].file), 'var PEEK = 2000;', kinds[k].to).replace('PEEK = 2000', 'PEEK = ' + PEEK);
function page(kind){
  const s = server(), p = { s: s, got: [], ends: [], window: { parent: {} }, tab: [] };
  p.document = { hidden: false, addEventListener: (_, f) => p.tab.push(f) };
  p.poll = kinds[kind].make(source(kind), s, p);
  p.hideTab = h => { p.document.hidden = h; p.tab.forEach(f => f()); };
  return p;
}
const same = (p, what) => check(p.got.join() === p.s.log.join(), what + ': got ' + p.got.join() + ' of ' + p.s.log.join());

async function reads(kind){
  const is = w => kind + ': ' + w;
  { // Opened hidden: it's read, but holds nothing; shown, it holds one poll.
    const p = page(kind), s = p.s;
    s.push(1); p.poll.start(); await sleep(PEEK / 2);
    same(p, is('a section opened hidden reads what there is'));
    s.push(2); await sleep(PEEK * 3);
    same(p, is('and what comes while hidden'));
    check(s.most === 0, is('a hidden section holds no poll'));
    p.poll.visible(true); await sleep(5);
    check(s.held === 1, is('one on screen holds one: ' + s.held));
    s.push(3); await sleep(5);
    same(p, is('and reads at once'));
    p.poll.visible(true); await sleep(5);
    check(s.held === 1, is('told twice, still one: ' + s.held));
    p.poll.visible(false);
    check(s.held === 0, is('hiding it frees the connection at once'));
    s.push(4); p.poll.visible(true); await sleep(5);
    same(p, is('shown again, it has the rest at once'));
    p.hideTab(true);
    check(s.held === 0, is('so does hiding the browser\'s tab'));
    p.poll.visible(false); p.hideTab(false); await sleep(5);
    check(s.held === 0, is('a tab shown again holds none for a hidden section'));
    p.poll.visible(true); await sleep(5);
    check(s.held === 1 && s.most === 1, is('never more than one: ' + s.most));
    p.poll.stop();
    check(s.held === 0, is('stopped, it holds none'));
    const n = s.reads; p.poll.visible(false); p.poll.visible(true); await sleep(PEEK * 2);
    check(s.reads === n, is('nor reads when shown'));
  }
  { // Hidden and shown at every point of a read, as output keeps coming.
    const p = page(kind), s = p.s;
    s.lag = 3; p.poll.start();
    for (let i = 0; i < 200; i++){
      s.push(i);
      if (i % 3 === 0) p.poll.visible(i % 2 === 0);
      if (i % 7 === 0) p.poll.visible(true);
      await sleep(i % 5);
    }
    p.poll.visible(true); await sleep(30);
    same(p, is('nothing lost or repeated'));
    check(s.held === 1 && s.most === 1, is('one read at a time: ' + s.held + ', ' + s.most));
    p.poll.stop();
  }
  { // An end while hidden is told once, and ends the reading.
    const p = page(kind), s = p.s;
    p.poll.start(); s.push(1); s.close(); await sleep(PEEK * 4);
    same(p, is('the last output, before the end'));
    check(p.ends.length === 1, is('an end while hidden is told: ' + p.ends));
    const n = s.reads; p.poll.visible(true); await sleep(PEEK * 2);
    check(s.reads === n && p.ends.length === 1, is('once'));
  }
}

(async () => {
  const block = f => cut(text(f), 'poll begins.', 'poll ends.');
  check(block('grove_agent.html') === block('grove_terminal.html'), 'the pages\' pollers are the same');
  await Promise.all(Object.keys(kinds).map(reads));
  { // A new process's stream, found on being shown: the session is opened on it.
    const p = page('agent'), s = p.s;
    s.push(1); p.poll.start(); await sleep(PEEK / 2);
    s.epoch = 2; s.log = [8, 9]; p.poll.visible(true); await sleep(5);
    check(p.ends.join() === 'open' && p.got.join() === '1', 'a new process is opened, not read on: ' + p.ends + ' ' + p.got);
  }
  { // The map: only expanded sections of the view shown are on screen.
    const html = text('grove.html');
    const said = {}, view = (id, xs) => { const v = { id: id, el: { classList: { toggle: () => {} } } }; v.secs = xs.map((x, k) => ({ v: v, name: id + k, expanded: x })); return v; };
    const views = [view('a', [true, false]), view('b', [true])];
    const env = { views: views, KEEP: 4, store: () => {}, history: { replaceState: () => {} }, attention: {}, see: () => {}, makeView: null, drop: null, drawTree: () => {}, drawFoot: () => {},
                  viewOf: id => views.find(v => v.id === id), tell: (s, m) => { if (m.type === 'visible') said[s.name] = m.visible; } };
    const show = new Function(...Object.keys(env), 'var cur = null;\n' + cut(html, 'function show(id){', '/* An agent’s done') + cut(html, 'function tellVisible(s)', 'function sendContext') + '\nreturn show;')(...Object.values(env));
    show('a'); check(JSON.stringify(said) === '{"a0":true,"a1":false,"b0":false}', 'showing a: ' + JSON.stringify(said));
    show('b'); check(said.b0 && !said.a0 && !said.a1, 'showing b hides a\'s: ' + JSON.stringify(said));
  }
  if (failed){ console.error(failed + ' failed'); process.exit(1); }
  console.log('poll: ok');
})();
