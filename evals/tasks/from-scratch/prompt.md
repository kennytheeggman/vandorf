Write a command line tool in this project, in vandorf, with a Rust backend (the
crate in `rs/`). It's called `tally`, its entry proc is `Main`, and it takes one
argument, the path of a text file.

It prints one line: how many times each word occurs, most frequent first, words
with equal counts in alphabetical order, as `the=3 cat=2 sat=1`. Words are
separated by whitespace and compared in lower case. For an empty file it prints
`empty`. For a file that doesn't exist it prints `no such file` and still exits
0.

`rs/target/debug/tally <path>` must work after `vcc build`.
