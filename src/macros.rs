/// Unwrap `$expr`, recording the error in `$report` under `$context`.
///
/// `$expr` is a `Result`; on `Err` its message is pushed with `$path` as the
/// diagnostic origin. The trailing argument chooses the control flow after
/// recording:
///
/// - omitted — evaluate to `()` without returning
/// - `;` — return `Default::default()`
/// - `; continue` — continue the enclosing loop
/// - `; $ret` — return `$ret`
///
/// ```ignore
/// unwrap_or_report!(report, dir, "scan", check_dir(dir));
/// let entries = unwrap_or_report!(report, dir, "scan", fs::read_dir(dir););
/// let entry = unwrap_or_report!(report, dir, "scan", entry; continue);
/// ```
macro_rules! unwrap_or_report {
    ($report:expr, $path:expr, $context:expr, $expr:expr) => {
        if let Err(e) = $expr {
            $report.push($path, $context, e.to_string());
        }
    };
    ($report:expr, $path:expr, $context:expr, $expr:expr;) => {
        match $expr {
            Ok(v) => v,
            Err(e) => {
                $report.push($path, $context, e.to_string());
                return Default::default();
            }
        }
    };
    ($report:expr, $path:expr, $context:expr, $expr:expr; continue) => {
        match $expr {
            Ok(v) => v,
            Err(e) => {
                $report.push($path, $context, e.to_string());
                continue;
            }
        }
    };
    ($report:expr, $path:expr, $context:expr, $expr:expr; $ret:expr) => {
        match $expr {
            Ok(v) => v,
            Err(e) => {
                $report.push($path, $context, e.to_string());
                return $ret;
            }
        }
    };
}

pub(crate) use unwrap_or_report;
