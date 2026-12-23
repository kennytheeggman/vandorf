// What web/grove.html asks of grove as a section is closed, run by
// `sections_close` in grove.rs: node grove_close.js <path to grove.html>.
// It takes toggle and close with the page's other names stubbed, and checks
// that × ends an agent's session, by its id and the section's name (all
// there is while it opens), and a terminal, and that collapsing one, or
// letting go of its node's view, ends neither.
'use strict';
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
function cut(from, to){
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('no ' + from + ' in grove.html');
  return html.slice(a, b);
}
const src = cut('function toggle(s){', '/* Orders the sections') + cut('function drop(v){', '/* ----');

let failed = 0;
function check(ok, what){ if (!ok){ failed++; console.error('FAIL: ' + what); } }

function page(){
  const calls = [], views = [];
  const env = {
    views: views, dropped: {}, droppedSession: {},
    isAgent: n => n === 'claude',
    api: (path, body) => { calls.push([path, body]); return Promise.resolve({}); },
    layout: () => {}, save: () => {}, tell: () => {}, tellVisible: () => {}, clearAttention: () => {}, toast: () => {},
  };
  const names = Object.keys(env);
  const P = new Function(...names, src + '\nreturn { toggle: toggle, close: close, drop: drop };')(...names.map(k => env[k]));
  const v = { id: 'i1', secs: [], el: { remove: () => {} } };
  views.push(v);
  const sec = o => { const s = Object.assign({ v: v, term: 0, session: '', expanded: true, key: 'k', el: { remove: () => {} } }, o); v.secs.push(s); return s; };
  return { P: P, calls: calls, env: env, v: v, sec: sec };
}

{
  const { P, calls, env, v, sec } = page();
  const s = sec({ interior: 'claude', session: 's1', key: 'k1' }), other = sec({ interior: 'claude', session: 's2' });
  P.toggle(s); P.toggle(s);
  check(calls.length === 0, 'collapsing ends nothing');
  P.close(s);
  check(JSON.stringify(calls) === JSON.stringify([['/api/acp/close', { idea: 'i1', agent: 'claude', session: 's1', section: 'k1' }]]), '× closes the session: ' + JSON.stringify(calls));
  check(env.droppedSession.s1 && v.secs.length === 1 && v.secs[0] === other, 'only that section goes, and it isn\'t adopted again');
}
{
  const { P, calls, sec } = page();
  P.close(sec({ interior: 'claude', key: 'k2' }));
  check(calls.length === 1 && calls[0][1].session === '' && calls[0][1].section === 'k2', 'one still opening is closed by its name');
}
{
  const { P, calls, sec } = page();
  P.close(sec({ interior: 'terminal', term: 4 }));
  check(calls.length === 1 && calls[0][0] === '/api/term/kill?id=4', 'a terminal is killed');
  P.close(sec({ interior: 'ide' }));
  check(calls.length === 1, 'nothing is asked for another interior');
}
{
  const { P, calls, v, sec } = page();
  sec({ interior: 'claude', session: 's1' });
  P.drop(v);
  check(calls.length === 0, 'a view let go of ends nothing');
}
if (failed){ console.error(failed + ' failed'); process.exit(1); }
console.log('close: ok');
