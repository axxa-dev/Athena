use super::*;
use athena_api::diagnostics::Report;
use std::fmt::Write;

fn section(out: &mut String, role: &str, data: Report) {
    let _ = writeln!(out, "{role} · {:.1} s", data.elapsed_ms as f64 / 1000.);
    if let Some(ms) = data.cpu_ms {
        let _ = writeln!(out, "CPU time · {ms} ms");
    }
    let _ = writeln!(out, "IPC requests · {}", data.requests);
    if data.refreshes > 0 {
        let _ = writeln!(out, "Snapshots · {}", data.refreshes);
    }
    for entry in data.timeline {
        let _ = write!(out, "+{} ms   {}", entry.elapsed_ms, entry.kind.label());
        if entry.count > 1 {
            let _ = write!(out, " ×{}", entry.count);
        }
        out.push('\n');
    }
}
impl App {
    /// No polling. Refresh the two reports together only on a user action.
    pub fn read_diagnostics(&mut self) {
        let Some(desk) = &self.desk else {
            return;
        };
        let (window, service) = desk.diagnostic_reports();
        let mut out = format!(
            "Build {} · {} · {}\nRenderer requested · {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            settings::renderer_label(self.renderer)
        );
        if let Some(status) = &self.renderer_status {
            let _ = writeln!(
                out,
                "Renderer active · {}{}",
                settings::backend_name(status.active),
                if status.software_adapter {
                    " (CPU driver)"
                } else {
                    ""
                }
            );
            for &(backend, cause) in &status.failures {
                let _ = writeln!(
                    out,
                    "Fallback · {} · {cause:?}",
                    settings::backend_name(backend)
                );
            }
        }
        let _ = writeln!(
            out,
            "Frames · {}\nLongest frame · {:.2} ms",
            self.frames,
            self.longest_frame.as_secs_f64() * 1000.
        );
        let _ = writeln!(
            out,
            "UI compositions · {}\nLongest composition · {:.2} ms",
            self.compositions,
            self.longest_composition.as_secs_f64() * 1000.
        );
        section(&mut out, "Window", window);
        if let Some(service) = service {
            section(&mut out, "Service", service);
        } else {
            out.push_str("No service report\n");
        }
        self.diagnostic_summary = out;
    }
}
impl Ui<'_> {
    pub fn diagnostics(&mut self) {
        self.section("Local diagnostics");
        self.text("Session times and event types only. Nothing is sent automatically.");
        self.group([
            ("Refresh", Action::RefreshDiagnostics, false),
            ("Copy summary", Action::CopyDiagnostics, false),
        ]);
        for line in self.app.diagnostic_summary.lines() {
            if line.starts_with("Window ·") || line.starts_with("Service ·") {
                self.section(line);
            } else {
                self.paragraph(
                    line,
                    if line.starts_with("Fallback") {
                        self.p.gold
                    } else {
                        self.p.ink
                    },
                );
            }
        }
    }
}
