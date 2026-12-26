use std::io::Write;

/// Where control returns after the command finishes, which decides the pause
/// prompt wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterRun {
    /// The process exits once the user presses Enter.
    Complete,
    /// Control returns to the picker once the user presses Enter.
    Return,
}

impl AfterRun {
    fn message(self) -> &'static str {
        match self {
            AfterRun::Complete => "Press Enter to Complete",
            AfterRun::Return => "Press Enter to Return",
        }
    }
}

/// Prompt the user to press Enter before continuing.
pub fn prompt_enter(after: AfterRun) {
    use ratatui::crossterm::style::Stylize;

    eprint!("\n{}", after.message().bold().underlined());
    let _ = std::io::stderr().flush();
    let mut input = String::new();
    let _ = std::io::stdin().read_line(&mut input);
}
