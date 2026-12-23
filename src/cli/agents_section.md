<!-- vandorf:begin (from vcc init; vcc init --refresh rewrites this section, so write outside it) -->
## vandorf

This project's control flow is written in vandorf, in the `.sys` files under
the `sources` in `vandorf.toml`.

- **Read `.claude/skills/vandorf/SKILL.md` before writing any `.sys`.** The
  other `.claude/skills/vandorf-*` are for one task each: adding a proc,
  turning a function into one, adding an HTTP route, fixing check errors,
  adding a backend.
- **Write the `.sys` first**, and run `vcc check` until it's clean. Then `vcc
  build` prints the signature of each function still to implement.
- `vcc graph <Proc>` prints a proc's nodes and edges: check it's what you
  meant. `vcc test` builds everything and runs the tests.
- Never edit generated code; change the `.sys` and build.
<!-- vandorf:end -->
