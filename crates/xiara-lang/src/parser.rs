use std::collections::BTreeMap;
use std::fmt;

use crate::ast::{Color, NodeKind, PropValue, UiDocument, UiNode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug)]
enum Token {
    Quoted(String),
    Bare(String),
}

fn tokenize_line(line: &str, line_no: usize) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();

    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '#' {
            break;
        }
        if ch == '"' {
            chars.next();
            let mut s = String::new();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            '"' => s.push('"'),
                            '\\' => s.push('\\'),
                            other => s.push(other),
                        }
                    }
                } else if c == '"' {
                    closed = true;
                    break;
                } else {
                    s.push(c);
                }
            }
            if !closed {
                return Err(ParseError {
                    line: line_no,
                    message: "unterminated quoted string".to_string(),
                });
            }
            tokens.push(Token::Quoted(s));
        } else {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                if c == '"' {
                    // Support key="value with spaces"
                    chars.next();
                    while let Some(qc) = chars.next() {
                        if qc == '"' {
                            break;
                        }
                        if qc == '\\' {
                            if let Some(esc) = chars.next() {
                                s.push(esc);
                            }
                        } else {
                            s.push(qc);
                        }
                    }
                    break;
                }
                s.push(c);
                chars.next();
            }
            tokens.push(Token::Bare(s));
        }
    }

    Ok(tokens)
}

fn parse_value(raw: &str) -> PropValue {
    if raw == "true" {
        return PropValue::Bool(true);
    }
    if raw == "false" {
        return PropValue::Bool(false);
    }
    if raw.contains(',') && raw.starts_with('#') {
        let colors: Option<Vec<Color>> = raw.split(',').map(|p| Color::from_hex(p.trim())).collect();
        if let Some(list) = colors {
            if !list.is_empty() {
                return PropValue::Gradient(list);
            }
        }
    }
    if raw.starts_with('#') {
        if let Some(color) = Color::from_hex(raw) {
            return PropValue::Color(color);
        }
    }
    if let Ok(n) = raw.parse::<i32>() {
        return PropValue::Int(n);
    }
    PropValue::Text(raw.to_string())
}

fn parse_node(tokens: Vec<Token>, line_no: usize) -> Result<UiNode, ParseError> {
    let mut iter = tokens.into_iter();
    let keyword = match iter.next() {
        Some(Token::Bare(s)) => s,
        _ => {
            return Err(ParseError {
                line: line_no,
                message: "expected element keyword".to_string(),
            })
        }
    };

    let kind = NodeKind::from_keyword(&keyword).ok_or_else(|| ParseError {
        line: line_no,
        message: format!("unknown element keyword '{keyword}'"),
    })?;

    let mut label = None;
    let mut props = BTreeMap::new();
    let mut flags = Vec::new();

    for tok in iter {
        match tok {
            Token::Quoted(s) => {
                if label.is_none() {
                    label = Some(s);
                } else {
                    flags.push(s);
                }
            }
            Token::Bare(s) => {
                if let Some((k, v)) = s.split_once('=') {
                    if k.is_empty() {
                        return Err(ParseError {
                            line: line_no,
                            message: format!("empty property name in '{s}'"),
                        });
                    }
                    props.insert(k.to_string(), parse_value(v));
                } else {
                    flags.push(s);
                }
            }
        }
    }

    Ok(UiNode {
        kind,
        label,
        props,
        flags,
        children: Vec::new(),
    })
}

fn leading_indent(line: &str) -> usize {
    let mut count = 0;
    for ch in line.chars() {
        match ch {
            ' ' => count += 1,
            '\t' => count += 2,
            _ => break,
        }
    }
    count
}

fn attach_node(stack: &mut Vec<(usize, UiNode)>, indent: usize, node: UiNode) {
    while let Some((top_indent, _)) = stack.last() {
        if *top_indent >= indent {
            let (_, finished) = stack.pop().unwrap();
            if let Some((_, parent)) = stack.last_mut() {
                parent.children.push(finished);
            } else {
                // Reached root unexpectedly; shouldn't happen unless handled outside.
                stack.push((0, finished));
                break;
            }
        } else {
            break;
        }
    }
    stack.push((indent, node));
}

pub fn parse_str(input: &str) -> Result<UiDocument, ParseError> {
    let mut roots: Vec<UiNode> = Vec::new();
    let mut stack: Vec<(usize, UiNode)> = Vec::new();

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let indent = leading_indent(raw_line);
        let tokens = tokenize_line(trimmed, line_no)?;
        if tokens.is_empty() {
            continue;
        }
        let node = parse_node(tokens, line_no)?;

        if indent == 0 {
            while let Some((_, finished)) = stack.pop() {
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    roots.push(finished);
                }
            }
            stack.push((0, node));
        } else {
            if stack.is_empty() {
                return Err(ParseError {
                    line: line_no,
                    message: "indented element has no parent".to_string(),
                });
            }
            // Flush nested siblings whose indent >= current indent before pushing.
            while stack.len() > 1 && stack.last().map(|(i, _)| *i >= indent).unwrap_or(false) {
                let (_, finished) = stack.pop().unwrap();
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                }
            }
            if stack.last().map(|(i, _)| *i >= indent).unwrap_or(false) {
                let (_, finished) = stack.pop().unwrap();
                roots.push(finished);
                stack.push((indent, node));
            } else {
                attach_node(&mut stack, indent, node);
            }
        }
    }

    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    Ok(UiDocument {
        base_dir: None,
        nodes: roots,
    })
}
