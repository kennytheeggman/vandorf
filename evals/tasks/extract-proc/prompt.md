`Calc` is a calculator for sums like `3 4 + 2 *`, but all of it is hidden in one
Rust function, `evaluate`. Turn that function into procs, so the loop over the
tokens and the decisions about each are in the graph, and what's left in Rust is
small functions of one computation each. `Calc` keeps its name, parameters and
result, and gives exactly the results it does now, the errors' text included.
Remove `evaluate`.
