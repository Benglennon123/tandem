//! Text for people: sizes, a role table and a one line summary.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::report::{MemoryReport, Role};

/// Bytes as megabytes with one decimal. A megabyte is 1024 * 1024 bytes, as in
/// Activity Monitor, so the numbers match it.
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", mb(bytes))
}

/// Bytes as whole megabytes, for log fields.
pub fn whole_megabytes(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

#[allow(clippy::cast_precision_loss)] // Sizes far below 2^52 bytes.
fn mb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// A table of the tree's total and each role's count and footprint. With
/// `processes`, every process follows on its own line, with the sites it hosts
/// when `processes` names them by process ID.
pub fn table(report: &MemoryReport, processes: Option<&BTreeMap<i32, String>>) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}  pid {}  {} total",
        report.name,
        report.root,
        megabytes(report.total())
    );
    let _ = writeln!(out, "  {:<10}{:>6}{:>13}", "role", "count", "footprint");
    for total in report.by_role() {
        let _ = writeln!(
            out,
            "  {:<10}{:>6}{:>13}",
            total.role.label(),
            total.count,
            megabytes(total.footprint)
        );
    }
    if let Some(sites) = processes {
        let _ = writeln!(
            out,
            "\n  {:>7}  {:<10}{:>13}{:>13}  name",
            "pid", "role", "footprint", "peak"
        );
        for p in &report.processes {
            let service = p.service.as_deref().map(|s| format!(" ({s})"));
            let site = sites.get(&p.pid).map(|s| format!("  {s}"));
            let _ = writeln!(
                out,
                "  {:>7}  {:<10}{:>13}{:>13}  {}{}{}",
                p.pid,
                p.role.label(),
                megabytes(p.usage.footprint),
                megabytes(p.usage.peak),
                p.name,
                service.unwrap_or_default(),
                site.unwrap_or_default()
            );
        }
    }
    out
}

/// One line: the total, then each Chromium role with its count.
pub fn line(report: &MemoryReport) -> String {
    let mut out = format!(
        "{} {}  total {}",
        report.name,
        report.root,
        megabytes(report.total())
    );
    for role in [Role::Browser, Role::Renderer, Role::Gpu, Role::Utility] {
        let total = report.role(role);
        let _ = write!(out, "  {} {:.0}", role.label(), mb(total.footprint));
        if role == Role::Renderer {
            let _ = write!(out, " ({})", total.count);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{ProcessSample, Usage};

    fn report() -> MemoryReport {
        let sample = |pid, name: &str, role, n: u64| ProcessSample {
            pid,
            parent: 1,
            name: name.to_owned(),
            role,
            service: None,
            usage: Usage {
                footprint: n << 20,
                peak: (n + 10) << 20,
            },
        };
        MemoryReport {
            root: 10,
            name: "tandem-shell".to_owned(),
            processes: vec![
                sample(10, "tandem-shell", Role::Browser, 200),
                sample(13, "tandem-shell Helper (Renderer)", Role::Renderer, 150),
                sample(14, "tandem-shell Helper (Renderer)", Role::Renderer, 90),
            ],
        }
    }

    #[test]
    fn sizes_use_binary_megabytes() {
        assert_eq!(megabytes(1536 << 10), "1.5 MB");
        assert_eq!(whole_megabytes(3 << 20), 3);
        assert_eq!(whole_megabytes((3 << 20) + (600 << 10)), 4);
    }

    #[test]
    fn the_table_lists_roles_and_optionally_processes() {
        let short = table(&report(), None);
        assert!(short.starts_with("tandem-shell  pid 10  440.0 MB total\n"));
        assert!(short.contains("renderer       2     240.0 MB"));
        assert!(!short.contains("peak"));
        let sites = BTreeMap::from([(14, "github.com".to_owned())]);
        let long = table(&report(), Some(&sites));
        assert!(long.contains("160.0 MB  tandem-shell Helper (Renderer)\n"));
        assert!(
            long.contains("100.0 MB  tandem-shell Helper (Renderer)  github.com\n"),
            "{long}"
        );
    }

    #[test]
    fn the_line_names_renderer_count() {
        assert_eq!(
            line(&report()),
            "tandem-shell 10  total 440.0 MB  browser 200  renderer 240 (2)  gpu 0  utility 0"
        );
    }
}
