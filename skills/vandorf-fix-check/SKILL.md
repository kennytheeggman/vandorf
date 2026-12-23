---
name: vandorf-fix-check
description: Fix errors from vcc check or vcc build in a vandorf project, by what each message means. Use when vcc reports an error or an implementation mismatch.
---

# Fix a vcc error

Run `vcc check`. Each error has a message, `file:line:col`, and the line with
the place underlined. A proc's later errors show only once its first is fixed,
so fix, check, repeat. Fix parse errors (`expected .., found ..`) first: they
hide everything else.

| The message says | What to do |
|---|---|
| `unknown node x` | A parameter? Write `P.x`, or `this.x` on P's edge. A variant? Write `X()`. Else a typo, or a func that isn't declared. |
| `X already has an outgoing edge` | One edge per node. Branching: a `switch`. Calling it again: `-> X(..) as X2`, and continue from `X2`. A recursive call: `-> P(..) as Inner`. |
| `X ends proc P but returns A, expected B` | X has no outgoing edge. Add one, often `X -> id(..)`, or correct P's type. |
| `the body of proc P starts from P` | Make the first edge `P -> ..`. |
| `X may not have run when Y's edge reads it` | Some path reaches Y without X. Merge the branches with `id(..) as N` and read N, or pass the value along. |
| `X runs inside a for each region, so its output is not visible here` | Use what `collect each` gave. |
| `path through X ends inside a for each region without a collect` | Every path in the region leads to its `collect each`. End branches with `id(..) as D`, then `D collect each (D) -> ..`. |
| `X runs in a spawn, so it can't have an edge of its own` | Put its later steps in a proc and spawn that. |
| `switch on X doesn't cover ..` | Add the arm. Prefer it to `else`, so a new variant is an error here again. |
| `else is never taken` | Remove the `else`. |
| `A is a variant of E; write A() to match it` | Do that. |
| `this switch matches patterns .., so its arms can't be conditions` | Nest: `Pat -> switch { (cond) -> .., else -> .. }`. |
| `expected ( and the call's arguments, found '{'` | A `spawn` or `for each` in a switch's arm. Lead to `id(..) as N`, and put it on N's edge. |
| `needs two operands of the same type` | No conversions: declare a func that converts. |
| `the type of this literal isn't known here` | An empty `[]` or `[:]` in `id(..) as N`. Put the state in the proc's parameters, or pass it through a func. |
| `Q is not a func; only funcs can be called in expressions` | Q is a proc: make it an edge, `-> Q(..)`, and read `Q` after. |
| `duplicate name X` | Another `.sys` file has it. Reuse that one, or pick another name. |
| `a type argument can't be a struct or enum written out` | Give it a `type`. |

From `vcc build`:

| The message says | What to do |
|---|---|
| `X is implemented by .., which does not define it` | Write the function with the signature under `expected`. |
| `whose signature doesn't match` | Compare `expected` and `found`. The declaration is the spec: change the code, unless the declaration is what's wrong. |
| `the doc comments of X and .. differ`, or one `has none` | The `//` lines above the declaration and the `///` (Go: `//`) above the function must be the same text. Copy one over the other. |
| `undefined: F`, `cannot find function` from the compiler | The functions the warnings above it named aren't written yet. |

Don't silence an error by weakening the graph: an `else -> id(0)` that hides a
case, a value passed around only to be readable. If a fix makes the graph say
something it didn't, stop and rethink it. Finish with `vcc graph <Proc>` and
the tests.

A read that may not have happened, before:

```sys
// error: Cached may not have run when P.Fetch's edge reads it: a path to P.Fetch skips it
proc P(key: string, fresh: bool): string {
	func Cached(key: string): string;
	func Fetch(key: string): string;
	func Show(new: string, old: string): string;
	P switch {
		(this.fresh) -> Fetch(key = this.key),
		else -> Cached(key = this.key)
	};
	Cached -> Fetch(key = P.key);
	Fetch -> Show(new = this, old = Cached);
}
```

and after, with a node both branches go through:

```sys
proc P(key: string, fresh: bool): string {
	func Cached(key: string): string;
	func Fetch(key: string): string;
	func Show(new: string, old: string): string;
	P switch {
		(this.fresh) -> id("") as Old,
		else -> Cached(key = this.key)
	};
	Cached -> id(this) as Old;
	Old -> Fetch(key = P.key);
	Fetch -> Show(new = this, old = Old);
}
```
