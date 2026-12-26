//! Parser and AST for [`super::KeepaliveCondition`].

use std::{cmp::Ordering, fmt, time::Duration};

use super::RunOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    fn matches(self, ordering: Ordering) -> bool {
        match self {
            Self::Lt => ordering == Ordering::Less,
            Self::Le => ordering != Ordering::Greater,
            Self::Gt => ordering == Ordering::Greater,
            Self::Ge => ordering != Ordering::Less,
            Self::Eq => ordering == Ordering::Equal,
            Self::Ne => ordering != Ordering::Equal,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "=",
            Self::Ne => "!=",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Expr {
    Stdout,
    Stderr,
    Time { cmp: Cmp, duration: Duration },
    Exit { cmp: Cmp, code: i32 },
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

impl Expr {
    pub(super) fn evaluate(&self, outcome: &RunOutcome) -> bool {
        match self {
            Self::Stdout => outcome.stdout_nonempty,
            Self::Stderr => outcome.stderr_nonempty,
            Self::Time { cmp, duration } => cmp.matches(outcome.elapsed.cmp(duration)),
            Self::Exit { cmp, code } => cmp.matches(outcome.exit_code.cmp(code)),
            Self::Not(expr) => !expr.evaluate(outcome),
            Self::And(a, b) => a.evaluate(outcome) && b.evaluate(outcome),
            Self::Or(a, b) => a.evaluate(outcome) || b.evaluate(outcome),
        }
    }

    pub(super) fn needs_stdout(&self) -> bool {
        match self {
            Self::Stdout => true,
            Self::Stderr | Self::Time { .. } | Self::Exit { .. } => false,
            Self::Not(expr) => expr.needs_stdout(),
            Self::And(a, b) | Self::Or(a, b) => a.needs_stdout() || b.needs_stdout(),
        }
    }

    pub(super) fn needs_stderr(&self) -> bool {
        match self {
            Self::Stderr => true,
            Self::Stdout | Self::Time { .. } | Self::Exit { .. } => false,
            Self::Not(expr) => expr.needs_stderr(),
            Self::And(a, b) | Self::Or(a, b) => a.needs_stderr() || b.needs_stderr(),
        }
    }

    fn fmt_prec(&self, f: &mut fmt::Formatter<'_>, parent_prec: u8) -> fmt::Result {
        match self {
            Self::Stdout => write!(f, "stdout"),
            Self::Stderr => write!(f, "stderr"),
            Self::Time { cmp, duration } => {
                write!(f, "time {} {}ms", cmp.symbol(), duration.as_millis())
            }
            Self::Exit { cmp, code } => write!(f, "exit {} {code}", cmp.symbol()),
            Self::Not(inner) => {
                write!(f, "!")?;
                inner.fmt_prec(f, 3)
            }
            Self::And(a, b) => {
                if 2 < parent_prec {
                    write!(f, "(")?;
                }
                a.fmt_prec(f, 2)?;
                write!(f, " & ")?;
                b.fmt_prec(f, 2)?;
                if 2 < parent_prec {
                    write!(f, ")")?;
                }
                Ok(())
            }
            Self::Or(a, b) => {
                if 1 < parent_prec {
                    write!(f, "(")?;
                }
                a.fmt_prec(f, 1)?;
                write!(f, " | ")?;
                b.fmt_prec(f, 1)?;
                if 1 < parent_prec {
                    write!(f, ")")?;
                }
                Ok(())
            }
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_prec(f, 0)
    }
}

/// Parse an `auto_keepalive` expression; an empty string disables it.
pub(super) fn parse(raw: &str) -> Result<Option<Expr>, ConditionParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let tokens = lex(trimmed)?;
    let mut parser = Parser {
        tokens,
        index: 0,
        source: trimmed,
    };
    let expr = parser.parse_or()?;
    if let Some((_, pos)) = parser.peek() {
        return Err(ConditionParseError::at(
            trimmed,
            *pos,
            "unexpected trailing input",
        ));
    }
    Ok(Some(expr))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionParseError {
    message: String,
}

impl ConditionParseError {
    fn at(source: &str, pos: usize, message: impl Into<String>) -> Self {
        Self {
            message: format!(
                "invalid auto_keepalive condition at byte {pos} in `{source}`: {}",
                message.into()
            ),
        }
    }
}

impl fmt::Display for ConditionParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConditionParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    LParen,
    RParen,
    Not,
    And,
    Or,
    Cmp(Cmp),
    Number(i64),
    Ident(String),
}

fn lex(source: &str) -> Result<Vec<(Token, usize)>, ConditionParseError> {
    let mut tokens = Vec::new();
    let mut chars = source.char_indices().peekable();

    while let Some(&(start, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }

        let token = match ch {
            '(' => {
                chars.next();
                Token::LParen
            }
            ')' => {
                chars.next();
                Token::RParen
            }
            '&' => {
                chars.next();
                Token::And
            }
            '|' => {
                chars.next();
                Token::Or
            }
            '!' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, next)| next == '=') {
                    chars.next();
                    Token::Cmp(Cmp::Ne)
                } else {
                    Token::Not
                }
            }
            '=' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, next)| next == '=') {
                    chars.next();
                }
                Token::Cmp(Cmp::Eq)
            }
            '<' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, next)| next == '=') {
                    chars.next();
                    Token::Cmp(Cmp::Le)
                } else {
                    Token::Cmp(Cmp::Lt)
                }
            }
            '>' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, next)| next == '=') {
                    chars.next();
                    Token::Cmp(Cmp::Ge)
                } else {
                    Token::Cmp(Cmp::Gt)
                }
            }
            c if c.is_ascii_digit() => {
                let mut end = start;
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_ascii_digit() {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                let value = source[start..end]
                    .parse::<i64>()
                    .map_err(|_| ConditionParseError::at(source, start, "invalid integer"))?;
                Token::Number(value)
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut end = start;
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                Token::Ident(source[start..end].to_ascii_lowercase())
            }
            other => {
                return Err(ConditionParseError::at(
                    source,
                    start,
                    format!("unexpected character `{other}`"),
                ));
            }
        };
        tokens.push((token, start));
    }

    Ok(tokens)
}

struct Parser<'a> {
    tokens: Vec<(Token, usize)>,
    index: usize,
    source: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&(Token, usize)> {
        self.tokens.get(self.index)
    }

    fn next(&mut self) -> Option<(Token, usize)> {
        let token = self.tokens.get(self.index).cloned();
        if token.is_some() {
            self.index += 1;
        }
        token
    }

    fn parse_or(&mut self) -> Result<Expr, ConditionParseError> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some((Token::Or, _))) {
            self.next();
            let right = self.parse_and()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ConditionParseError> {
        let mut left = self.parse_unary()?;
        while matches!(self.peek(), Some((Token::And, _))) {
            self.next();
            let right = self.parse_unary()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ConditionParseError> {
        match self.next() {
            Some((Token::Not, _)) => {
                let inner = self.parse_unary()?;
                Ok(Expr::Not(Box::new(inner)))
            }
            Some((Token::LParen, _)) => {
                let inner = self.parse_or()?;
                match self.next() {
                    Some((Token::RParen, _)) => Ok(inner),
                    Some((_, pos)) => {
                        Err(ConditionParseError::at(self.source, pos, "expected `)`"))
                    }
                    None => Err(ConditionParseError::at(
                        self.source,
                        self.source.len(),
                        "expected `)`",
                    )),
                }
            }
            Some((token @ Token::Ident(_), pos)) => self.parse_predicate(token, pos),
            Some((_, pos)) => Err(ConditionParseError::at(
                self.source,
                pos,
                "expected a condition",
            )),
            None => Err(ConditionParseError::at(
                self.source,
                self.source.len(),
                "expected a condition",
            )),
        }
    }

    fn parse_predicate(&mut self, token: Token, pos: usize) -> Result<Expr, ConditionParseError> {
        let Token::Ident(name) = token else {
            unreachable!()
        };
        match name.as_str() {
            "stdout" => Ok(Expr::Stdout),
            "stderr" => Ok(Expr::Stderr),
            "time" | "elapsed" => {
                let cmp = self.parse_cmp()?;
                let (number, number_pos) = self.parse_number()?;
                let unit = match self.next() {
                    Some((Token::Ident(unit), _)) => unit,
                    Some((_, unit_pos)) => {
                        return Err(ConditionParseError::at(
                            self.source,
                            unit_pos,
                            "expected a duration unit (`ms` or `s`)",
                        ));
                    }
                    None => {
                        return Err(ConditionParseError::at(
                            self.source,
                            self.source.len(),
                            "expected a duration unit (`ms` or `s`)",
                        ));
                    }
                };
                let millis = match unit.as_str() {
                    "ms" => number,
                    "s" => number.checked_mul(1000).ok_or_else(|| {
                        ConditionParseError::at(self.source, number_pos, "duration overflow")
                    })?,
                    other => {
                        return Err(ConditionParseError::at(
                            self.source,
                            number_pos,
                            format!("unknown duration unit `{other}`"),
                        ));
                    }
                };
                let millis = u64::try_from(millis).map_err(|_| {
                    ConditionParseError::at(
                        self.source,
                        number_pos,
                        "duration must be non-negative",
                    )
                })?;
                Ok(Expr::Time {
                    cmp,
                    duration: Duration::from_millis(millis),
                })
            }
            "exit" => {
                let cmp = self.parse_cmp()?;
                let (code, code_pos) = self.parse_number()?;
                let code = i32::try_from(code).map_err(|_| {
                    ConditionParseError::at(self.source, code_pos, "exit code out of range")
                })?;
                Ok(Expr::Exit { cmp, code })
            }
            other => Err(ConditionParseError::at(
                self.source,
                pos,
                format!("unknown condition `{other}`"),
            )),
        }
    }

    fn parse_cmp(&mut self) -> Result<Cmp, ConditionParseError> {
        match self.next() {
            Some((Token::Cmp(cmp), _)) => Ok(cmp),
            Some((_, pos)) => Err(ConditionParseError::at(
                self.source,
                pos,
                "expected a comparison operator",
            )),
            None => Err(ConditionParseError::at(
                self.source,
                self.source.len(),
                "expected a comparison operator",
            )),
        }
    }

    fn parse_number(&mut self) -> Result<(i64, usize), ConditionParseError> {
        match self.next() {
            Some((Token::Number(number), pos)) => Ok((number, pos)),
            Some((_, pos)) => Err(ConditionParseError::at(
                self.source,
                pos,
                "expected a number",
            )),
            None => Err(ConditionParseError::at(
                self.source,
                self.source.len(),
                "expected a number",
            )),
        }
    }
}
