# Idioms

How good vandorf is written. The aim is a graph whose diagram explains the
program: a node per step, a branch where something is decided, and nothing
important hidden inside a func.

## Loops

A loop is a back edge that carries its state in the proc's parameters. Take
one struct, `s`, holding the input, an index and what's been gathered so far;
switch on whether it's finished; go back with a struct update that says only
what changed.

```sys
type Item = { name: string, price: int };

// The total price of the items that aren't free, and their names.
proc Total(s: { items: []Item, i: int, sum: int, names: []string }): { sum: int, names: []string } {
	Total switch {
		(this.s.i == this.s.items.len) -> id({ sum = this.s.sum, names = this.s.names }),
		(this.s.items[this.s.i].price == 0) -> Total(s = { ..this.s, i = this.s.i + 1 }),
		else -> Total(s = { ..this.s, i = this.s.i + 1, sum = this.s.sum + this.s.items[this.s.i].price, names = this.s.names + [this.s.items[this.s.i].name] })
	};
}

// Callers start it with empty state.
proc Bill(items: []Item): int {
	Bill -> Total(s = { items = this.items, i = 0, sum = 0, names = [] });
	Total -> id(this.sum);
}
```

- The finished case is the first arm, before anything indexes the array.
- After a call in the loop's body, `this` is the call's result: read the
  state by the proc's name, `{ ..Total.s, i = Total.s.i + 1 }`.
- Use `for each` instead when the elements don't depend on each other: it's
  shorter, and its diagram says so.
- A fixed chain of steps isn't a loop. Write its nodes out.

## End with id

End a proc with `id(value)`, not with a func whose only job is to return its
argument. Struct literals, enum variants and arithmetic go right in it.

## I/O at the edges, everything else pure

A func's result depends only on its arguments. Reading files, the clock, the
network, a random number, a global: those are an interface's funcs. Then procs
can be tested with values, and a reader sees where the program touches the
world: those nodes are marked in the diagram.

```sys
interface Files {
	// The text of the file at path.
	func Read(path: string): string = "../rs/src/io.rs:read";
	func Write(path: string, text: string) = "../rs/src/io.rs:write";
}

proc Upcase(path: string): void {
	func Upper(text: string): string = "../rs/src/text.rs:upper";
	Upcase -> Files.Read(path = this.path);
	Files.Read -> Upper(text = this);
	Upper -> Files.Write(path = Upcase.path, text = this);
}
```

A func that both decides and does I/O (`FetchOrCreate`) hides an edge. Split
it into what it reads, a switch, and what it writes.

## Failures

A func that returns an error fails the proc, and every proc that called it.
Nothing in the graph can catch that, so keep it for what no one can handle.
When the caller can do something about it, return it as a value and switch:

```sys
type Res<T> = enum { Ok(T), Err(string) };

interface Files {
	func Read(path: string): Res<string>;
}

proc Load(path: string, fallback: string): string {
	Load -> Files.Read(path = this.path);
	Files.Read switch {
		Ok(text) -> id(text),
		Err(_) -> id(Load.fallback)
	};
}
```

## Func or proc

Make it a **proc** when it has a decision, a loop, or steps someone would want
to see. Make it a **func** when it's one computation on values: parsing a
number, formatting text, sorting. A func over about forty lines with several
branches usually wants to be a proc with smaller funcs.

Some things only a func can do: characters of a string, math beyond `+ - * /
%`, conversions between types, sorting. Keep those funcs small and general.

## When to split a proc

- Its diagram doesn't fit a screen, about fifteen nodes.
- Part of it is a loop: a loop gets a proc of its own, unless the proc is
  only that loop. A second loop in one proc means a second proc.
- Several branches do the same steps after they meet, or two procs do.
- One part needs its own name to be explained.

Pass a sub-proc what it needs, not the whole state. Name procs and funcs for
what they give or do (`TotalPrice`, `ReadConfig`), and give each proc a doc
comment that says what it's for.

## Naming a value

`id(..) as Name` names a value used in several places, or one to switch on:

```sys
proc Grade(points: int, of: int): string {
	Grade -> id(this.points * 100 / this.of) as Percent;
	Percent switch {
		(this >= 90) -> id("A"),
		(this >= 70) -> id("B"),
		else -> id("C")
	};
}
```

## Avoid

- One func that does the whole job, with a proc of one node around it.
- A flag parameter that a proc switches on first thing to do one of two
  unrelated things: that's two procs.
- Branches inside a func that the caller would care about: return an enum
  and switch on it.
- Reading `m[k]` or `xs[i]` without testing it first.
