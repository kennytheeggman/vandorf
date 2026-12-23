use crate::app::types::*;

pub fn evaluate(text: Str) -> Result<Answer, String> {
    let mut stack: Vec<i64> = vec![];
    for token in text.split_whitespace() {
        if let Ok(n) = token.parse::<i64>() {
            stack.push(n);
            continue;
        }
        if !["+", "-", "*", "/"].contains(&token) {
            return Ok(Answer::Wrong(format!("unknown token {token}").into()));
        }
        if stack.len() < 2 {
            return Ok(Answer::Wrong(format!("{token} needs two numbers").into()));
        }
        let b = stack.pop().unwrap();
        let a = stack.pop().unwrap();
        if token == "/" && b == 0 {
            return Ok(Answer::Wrong("division by zero".into()));
        }
        stack.push(match token {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            _ => a / b,
        });
    }
    match stack.len() {
        0 => Ok(Answer::Wrong("nothing to work out".into())),
        1 => Ok(Answer::Value(stack[0])),
        n => Ok(Answer::Wrong(format!("{n} numbers left over").into())),
    }
}
