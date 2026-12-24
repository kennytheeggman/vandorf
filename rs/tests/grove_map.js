// The map's layout in web/grove.html (#45), run by `map_layout` in
// grove.rs: node grove_map.js <path to grove.html>. It takes the page's
// pure layout code, between its "map layout" markers, and checks the
// rules: each parent's children between its boundary points, families
// never interleaving, each balanced around its parent, ring 1 ordered by
// depth, chains running straight,
// rings widening rather than slices, and the same tree always laying out
// the same way.
'use strict';
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const m = html.match(/\/\* map layout: begin[\s\S]*?\/\* map layout: end \*\//);
if (!m) throw new Error('no map layout markers in grove.html');
// The page's script is one scope: a name the layout declares must be
// declared nowhere else in it, or one would replace the other.
const script = html.slice(html.indexOf('<script>'), html.lastIndexOf('</script>'));
for (const [, name] of m[0].matchAll(/^(?:function|var) ([A-Za-z_$][\w$]*)/gm)){
  const n = script.match(new RegExp('^(?:async )?(?:function|var) ' + name.replace('$', '\\$') + '\\b', 'gm')).length;
  if (n !== 1) throw new Error(name + ' is declared ' + n + ' times in the page');
}
const L = new Function(m[0] + '\nreturn { place: place, boundary: boundary, RING: RING, GAP: GAP, RING_MAX: RING_MAX };')();

let failed = 0;
function check(ok, what){ if (!ok){ failed++; console.error('FAIL: ' + what); } }
const TAU = 2 * Math.PI;
function diff(a, b){ return ((a - b + 3 * Math.PI) % TAU + TAU) % TAU - Math.PI; }

/* A tree from a spec: { id: [children...] }, built as treeOf builds it. */
function tree(spec, shuffle){
  function build(id, depth){
    let ks = (spec[id] || []).slice();
    if (shuffle) ks.reverse();
    const n = { i: { id: id }, depth: depth, kids: ks.map(k => build(k, depth + 1)) };
    n.leaves = n.kids.length ? n.kids.reduce((s, c) => s + c.leaves, 0) : 1;
    return n;
  }
  return build('', 0);
}
function nodes(t){ const out = []; (function w(n, p){ out.push({ n: n, p: p }); n.kids.forEach(c => w(c, n)); })(t, null); return out; }

function rules(name, spec){
  const t = tree(spec), to = L.place(t), ring = to[''].ring;
  const all = nodes(t);
  // Radii: evenly spaced rings.
  all.forEach(({ n }) => check(Math.abs(to[n.i.id].r - n.depth * ring) < 1e-9, name + ': ' + n.i.id + ' on its ring'));
  // Between its parent's boundary points, from ring 2 out.
  all.forEach(({ n, p }) => {
    if (!p || n.depth < 2) return;
    const d = Math.abs(diff(to[n.i.id].a, to[p.i.id].a));
    check(d <= L.boundary(n.depth) + 1e-9, name + ': ' + n.i.id + ' within ' + p.i.id + "'s boundary points (" + (d * 180 / Math.PI).toFixed(1) + '°)');
  });
  // On each ring, families are contiguous and neighbours at least GAP apart.
  const rings = {};
  all.forEach(({ n, p }) => { if (p) (rings[n.depth] = rings[n.depth] || []).push({ a: to[n.i.id].a, p: p.i.id, id: n.i.id }); });
  Object.keys(rings).forEach(k => {
    const r = rings[k].sort((x, y) => x.a - y.a);
    let changes = 0;
    for (let j = 0; j < r.length; j++){
      const nx = r[(j + 1) % r.length];
      if (nx.p !== r[j].p) changes++;
      if (r.length > 1){
        const gap = j + 1 < r.length ? nx.a - r[j].a : nx.a + TAU - r[j].a;
        check(ring >= L.RING_MAX - 1e-9 || gap * k * ring >= L.GAP - 1e-6, name + ': ring ' + k + ' gap after ' + r[j].id + ' is ' + (gap * k * ring).toFixed(1) + 'px');
      }
    }
    const fams = new Set(r.map(x => x.p)).size;
    check(fams === 1 ? changes === 0 : changes === fams, name + ': ring ' + k + ' families interleave');
  });
  // The same tree, its children in another order, lays out the same.
  const again = L.place(tree(spec, true));
  Object.keys(to).forEach(id => check(Math.abs(diff(to[id].a, again[id].a)) < 1e-9 && Math.abs(to[id].r - again[id].r) < 1e-9, name + ': ' + id + ' stable'));
  return to;
}

const UP = -Math.PI / 2, DOWN = Math.PI / 2;

// One chain: straight up.
let to = rules('chain', { '': ['a'], a: ['b'], b: ['c'] });
['a', 'b', 'c'].forEach(id => check(Math.abs(diff(to[id].a, UP)) < 1e-9, 'chain: ' + id + ' straight up'));

// Ring 1 by depth: deepest top, second bottom, shallowest at the sides.
to = rules('depth', {
  '': ['s1', 'd3', 's2', 'd2', 'd1'],
  d3: ['d3a'], d3a: ['d3b'], d3b: ['d3c'],
  d2: ['d2a'], d2a: ['d2b'],
  d1: ['d1a'],
});
check(Math.abs(diff(to.d3.a, UP)) < .35, 'depth: deepest at the top');
check(Math.abs(diff(to.d2.a, DOWN)) < .35, 'depth: second at the bottom');
['s1', 's2'].forEach(id => ['d3', 'd2'].forEach(d => check(Math.abs(Math.sin(to[id].a)) < Math.abs(Math.sin(to[d].a)), 'depth: ' + id + ' nearer the sides than ' + d)));
['d3a', 'd3b', 'd3c'].forEach(id => check(Math.abs(diff(to[id].a, to.d3.a)) < 1e-9, 'depth: ' + id + ' runs straight out'));
// Ties break by id: d1's place doesn't depend on the order given.
to = rules('ties', { '': ['b', 'a', 'c'] });

// Inside a slice: balanced around the parent's bearing, whatever the depths.
const off = (to, id, p) => diff(to[id].a, to[p].a);
function balanced(name, to, p, kids){
  const at = kids.map(id => off(to, id, p));
  check(Math.abs(Math.min(...at) + Math.max(...at)) < 1e-9, name + ': balanced around ' + p);
}
const fromVertical = (to, id) => Math.acos(Math.min(1, Math.abs(Math.sin(to[id].a))));
to = rules('pair', { '': ['p'], p: ['x', 'y'] });
balanced('pair', to, 'p', ['x', 'y']);
check(Math.abs(off(to, 'x', 'p')) > .1, 'pair: either side');
to = rules('lone deep', { '': ['p'], p: ['x', 'deep'], deep: ['deep1', 'deep2', 'deep3'] });
balanced('lone deep', to, 'p', ['x', 'deep']);
// A parent straight up: the deepest in the middle, the rest outwards.
to = rules('slice', { '': ['p'], p: ['x', 'deep', 'y'], deep: ['deep1'] });
balanced('slice', to, 'p', ['x', 'deep', 'y']);
check(Math.abs(off(to, 'deep', 'p')) < 1e-9, 'slice: the deepest in the middle');
// Straight down too, where rounding mustn't choose the order.
to = rules('down', { '': ['p', 'q'], p: ['p1'], p1: ['p2'], p2: ['p3'], q: ['x', 'deep', 'y'], deep: ['deep1'] });
balanced('down', to, 'q', ['x', 'deep', 'y']);
check(Math.abs(off(to, 'deep', 'q')) < 1e-9, 'down: the deepest in the middle');
// The tree this was noticed on: #67, off vertical, with two childless ideas.
to = rules('noticed', { '': ['pr@67', 'pr@79', '07ec7793', '0d117b87', '3fd4817c', '4aaa0374', 'f70e59db'], 'pr@67': ['b42fe448', 'e0aeee52'], '3fd4817c': ['a54708c4'] });
balanced('noticed', to, 'pr@67', ['b42fe448', 'e0aeee52']);
check(Math.abs(off(to, 'a54708c4', '3fd4817c')) < 1e-9, 'noticed: an only child straight out');

// Off vertical, in each quarter: the deeper, the nearer vertical. Each ring-1
// node has the same family, so they're spread over the whole circle.
const round = { '': [] };
for (let j = 0; j < 8; j++){
  const p = 'p' + j;
  round[''].push(p);
  round[p] = [p + 'a', p + 'b', p + 'c'];
  round[p + 'b'] = [p + 'b1']; round[p + 'b1'] = [p + 'b2'];
  round[p + 'c'] = [p + 'c1'];
}
to = rules('round', round);
const quarters = new Set();
round[''].forEach(p => {
  balanced('round', to, p, round[p]);
  if (fromVertical(to, p) < .5 || Math.abs(Math.cos(to[p].a)) > .99) return;
  quarters.add((Math.sin(to[p].a) < 0 ? 'top' : 'bottom') + (Math.cos(to[p].a) < 0 ? 'left' : 'right'));
  check(fromVertical(to, p + 'b') < fromVertical(to, p + 'c') && fromVertical(to, p + 'c') < fromVertical(to, p + 'a'), 'round: ' + p + "'s deeper children nearer vertical");
});
check(quarters.size === 4, 'round: parents in every quarter, not only ' + [...quarters]);

// Crowded neighbours: slices overlap and are split, and rings widen.
const crowd = { '': [] };
for (let j = 0; j < 8; j++){ crowd[''].push('p' + j); crowd['p' + j] = []; for (let c = 0; c < 4; c++) crowd['p' + j].push('p' + j + 'c' + c); }
to = rules('crowd', crowd);
check(to[''].ring > L.RING, 'crowd: rings widen');
const wide = { '': ['p'], p: [] };
for (let c = 0; c < 20; c++) wide.p.push('c' + (c < 10 ? '0' : '') + c);
to = rules('wide', wide);
check(to[''].ring > L.RING, 'wide: a narrow slice widens the rings');

// Deep and bushy, with families going all the way round a ring.
const bush = { '': ['a', 'b', 'c'] };
['a', 'b', 'c'].forEach(x => { bush[x] = [x + '1', x + '2', x + '3']; bush[x + '1'] = [x + '1a', x + '1b']; bush[x + '2'] = [x + '2a']; });
rules('bush', bush);

if (failed){ console.error(failed + ' failed'); process.exit(1); }
console.log('map layout ok');
