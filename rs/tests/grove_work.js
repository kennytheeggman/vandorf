// How a node's work stands with git, in web/grove.html (workOf, the form its
// circle takes, and workWords, the tooltip's), run by `node_work` in
// grove.rs: node grove_work.js <path to grove.html>. It takes the pure part
// between its "node work" markers.
'use strict';
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const a = html.indexOf('/* node work: begin.'), b = html.indexOf('/* node work: end */');
if (a < 0 || b < 0) throw new Error('no node work in grove.html');
const { workOf, workWords, busy } = new Function(html.slice(a, b) + '\nreturn { workOf: workOf, workWords: workWords, busy: busy };')();

let failed = 0;
function check(what, node, form, words){
  const n = Object.assign({ status: 'active', branch: 'b', dirty: false, tracked: false, ahead: 0, missing: node.pull || 0, pull: 0, own: false }, node);
  const got = [workOf(n), workWords(n)];
  if (got[0] !== form || got[1] !== words){ failed++; console.error('FAIL: ' + what + ': ' + JSON.stringify(got) + ', not ' + JSON.stringify([form, words])); }
}
const idea = { kind: 'idea' }, pr = { kind: 'pr', tracked: true }, head = { kind: 'head', tracked: true };
const and = (x, y) => Object.assign({}, x, y);

check('a new idea', idea, 'none', 'no changes of its own');
check('an idea with changes', and(idea, { dirty: true }), 'local', 'uncommitted changes');
check('an idea with commits', and(idea, { own: true }), 'local', 'commits not pushed');
check('an idea with both', and(idea, { own: true, dirty: true }), 'local', 'uncommitted changes, commits not pushed');
check('an idea behind its parent only', and(idea, { behind: true }), 'none', 'no changes of its own');
check('an idea pushed by hand', and(idea, { own: true, tracked: true }), 'synced', 'everything committed and pushed');
check('an idea pushed by hand, behind', and(idea, { own: true, tracked: true, pull: 2 }), 'behind', '2 commits to pull');
check('an idea of nothing, behind its remote', and(idea, { tracked: true, pull: 1 }), 'behind', '1 commit to pull');
check('an idea of nothing, ahead of its remote', and(idea, { tracked: true, ahead: 1 }), 'none', 'no changes of its own');
check('a merged idea', and(idea, { own: true, status: 'merged' }), 'none', '');
check('a merged idea with changes', and(idea, { own: true, status: 'merged', dirty: true }), 'local', 'uncommitted changes');
check('a discarded idea', and(idea, { status: 'discarded' }), 'none', 'no changes of its own');
check('a discarded idea with commits', and(idea, { status: 'discarded', own: true }), 'local', 'commits not pushed');
for (const n of [pr, head]){
  check(n.kind + ' in sync', n, 'synced', 'everything committed and pushed');
  check(n.kind + ' with changes', and(n, { dirty: true }), 'local', 'uncommitted changes');
  check(n.kind + ' ahead', and(n, { ahead: 3 }), 'local', '3 commits to push');
  check(n.kind + ' one ahead', and(n, { ahead: 1 }), 'local', '1 commit to push');
  check(n.kind + ' behind', and(n, { pull: 2 }), 'behind', '2 commits to pull');
  check(n.kind + ' ahead and behind', and(n, { ahead: 3, pull: 2 }), 'local', '3 commits to push, 2 to pull');
  check(n.kind + ' behind with changes', and(n, { dirty: true, pull: 2 }), 'local', 'uncommitted changes, 2 commits to pull');
}
check('a pull request rebased here', and(pr, { ahead: 3, missing: 2, rebased: true, sync: 'rebased here, not pushed' }), 'local', 'rebased here, not pushed');
check('one rebased here, with changes', and(pr, { dirty: true, ahead: 3, missing: 2, pull: 1, rebased: true, sync: 'rebased here, not pushed, 1 to pull' }), 'local', 'uncommitted changes, rebased here, not pushed, 1 to pull');
check('one reset to before a commit it pushed', and(pr, { missing: 1 }), 'behind', '1 commit on the remote dropped here');
check('a pull request with no upstream', and(pr, { tracked: false }), 'synced', 'no upstream to compare with');
check('HEAD with no upstream', and(head, { tracked: false }), 'local', 'commits not pushed: no upstream');
check('a detached HEAD', and(head, { tracked: false, branch: '' }), 'synced', 'detached: no upstream to compare with');
// The spinner: while an agent works, in conflict or not.
for (const [what, n, want] of [
  ['working', { status: 'active', agent: { state: 'working' } }, true],
  ['working on a conflict', { status: 'active', agent: { state: 'working' }, follow: { state: 'conflict' } }, true],
  ['done', { status: 'active', agent: { state: 'done' } }, false],
  ['waiting on a background job', { status: 'active', agent: { state: 'waiting' } }, false],
  ['no agent', { status: 'active', agent: null }, false],
  ['discarded', { status: 'discarded', agent: { state: 'working' } }, false],
]) if (busy(n) !== want){ failed++; console.error('FAIL: busy, ' + what); }
process.exit(failed ? 1 : 0);
