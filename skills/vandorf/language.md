# The language

Every example here is a whole program that `vcc check` accepts, unless it
starts with `// error:`, which is what vcc says of it.

All of a project's `.sys` files share one namespace: a type, interface, func
or proc declared in one is used from any other, in any order, with no imports.
Two top-level things can't have the same name, in any files.

## Funcs and interfaces

```sys
// The area of a circle.
func Area(r: float): float = "../rs/src/geo.rs:area", "../go/app/geo.go:Area";
func Log(line: string);

interface Store {
	func Load(key: string): string = "../rs/src/store.rs:load";
	func Save(key: string, value: string);
}

proc P(key: string): void {
	// Local to P. Other procs can have their own Clean.
	func Clean(s: string): string;
	P -> Store.Load(key = this.key);
	Store.Load -> Clean(s = this);
	Clean -> Store.Save(key = P.key, value = this);
}
```

- Parameters and results are typed. Without a result type a **func** returns
  `void`. A **proc** must say its type, `void` included.
- `= "file:function"` names the implementations, one per backend by
  extension (`.rs`, `.go`), relative to this `.sys` file. With none for a
  backend, a stub that fails is called, so a design can be checked, built and
  drawn before it's written.
- The `//` lines directly above a declaration are its doc comment. The
  implementation must carry the same text, or `vcc build` fails. A comment
  about something else needs a blank line after it.
- Declare a func inside the proc that uses it, or at the top level if several
  do. Interfaces are top-level only.
- A nested proc is followed by `;`. A top-level one isn't.

```sys
// error: expected : and the proc's type, found '{'
proc P(n: int) {
	func F(n: int);
	P -> F(n = this.n);
}
```

## Procs and edges

```sys
proc P(a: int, b: string): string {
	func Repeat(n: int, s: string): string;
	func Trim(s: string): string;
	P -> Repeat(n = this.a, s = this.b);
	Repeat -> Trim(s = this);
	Trim -> id(P.b + ": " + this);
}
```

`P`, the **signature node**, runs first and its output is the parameters.
Parameters aren't names of their own:

```sys
// error: argument n of P.F: unknown node n
proc P(n: int): int {
	func F(n: int): int;
	P -> F(n = n);
}
```

The body must start from it:

```sys
// error: the body of proc P starts from P: write `P -> ..` first, found F
proc P(n: int): int {
	func F(n: int): int;
	F -> id(this);
	P -> F(n = this.n);
}
```

Arguments are named, and every parameter is given:

```sys
// error: expected = after the argument's name, found '.'
proc P(n: int): int {
	func F(n: int): int;
	P -> F(this.n);
}
```

```sys
// error: call to P.F is missing argument m
proc P(n: int): int {
	func F(n: int, m: int): int;
	P -> F(n = this.n);
}
```

**One outgoing edge per node.** A second one is an error, also when it comes
from calling the same func twice. `as` makes a second instance, a node of its
own:

```sys
// error: F already has an outgoing edge
proc P(n: int): int {
	func F(n: int): int;
	func Add(a: int, b: int): int;
	P -> F(n = this.n);
	F -> F(n = 2);
	F -> Add(a = this, b = 1);
}
```

```sys
proc P(n: int): int {
	func F(n: int): int;
	func Add(a: int, b: int): int;
	P -> F(n = this.n);
	F -> F(n = 2) as F2;
	F2 -> Add(a = F, b = this);
}
```

A node with no outgoing edge ends the proc, so its type must be the proc's:

```sys
// error: P.F ends proc P but returns int, expected string
proc P(n: int): string {
	func F(n: int): int;
	P -> F(n = this.n);
}
```

Several edges may lead **into** one node (branches that meet). There, `this`
on that node's own edge is its output, whichever way it was reached.

### What an edge can read

`this`, and any node that ran on **every** path to the edge's source.

```sys
// error: A may not have run when P.B's edge reads it: a path to P.B skips it
proc P(n: int): int {
	func A(n: int): int;
	func B(n: int): int;
	func C(n: int): int;
	P switch {
		(this.n > 0) -> A(n = 1),
		else -> B(n = 2)
	};
	A -> C(n = this);
	B -> C(n = A);
}
```

To use a value made on either branch, merge the branches into one node with
`id(..) as N` and read that:

```sys
proc P(n: int): int {
	func A(n: int): int;
	func B(n: int): int;
	func C(n: int, first: int): int;
	P switch {
		(this.n > 0) -> A(n = 1),
		else -> B(n = 2)
	};
	A -> id(this) as Got;
	B -> id(this) as Got;
	Got -> C(n = this, first = P.n);
}
```

A void node has no output: `Log -> Next(x = P.n)` is fine, `Log -> Next(x =
this)` is `this has type void, but int is expected`.

### Not warned about

vcc accepts these. Look for them in `vcc graph`:

- a node with an edge that no edge leads to: it never runs, and `vcc graph`
  leaves it out;
- a loop that never ends;
- a declared func that nothing calls.

## id

`id(value)` ends the proc with a value. `id(value) as N` doesn't end it: N is
a node whose output is the value, with an edge of its own. Use it to name a
value, to merge branches, or as a loop's head. Every `id(..) as N` with the
same N is the same node, and their values must have one type.

A bare literal takes its type from where it's going. An empty `[]` or `[:]`
in an `id(..) as N` has none:

```sys
// error: field acc: the type of this literal isn't known here
proc Below(n: int): []int {
	Below -> id({ i = 0, acc = [] }) as L;
	L switch {
		(L.i == Below.n) -> id(L.acc),
		else -> id({ i = L.i + 1, acc = L.acc + [L.i] }) as L
	};
}
```

Carry the state in the proc's parameters instead, whose types are declared:

```sys
proc Below(s: { n: int, i: int, acc: []int }): []int {
	Below switch {
		(this.s.i == this.s.n) -> id(this.s.acc),
		else -> Below(s = { ..this.s, i = this.s.i + 1, acc = this.s.acc + [this.s.i] })
	};
}
```

## Loops and recursion

`-> P(..)` inside P goes back to the start with new parameters: a loop, with
no stack. `P.x` then reads the current round's.

`-> P(..) as Inner` is a call: another run of P, whose result is `Inner`.

```sys
proc Fib(n: int): int {
	Fib switch {
		(this.n < 2) -> id(this.n),
		else -> Fib(n = this.n - 1) as A
	};
	A -> Fib(n = Fib.n - 2) as B;
	B -> id(A + this);
}
```

Without the `as`, the recursive call is a loop, and what comes after it
clashes with the proc's first edge:

```sys
// error: Fib already has an outgoing edge
proc Fib(n: int): int {
	Fib switch {
		(this.n < 2) -> id(this.n),
		else -> Fib(n = this.n - 1)
	};
	Fib -> id(this.n);
}
```

A back edge can go to any node, not just the first (`-> F(..)` once `F` has
run), and that also makes a loop.

## Switches

The source's output is matched against the arms in order. They're all
patterns or all conditions; `else` comes last.

```sys
type Expr = enum { Lit(int), Neg(Expr), Add({ l: Expr, r: Expr }), Nil };

proc Name(e: Expr): string {
	Name -> id(this.e) as E;
	E switch {
		Lit(n) -> switch {
			(n == 0) -> id("zero"),
			else -> id("literal")
		},
		Neg(Lit(_)) -> id("negative"),
		Neg(_) | Nil() -> id("other"),
		Add({ l = Lit(_), r = _ }) -> id("sum from a literal"),
		Add(_) -> id("sum")
	};
}
```

- **Patterns** look like the values: `Tag(p)`, `Tag()` with no payload, `{ f =
  p, g = _ }` with every field, `_`, a name to bind, `p | q` (which can't
  bind). They must cover everything, or have an `else`.
- **Conditions** are `(expr)`, with the parentheses, and need an `else`.
- A switch matches a node's whole output. To match on a part, name it first
  (`P -> id(this.e) as E`), or match the struct: `{ e = Lit(n) } -> ..`.
- A condition under a pattern goes in a nested `switch`, which sees the
  pattern's names. Nothing falls through to the outer arms.
- An arm leads to one call, `id(..)` or a nested `switch`. Not to a `spawn` or
  a `for each`: lead to a node, and put that on the node's edge.

```sys
// error: A is a variant of E; write A() to match it
type E = enum { A, B(int) };
proc P(e: E): int {
	P -> id(this.e) as V;
	V switch { A -> id(1), B(n) -> id(n) };
}
```

```sys
// error: switch on V doesn't cover B(_); add an arm for it, or an else
type E = enum { A, B(int) };
proc P(e: E): int {
	P -> id(this.e) as V;
	V switch { A() -> id(1) };
}
```

```sys
// error: else is never taken: the arms above cover every case
type E = enum { A, B(int) };
proc P(e: E): int {
	P -> id(this.e) as V;
	V switch { A() -> id(1), B(n) -> id(n), else -> id(0) };
}
```

```sys
// error: this switch on P needs an else arm, taken when no condition holds
proc P(n: int): int {
	P switch { (this.n > 0) -> id(1) };
}
```

```sys
// error: this switch matches patterns (like A()), so its arms can't be conditions
type E = enum { A, B(int) };
proc P(e: E): int {
	P -> id(this.e) as V;
	V switch { A() -> id(1), (P.e == P.e) -> id(2), else -> id(3) };
}
```

A name bound by a pattern can't be a node's: `binding n hides a node or this;
pick another name`.

## For each

```sys
proc SumSquares(xs: []int, k: int): int {
	func Square(n: int, k: int): int;
	func Sum(xs: []int): int;
	SumSquares for each (this.xs) -> Square(n = this, k = SumSquares.k);
	Square collect each (Square) -> Sum(xs = this);
}
```

- `A for each (array) -> B(..)`: what follows runs once per element, `this`
  being the element.
- `B collect each (B) -> C(..)`: ends the region. `this` is the array of B's
  outputs, one per element, in order.
- Inside, nodes that ran before the `for each` can be read. From outside,
  nothing inside can, only what was collected.
- Every path in the region must reach its one `collect each`. Branches
  inside it merge first (`id(..) as D`, then `D collect each (D) -> ..`).
- An iteration can't see another's result. To carry something from one to the
  next, loop (see [idioms.md](idioms.md#loops)).

```sys
// error: path through P.F ends inside a for each region without a collect
proc P(xs: []int): int {
	func F(n: int): int;
	P for each (this.xs) -> F(n = this);
}
```

```sys
// error: P.F runs inside a for each region, so its output is not visible here
proc P(xs: []int): int {
	func F(n: int): int;
	func Sum(xs: []int): int;
	P for each (this.xs) -> F(n = this);
	F collect each (F) -> Sum(xs = this);
	Sum -> id(F);
}
```

## Spawns

```sys
proc Both(a: string, b: string): string {
	func Fetch(url: string): string;
	func Log(line: string);
	Both -> spawn { Fetch(url = this.a), Fetch(url = this.b) as Second, detach Log(line = "go") } join id(this.Fetch + this.Second);
}
```

- The branches run at the same time. Each is one call, and can't have an edge
  of its own: for several steps, make them a proc and call that.
- The join runs once they're done, with `this` their outputs by node name.
  Only the join can read them. If one fails, the proc fails.
- Two branches of one func need `as`: `P.F runs twice in this spawn; name one
  with `as``.
- A `detach`ed branch isn't waited for, has no output, and its failure is only
  logged.

```sys
// error: P.F runs in a spawn, so it can't have an edge of its own
proc P(n: int): int {
	func F(n: int): int;
	func J(a: int): int;
	P -> spawn { F(n = 1) } join J(a = this.F);
	F -> J(a = 1);
}
```

## Types

`int`, `float`, `bool`, `string`, `void`; `[]T`; `map[K]V` with K `int` or
`string`; structs `{ a: int, b: []string }`; enums `enum { None, Some(int) }`.

```sys
type Res<T> = enum { Ok(T), Err(string) };
type Tree = { value: int, kids: []Tree };

proc First(t: Tree): Res<int> {
	First switch {
		(this.t.kids.len == 0) -> id(Err("no kids")),
		else -> id(Ok(this.t.kids[0].value))
	};
}
```

- `type N = ..;` names a type, which may contain itself. Types are
  structural: a typedef and its definition written out are the same type.
- There's no null and no optional field: use an enum such as `enum { None,
  Some(T) }`. A variant's payload is one value: use a struct for more.
- Typedefs can be generic; funcs and procs can't. A type argument can't be a
  struct or enum written out:

```sys
// error: a type argument can't be a struct or enum written out: name it with a typedef
type Res<T> = enum { Ok(T), Err(string) };
proc P(n: int): Res<{ a: int }> {
	P -> id(Ok({ a = this.n }));
}
```

- In `type A = R<B> = ..` positions, write `> =`, not `>=`.

## Values

In arguments, conditions and `id(..)`:

```sys
type S = { n: int, name: string, tags: []string, seen: map[string]int };

proc P(s: S, k: string): S {
	func Long(s: string): bool;
	P switch {
		(!(this.k in this.s.seen) && Long(s = this.k)) -> id({ ..this.s, n = this.s.n + 1, seen = this.s.seen + [this.k: 1] }),
		(this.s.tags.len > 0 && this.s.tags[0] == this.k) -> id({ n = 0, name = "none", tags = [], seen = [:] }),
		else -> id({ ..this.s, seen = this.s.seen - [this.k], tags = this.s.tags + ["x"] })
	};
}
```

- Struct literals give every field. `{ ..base, f = v }` is `base` with `f`
  changed; `base` is a node, `this`, a binding, or a field of one, not a call.
- `+ - * / %`, `== != < <= > >=`, `&& || !`. Both sides have the same type:
  there's no conversion, not even from int to string. Use a func. (An int
  literal, `2`, does pass as a float.)
- `==` is for primitives. Test an array with `.len`, an enum with a switch.
- `s + t` joins strings and arrays. `m + n` merges maps (n wins), `m - keys`
  removes. `k in m` tests a key. `.len`, and a map's `.keys` and `.values`.
- `xs[i]` and `m[k]` **fail the proc** if there's no such element. Test first.
- Funcs, also interfaces', can be called in expressions: `(Long(s = this))`.
  Procs can't: make an edge.

```sys
// error: + needs two operands of the same type (int, float, string), found string and int
proc P(n: int): string {
	P -> id("n = " + this.n);
}
```

```sys
// error: == doesn't apply to arrays
proc P(xs: []int): bool {
	P -> id(this.xs == []);
}
```

```sys
// error: struct literal is missing field b of S
type S = { a: int, b: string };
proc P(n: int): S {
	P -> id({ a = this.n });
}
```

```sys
// error: Q is not a func; only funcs can be called in expressions
proc Q(n: int): int {
	Q -> id(this.n + 1);
}
proc P(n: int): int {
	P -> id(Q(n = this.n));
}
```

```sys
// error: unknown node None
type Maybe = enum { None, Some(int) };
proc P(n: int): Maybe {
	P -> id(None);
}
```

## Punctuation

Every edge and declaration ends with `;`, also a `switch { .. };`. A switch's
arms are separated by commas; a trailing one is fine.

```sys
// error: expected ; after the edge, found 'F'
proc P(n: int): int {
	func F(n: int): int;
	P switch { (this.n > 0) -> F(n = 1), else -> id(2) }
	F -> id(3);
}
```

Keywords: `interface func proc type enum map switch for each collect as else
in id true false`, and `spawn join detach` after `->`.
