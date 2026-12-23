<!-- vandorf:begin (from vcc init; vcc init --refresh rewrites this section, so write outside it) -->
## vandorf

This project's control flow is written in vandorf, in the `.sys` files under
the `sources` in `vandorf.toml`.

- **Run `vcc help language` before writing any `.sys`**: it's the guide to the
  language, its idioms and the project's files.
- **Write the `.sys` first**, and run `vcc check` until it's clean. Then `vcc
  build` prints the signature of each function still to implement.
- `vcc graph <Proc>` prints a proc's nodes and edges: check it's what you
  meant. `vcc test` builds everything and runs the tests.
- Never edit generated code; change the `.sys` and build.
<!-- vandorf:end -->
