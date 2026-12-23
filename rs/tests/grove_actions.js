// The page's Build, Run and Test buttons, and that an interior can't have
// a command run, by `actions_buttons` in grove.rs: node grove_actions.js
// <path to grove.html>. It takes drawActions, run and the message listener
// from the page, with its other names stubbed.
'use strict';
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
function part(from, to){
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('no ' + from + ' in grove.html');
  return html.slice(a, b);
}
let failed = 0;
function check(ok, what){ if (!ok){ failed++; console.error('FAIL: ' + what); } }
const soon = () => new Promise(r => setTimeout(r, 0));

function page(idle){
  const box = { kids: [], set textContent(_){ this.kids = []; }, appendChild(b){ this.kids.push(b); } };
  const p = { box: box, told: [], toasts: [], views: [], listener: null };
  const section = (v, interior, ready, term) => { const s = { v: v, interior: interior, ready: ready, term: term, expanded: true, queue: [], el: { classList: { add(){} } }, sub: {} }; v.secs.push(s); return s; };
  p.section = section;
  const env = {
    $: () => box, el: (tag, cls, text) => ({ tag: tag, cls: cls, text: text, setAttribute(k, v){ this[k] = v; } }),
    toast: m => p.toasts.push(m), views: p.views, viewOf: id => p.views.find(v => v.id === id) || null,
    api: () => Promise.resolve({ idle: idle }), toggle: s => { s.expanded = true; }, tell: (s, m) => p.told.push([s, m]),
    addSection: (v, interior) => section(v, interior, false, 0),
    sectionOf: src => src, sendContext(){}, tellVisible(){}, save(){}, isAgent: () => false, dropped: {}, droppedSession: {}, key(){}, cur: '', attention: {}, drawTree(){},
    window: { addEventListener: (_, f) => { p.listener = f; } },
  };
  const names = Object.keys(env);
  p.draw = new Function(...names, part('var LABELS', "/* Shown nodes in the tree's order") + part('function run(', '/* Shows the sections grove added') +
    part("window.addEventListener('message'", '/* ---- Shortcuts') + '\nreturn drawActions;')(...names.map(k => env[k]));
  p.names = () => box.kids.map(b => b['aria-label']).join();
  return p;
}
const all = [{ name: 'build', cmd: 'make' }, { name: 'run', cmd: 'make serve' }, { name: 'test', cmd: 'make test' }];

(async () => {
  {
    const p = page([4]), v = { id: 'a', secs: [] };
    p.views.push(v);
    p.section(v, 'terminal', true, 3);
    const t = p.section(v, 'terminal', true, 4);
    p.draw({ id: 'a', actions: all });
    check(p.names() === 'Build,Run,Test', 'three buttons: ' + p.names());
    check(p.box.kids[1].title === 'Run: make serve', "the tooltip is the name and the command");
    check(p.box.kids.every(b => /^<svg/.test(b.innerHTML)), 'each has an icon');
    await soon();
    check(!p.told.length, 'nothing runs without a click');
    const kept = p.box.kids[0];
    p.draw({ id: 'a', actions: all.map(x => Object.assign({}, x)) });
    check(p.box.kids[0] === kept, 'a refresh that changes nothing keeps the buttons');
    kept.onclick(); await soon();
    check(p.told.length === 1 && p.told[0][0] === t && p.told[0][1].type === 'run' && p.told[0][1].cmd === 'make', 'it goes to the terminal at its prompt');

    p.draw({ id: 'a', actions: [all[2]] });
    check(p.names() === 'Test', 'only the one configured');
    p.draw({ id: 'a', actions: [] }); check(p.names() === '', 'none configured');
    p.draw({ id: 'b' }); check(p.names() === '', 'no file');
    p.draw({ id: 'a', actionsError: 'grove.toml: no' });
    check(p.box.kids.length === 1 && p.box.kids[0].title === 'grove.toml: no', 'an error is shown, with why');
    p.box.kids[0].onclick(); check(p.toasts.join() === 'grove.toml: no', 'and on a click');
    p.draw(undefined); check(p.names() === '', 'no node');
  }
  // The same actions in two nodes: each node's buttons run in its own. With
  // no terminal at its prompt, in a new one, once it's ready.
  {
    const p = page([]), a = { id: 'a', secs: [] }, b = { id: 'b', secs: [] };
    p.views.push(a, b);
    p.draw({ id: 'a', actions: all }); p.draw({ id: 'b', actions: all });
    p.box.kids[2].onclick(); await soon();
    check(!a.secs.length && b.secs.length === 1 && b.secs[0].queue.join() === 'make test', "the shown node's new terminal gets it");
    p.listener({ source: b.secs[0], data: { grove: 1, type: 'term', id: 9 } });
    check(p.told.length === 1 && p.told[0][1].cmd === 'make test', 'once it has started');
  }
  // An interior's `run` does nothing.
  {
    const p = page([4]), v = { id: 'a', secs: [] };
    p.views.push(v);
    p.section(v, 'terminal', true, 4);
    const x = p.section(v, 'notebook', false, 0);
    p.listener({ source: x, data: { grove: 1, type: 'title', title: 'hi' } });
    check(x.title === 'hi', 'the listener hears the interior');
    p.listener({ source: x, data: { grove: 1, type: 'run', cmd: 'touch pwned' } }); await soon();
    check(!p.told.length && v.secs.length === 2 && v.secs.every(s => !s.queue.length), "an interior's run isn't");
  }
  if (failed){ console.error(failed + ' failed'); process.exit(1); }
  console.log('actions: ok');
})();
