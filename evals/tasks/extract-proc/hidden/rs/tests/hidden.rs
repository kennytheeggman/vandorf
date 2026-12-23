use calc::app::{run_calc, types::*};

#[test]
fn calculates_as_before() {
    let of = |text: &str| match run_calc(text.into()).unwrap() {
        Answer::Value(n) => n.to_string(),
        Answer::Wrong(e) => e.to_string(),
    };
    for (text, want) in [
        ("3 4 + 2 *", "14"),
        ("7", "7"),
        ("10 4 -", "6"),
        ("-7 2 /", "-3"),
        ("1 0 /", "division by zero"),
        ("0 1 /", "0"),
        ("1 +", "+ needs two numbers"),
        ("1 2 ^", "unknown token ^"),
        ("^", "unknown token ^"),
        ("", "nothing to work out"),
        ("1 2 3", "3 numbers left over"),
        ("5 1 2 + 4 * + 3 -", "14"),
    ] {
        assert_eq!(of(text), want, "{text:?}");
    }
}
