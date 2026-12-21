// What web/grove.html's adopt shows of a shown idea's sections, run by
// `adopt_sections` in grove.rs: node grove_adopt.js <path to grove.html>.
// It takes adopt (from `var dropped` to the message listener) with the
// page's other names stubbed, and checks that an agent's session grove
// started in an idea already viewed (`grove acp`) becomes a section of the
// view, and is saved with it, unless one has it or it was closed there;
// and that a terminal still needs grove's lists to say it's the view's.
'use strict';
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const a = html.indexOf('var dropped = {};'), b = html.indexOf("window.addEventListener('message'", a);
if (a < 0 || b < 0) throw new Error('no adopt in grove.html');

let failed = 0;
function check(ok, what){ if (!ok){ failed++; console.error('FAIL: ' + what); } }

function page(views, byId, lists){
  const saved = [];
  const env = {
    views: views, byId: byId,
    isAgent: n => n === 'claude',
    addSection: (v, interior, expanded, term, quiet, session) => { const s = { v: v, interior: interior, expanded: expanded, term: term || 0, session: session || '' }; v.secs.push(s); return s; },
    layout: () => {},
    save: v => saved.push(v.secs.map(s => s.interior + ':' + (s.session || s.term))),
    api: path => Promise.resolve(path === '/api/term/list' ? { ids: lists.ids } : { ids: lists.mine }),
  };
  const names = Object.keys(env);
  const P = new Function(...names, html.slice(a, b) + '\nreturn { adopt: adopt, dropped: dropped, droppedSession: droppedSession };')(...names.map(k => env[k]));
  return { P: P, saved: saved };
}
function view(id, secs){ const v = { id: id, secs: [] }; secs.forEach(s => v.secs.push(Object.assign({ v: v, term: 0, session: '', expanded: true }, s))); return v; }

(async () => {
  // A session grove acp added to an idea viewed before it: adopted, saved.
  {
    const v = view('59', [{ interior: 'terminal', term: 3 }]);
    const byId = { '59': { id: '59', sections: [{ interior: 'terminal', term: 3, expanded: true }, { interior: 'claude', session: 's1', expanded: true }] } };
    const { P, saved } = page([v], byId, { ids: [3], mine: [3] });
    P.adopt(); await new Promise(r => setTimeout(r, 0));
    check(v.secs.length === 2 && v.secs[1].session === 's1', 'the session is adopted as a section');
    check(saved.length === 1 && saved[0].join() === 'terminal:3,claude:s1', 'the view is saved with it: ' + JSON.stringify(saved));
    P.adopt(); await new Promise(r => setTimeout(r, 0));
    check(v.secs.length === 2 && saved.length === 1, 'adopted once');
  }
  // One the view has, or closed: not adopted.
  {
    const v = view('x', [{ interior: 'claude', session: 's1' }]);
    const byId = { x: { id: 'x', sections: [{ interior: 'claude', session: 's1' }, { interior: 'claude', session: 's2' }, { interior: 'claude', session: '' }] } };
    const { P, saved } = page([v], byId, { ids: [], mine: [] });
    P.droppedSession.s2 = true;
    P.adopt(); await new Promise(r => setTimeout(r, 0));
    check(v.secs.length === 1 && saved.length === 0, 'neither a session the view has, one closed there, nor none is adopted');
  }
  // A gone view adopts nothing; a terminal not the view's isn't adopted.
  {
    const g = view('g', []); g.gone = true;
    const v = view('t', []);
    const byId = { g: { id: 'g', sections: [{ interior: 'claude', session: 's9' }] }, t: { id: 't', sections: [{ interior: 'terminal', term: 7 }, { interior: 'terminal', term: 8 }] } };
    const { P } = page([g, v], byId, { ids: [7, 8], mine: [8] });
    P.adopt(); await new Promise(r => setTimeout(r, 0));
    check(g.secs.length === 0, 'a gone view adopts nothing');
    check(v.secs.length === 1 && v.secs[0].term === 8, 'only the view\'s own terminal is adopted');
  }
  if (failed){ console.error(failed + ' failed'); process.exit(1); }
  console.log('adopt: ok');
})();
