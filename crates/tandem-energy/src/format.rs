//! Text for people: a window's rates as a role table.

use std::fmt::Write as _;

use crate::window::{Rate, Window};

/// The header of [`row`]'s columns.
#[must_use]
pub fn header(first: &str) -> String {
    format!(
        "{first:<22}{:>6}{:>10}{:>9}{:>8}{:>10}{:>8}",
        "count", "mW", "J/min", "CPU %", "wakeups/s", "idle/s"
    )
}

/// One row: a name, a process count and a rate.
#[must_use]
pub fn row(name: &str, count: Option<usize>, rate: &Rate) -> String {
    let count = count.map_or(String::new(), |c| c.to_string());
    format!(
        "{name:<22}{count:>6}{:>10.1}{:>9.2}{:>8.2}{:>10.1}{:>8.1}",
        rate.milliwatts,
        rate.joules_per_minute(),
        rate.cpu_percent,
        rate.wakeups_per_sec,
        rate.idle_wakeups_per_sec,
    )
}

/// The total, then each role, then the `top` processes that used the most.
#[must_use]
pub fn table(window: &Window, top: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "  {}", header("role"));
    let count = window.by_role().iter().map(|r| r.count).sum();
    let _ = writeln!(out, "  {}", row("total", Some(count), &window.total()));
    for role in window.by_role() {
        let _ = writeln!(
            out,
            "  {}",
            row(role.role.label(), Some(role.count), &role.rate)
        );
    }
    if top > 0 {
        let _ = writeln!(out, "  {}", header("process"));
        for p in window.top(top) {
            let _ = writeln!(
                out,
                "  {}",
                row(&format!("{} {}", p.pid, p.label), None, &p.rate)
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;
    use crate::counters::tests::{process, snapshot};

    #[test]
    fn the_table_lists_the_total_then_each_role() {
        let s0 = snapshot(vec![
            process(1, Role::Browser, 0, 0),
            process(2, Role::Gpu, 0, 0),
        ]);
        let s1 = snapshot(vec![
            process(1, Role::Browser, 2_000_000, 1_000_000),
            process(2, Role::Gpu, 1_000_000, 0),
        ]);
        let mut w = Window::default();
        w.add(&s0, &s1, 1.0);
        let text = table(&w, 1);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[1].trim_start().starts_with("total"));
        assert!(lines[1].contains("3.0"), "{text}");
        assert!(lines[2].trim_start().starts_with("browser"));
        assert!(lines[4].contains("process"));
        assert!(lines[5].contains("1 browser"));
    }
}
