// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Native EXEC-GATE assembler for the ATC-95 migration.
//! Replaces the former Python `exec_chain/assemble.py` production path.
//! Deterministic, dependency-free implementation of the normative subset:
//! let, return, u64 literals/parameters, + - * / and parentheses.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Fail-closed limits for local source/vector parsing and generated textual ops.
const MAX_SOURCE_BYTES: usize = 1_048_576;
const MAX_VECTOR_BYTES: usize = 1_048_576;
const MAX_EXPRESSION_TOKENS: usize = 65_536;
const MAX_GENERATED_OPS: usize = 65_536;

#[derive(Debug, Clone)]
struct Parser {
    tokens: Vec<String>,
    pos: usize,
    env: HashMap<String, Vec<String>>,
}

impl Parser {
    fn new(tokens: Vec<String>, env: HashMap<String, Vec<String>>) -> Self {
        Self {
            tokens,
            pos: 0,
            env,
        }
    }
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.pos).map(String::as_str)
    }
    fn take(&mut self) -> Result<String, String> {
        match self.tokens.get(self.pos) {
            Some(v) => {
                self.pos += 1;
                Ok(v.clone())
            }
            None => Err("unexpected end of expression".to_string()),
        }
    }
    fn expr(&mut self) -> Result<Vec<String>, String> {
        let mut ops = self.term()?;
        loop {
            let op = match self.peek() {
                Some("+") => "+",
                Some("-") => "-",
                _ => break,
            };
            self.pos += 1;
            ops.extend(self.term()?);
            ops.push(if op == "+" { "Add" } else { "Sub" }.to_string());
        }
        Ok(ops)
    }
    fn term(&mut self) -> Result<Vec<String>, String> {
        let mut ops = self.factor()?;
        loop {
            let op = match self.peek() {
                Some("*") => "*",
                Some("/") => "/",
                _ => break,
            };
            self.pos += 1;
            ops.extend(self.factor()?);
            ops.push(if op == "*" { "Mul" } else { "Div" }.to_string());
        }
        Ok(ops)
    }
    fn factor(&mut self) -> Result<Vec<String>, String> {
        let tok = self.take()?;
        if tok == "(" {
            let ops = self.expr()?;
            if self.take()? != ")" {
                return Err("unbalanced parenthesis".to_string());
            }
            Ok(ops)
        } else if !tok.is_empty() && tok.bytes().all(|b| b.is_ascii_digit()) {
            let value = tok
                .parse::<u64>()
                .map_err(|_| format!("invalid u64 literal: {tok}"))?;
            Ok(vec![format!("Push {value}")])
        } else if let Some(ops) = self.env.get(&tok) {
            Ok(ops.clone())
        } else {
            Err(format!("unknown identifier in expression: {tok}"))
        }
    }
}

fn tokenize(source: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
            if out.len() > MAX_EXPRESSION_TOKENS {
                return Err("expression token limit exceeded".to_string());
            }
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
            if out.len() > MAX_EXPRESSION_TOKENS {
                return Err("expression token limit exceeded".to_string());
            }
            continue;
        }
        if matches!(c, '+' | '-' | '*' | '/' | '(' | ')') {
            out.push(c.to_string());
            i += 1;
            if out.len() > MAX_EXPRESSION_TOKENS {
                return Err("expression token limit exceeded".to_string());
            }
            continue;
        }
        return Err(format!("invalid character in expression: {c}"));
    }
    Ok(out)
}

fn find_function(source: &str) -> Result<(Vec<String>, String), String> {
    let fn_pos = source
        .find("fn ")
        .ok_or_else(|| "no function definition found".to_string())?;
    let after_name = &source[fn_pos + 3..];
    let open = after_name
        .find('(')
        .ok_or_else(|| "function parameter list missing".to_string())?;
    let params_start = fn_pos + 3 + open + 1;
    let params_end = source[params_start..]
        .find(')')
        .map(|p| params_start + p)
        .ok_or_else(|| "function parameter list is unclosed".to_string())?;
    let params = source[params_start..params_end]
        .split(',')
        .filter_map(|p| p.trim().split(':').next())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    let body_open = source[params_end..]
        .find('{')
        .map(|p| params_end + p)
        .ok_or_else(|| "function body missing".to_string())?;
    let body_end = source[body_open + 1..]
        .find('}')
        .map(|p| body_open + 1 + p)
        .ok_or_else(|| "function body is unclosed".to_string())?;
    Ok((params, source[body_open + 1..body_end].to_string()))
}

fn json_u64_for_key(json: &str, key: &str) -> Result<u64, String> {
    let needle = format!("\"{key}\"");
    let start = json
        .find(&needle)
        .ok_or_else(|| format!("vector missing key: {key}"))?
        + needle.len();
    let tail = &json[start..];
    let colon = tail
        .find(':')
        .ok_or_else(|| format!("vector key has no value: {key}"))?
        + 1;
    let value = tail[colon..].trim_start();
    let end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    if end == 0 {
        return Err(format!("vector value for {key} is not an unsigned integer"));
    }
    value[..end]
        .parse::<u64>()
        .map_err(|_| format!("vector value for {key} is not u64"))
}

fn simulate(ops: &[String], expected: u64) -> Result<(), String> {
    let mut stack: Vec<u64> = Vec::new();
    for op in ops {
        if op == "Halt" {
            break;
        }
        if let Some(raw) = op.strip_prefix("Push ") {
            let value = raw
                .parse::<u64>()
                .map_err(|_| format!("invalid Push operand: {raw}"))?;
            stack.push(value);
            continue;
        }
        let b = stack
            .pop()
            .ok_or_else(|| format!("stack underflow at {op}"))?;
        let a = stack
            .pop()
            .ok_or_else(|| format!("stack underflow at {op}"))?;
        let value = match op.as_str() {
            "Add" => a
                .checked_add(b)
                .ok_or_else(|| "ArithmeticOverflow in native assembler simulation".to_string())?,
            "Sub" => a
                .checked_sub(b)
                .ok_or_else(|| "ArithmeticOverflow in native assembler simulation".to_string())?,
            "Mul" => a
                .checked_mul(b)
                .ok_or_else(|| "ArithmeticOverflow in native assembler simulation".to_string())?,
            "Div" => {
                if b == 0 {
                    return Err("DivisionByZero in native assembler simulation".to_string());
                }
                a / b
            }
            _ => return Err(format!("unsupported op in native assembler: {op}")),
        };
        stack.push(value);
    }
    let result = stack.last().copied().unwrap_or(0);
    if result != expected {
        return Err(format!(
            "native assembly simulation {result} != expected {expected}"
        ));
    }
    Ok(())
}

pub fn assemble(contract: &Path, vector: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let source = fs::read_to_string(contract).map_err(|e| format!("cannot read contract: {e}"))?;
    let vector_json = fs::read_to_string(vector).map_err(|e| format!("cannot read vector: {e}"))?;
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "contract exceeds maximum source size of {} bytes",
            MAX_SOURCE_BYTES
        ));
    }
    if vector_json.len() > MAX_VECTOR_BYTES {
        return Err(format!(
            "vector exceeds maximum size of {} bytes",
            MAX_VECTOR_BYTES
        ));
    }
    let (params, body) = find_function(&source)?;
    let expected = json_u64_for_key(&vector_json, "expected")?;
    let mut env = HashMap::new();
    for param in params {
        let value = json_u64_for_key(&vector_json, &param)?;
        env.insert(param, vec![format!("Push {value}")]);
    }

    let mut final_ops: Option<Vec<String>> = None;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("let ") {
            let eq = rest
                .find('=')
                .ok_or_else(|| format!("invalid let statement: {line}"))?;
            let name = rest[..eq].trim();
            let expr = rest[eq + 1..].trim();
            let mut parser = Parser::new(tokenize(expr)?, env.clone());
            let ops = parser.expr()?;
            if parser.peek().is_some() {
                return Err(format!("unconsumed expression tokens in: {line}"));
            }
            env.insert(name.to_string(), ops);
        } else if let Some(expr) = line.strip_prefix("return ") {
            let mut parser = Parser::new(tokenize(expr.trim())?, env.clone());
            let ops = parser.expr()?;
            if parser.peek().is_some() {
                return Err(format!("unconsumed return expression tokens in: {line}"));
            }
            final_ops = Some(ops);
        }
    }
    let mut ops = final_ops.ok_or_else(|| "no return statement in EXEC-GATE subset".to_string())?;
    ops.push("Halt".to_string());
    if ops.len() > MAX_GENERATED_OPS {
        return Err(format!(
            "generated program exceeds {} operations",
            MAX_GENERATED_OPS
        ));
    }
    simulate(&ops, expected)?;

    fs::create_dir_all(out_dir).map_err(|e| format!("cannot create output directory: {e}"))?;
    let stem = contract
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "invalid contract filename".to_string())?;
    let out = out_dir.join(format!("{stem}.ops"));
    let mut text = format!(
        "# contract: {stem}
# expected: {expected}
"
    );
    for op in &ops {
        text.push_str(op);
        text.push('\n');
    }
    fs::write(&out, text).map_err(|e| format!("cannot write ops output: {e}"))?;
    Ok(out)
}


#[cfg(test)]
mod tests {
    use super::simulate;

    #[test]
    fn arithmetic_overflow_matches_vm_semantics() {
        assert!(simulate(
            &[
                "Push 18446744073709551615".into(),
                "Push 1".into(),
                "Add".into()
            ],
            0
        )
        .is_err());
        assert!(simulate(&["Push 0".into(), "Push 1".into(), "Sub".into()], 0).is_err());
        assert!(simulate(
            &[
                "Push 18446744073709551615".into(),
                "Push 2".into(),
                "Mul".into()
            ],
            0
        )
        .is_err());
    }
}
