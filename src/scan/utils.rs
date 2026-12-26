use std::{
    fs,
    io::{self, BufRead},
    path::Path,
};

use crate::cli::config::AUTO_TEMPLATE_SHEBANG_SUFFIXES;
use cba::{bait::ResultExt, bath::collapse_tilde, bog::BogOkExt, dbog, unwrap};

// todo: this should depend on cfg.strip_hash
/// Files with the [appropriate shebang](`AUTO_TEMPLATE_SHEBANG_SUFFIXES`) are candidates for templating
pub fn check_should_rewrite(path: &Path) -> bool {
    let err_prefix = format!("Failed to read {path:?} for templating");

    let file = unwrap!(fs::File::open(path).prefix(&err_prefix)._ebog());
    let mut reader = io::BufReader::new(file);
    let mut first_line = String::new();

    if let Ok(n) = reader.read_line(&mut first_line)
        && n > 0
        && let Some(rest) = first_line.strip_prefix("#!")
    {
        let shebang = rest.trim();
        if AUTO_TEMPLATE_SHEBANG_SUFFIXES
            .iter()
            .any(|x| shebang.ends_with(x))
        {
            for line_result in reader.lines() {
                if let Ok(line) = line_result
                    && !line.trim_start().starts_with('#')
                    && line.contains("$${")
                {
                    dbog!("rewrite"; "Registered: {}", collapse_tilde(path));
                    return true;
                }
            }
        }
        dbog!("rewrite" ; "Skipped: {}", collapse_tilde(path));
        false
    } else {
        false
    }
}
