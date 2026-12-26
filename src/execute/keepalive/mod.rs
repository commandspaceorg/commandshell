//! Conditions that automatically trigger the keep-alive pause after a command
//! completes (`[execute] auto_keepalive`).

mod condition;

use std::{fmt, str::FromStr, time::Duration};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use condition::ConditionParseError;
use condition::Expr;

/// The outcome of a foreground command, used to evaluate [`KeepaliveCondition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOutcome {
    pub exit_code: i32,
    pub elapsed: Duration,
    pub stdout_nonempty: bool,
    pub stderr_nonempty: bool,
}

/// `[execute] auto_keepalive` expression.
///
/// An empty expression disables automatic keep-alive. The code default is
/// empty; the bundled config sets `time < 666ms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepaliveCondition(Option<Expr>);

impl KeepaliveCondition {
    pub const DEFAULT_EXPR: &str = "";

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub fn evaluate(&self, outcome: &RunOutcome) -> bool {
        self.0.as_ref().is_some_and(|expr| expr.evaluate(outcome))
    }

    pub fn needs_stdout(&self) -> bool {
        self.0.as_ref().is_some_and(Expr::needs_stdout)
    }

    pub fn needs_stderr(&self) -> bool {
        self.0.as_ref().is_some_and(Expr::needs_stderr)
    }
}

impl Default for KeepaliveCondition {
    fn default() -> Self {
        Self::DEFAULT_EXPR
            .parse()
            .expect("built-in auto_keepalive expression must parse")
    }
}

impl fmt::Display for KeepaliveCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(expr) => write!(f, "{expr}"),
            None => Ok(()),
        }
    }
}

impl Serialize for KeepaliveCondition {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for KeepaliveCondition {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

impl FromStr for KeepaliveCondition {
    type Err = ConditionParseError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Ok(Self(condition::parse(raw)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(
        exit_code: i32,
        elapsed_ms: u64,
        stdout_nonempty: bool,
        stderr_nonempty: bool,
    ) -> RunOutcome {
        RunOutcome {
            exit_code,
            elapsed: Duration::from_millis(elapsed_ms),
            stdout_nonempty,
            stderr_nonempty,
        }
    }

    fn parse(expr: &str) -> KeepaliveCondition {
        expr.parse().unwrap()
    }

    #[test]
    fn default_disables_auto_keepalive() {
        let cond = KeepaliveCondition::default();
        assert!(!cond.enabled());
        assert!(!cond.evaluate(&outcome(1, 250, false, false)));
    }

    #[test]
    fn parses_precedence_negation_and_parentheses() {
        let out = outcome(0, 50, true, false);
        let expr = parse("stdout & !stderr | exit = 1");
        assert!(expr.evaluate(&out));

        let grouped = parse("stdout & !(stderr | exit = 1)");
        assert!(grouped.evaluate(&out));
        assert!(!parse("stdout & !(stderr | exit = 0)").evaluate(&out));

        let cond = parse("time <= 1s & exit != 0");
        assert!(cond.evaluate(&outcome(2, 1000, false, false)));
        assert!(!cond.evaluate(&outcome(2, 1001, false, false)));
        assert!(!cond.evaluate(&outcome(0, 1, false, false)));
    }

    #[test]
    fn reports_stream_capture_requirements_through_negation() {
        assert!(parse("stdout").needs_stdout());
        assert!(parse("!stdout").needs_stdout());
        assert!(parse("!stderr & time < 500ms").needs_stderr());
        assert!(parse("(stdout | exit = 1)").needs_stdout());
        assert!(!parse("time < 1000ms & exit = 1").needs_stderr());
        assert!(!parse("").enabled());
    }

    #[test]
    fn round_trips_and_rejects_invalid_expressions() {
        let cond = parse("time < 1000ms & exit != 0 & stderr");
        let text = cond.to_string();
        assert_eq!(parse(&text), cond);

        for bad in [
            "time < 1000",
            "time < 1000ns",
            "exit =",
            "unknown",
            "stdout &",
            "(stdout",
            "stdout)",
        ] {
            assert!(bad.parse::<KeepaliveCondition>().is_err(), "{bad}");
        }
    }
}
