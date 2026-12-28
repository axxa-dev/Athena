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
            settings::renderer_label(self.renderer).said_in(Words::ENGLISH)
        );
        if let Some(status) = &self.renderer_status {
            let _ = writeln!(
                out,
                "Renderer active · {}{}",
                settings::backend_name(status.active).said_in(Words::ENGLISH),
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
                    settings::backend_name(backend).said_in(Words::ENGLISH)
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
        self.failures();
        self.section(t!("This session"));
        self.text(t!(
            "Session times and event types only. Nothing is sent automatically."
        ));
        self.group([
            (t!("Refresh"), Action::RefreshDiagnostics, false),
            (t!("Copy summary"), Action::CopyDiagnostics, false),
        ]);
        for line in self.app.diagnostic_summary.lines() {
            if line.starts_with("Window ·") || line.starts_with("Service ·") {
                self.section(plain(line));
            } else {
                self.paragraph(
                    plain(line),
                    if line.starts_with("Fallback") {
                        self.p.gold
                    } else {
                        self.p.ink
                    },
                );
            }
        }
    }
    /// What was kept of the times Athena failed here, and what is kept of the next one.
    pub fn failures(&mut self) {
        let b = &self.app.backend;
        let Some(failures) = self.app.view.failures.get_or_init(|| b.failures()) else {
            return;
        };
        if let Some(capture) = &failures.capture {
            self.section(t!("When Athena crashes"));
            self.toggle(
                t!("Keep a minidump"),
                capture.on,
                Action::Failure(FailureStep::Capture(!capture.on)),
            );
            self.text(t!(
                "It tells whoever mends Athena where every part of it was. What you typed and what was shown is left out as far as that can be done. Give one only to somebody you trust."
            ));
            for (program, state) in capture.programs.iter().filter(|_| capture.on) {
                self.pair(program, state);
            }
        }
        self.section(t!("Crash reports"));
        if failures.rows.is_empty() {
            self.text(t!(
                "None. Reports stay on this device, and old ones go by themselves."
            ));
        }
        for row in &failures.rows {
            let r = self.row(50.);
            let button = r.at(r.w - 84., 7., 84., 36.);
            let words = if row.text { r.w - 96. } else { r.w };
            self.label(r.at(0., 3., words, 24.), &row.what, 14., self.p.ink);
            let about = format!("{} · {}", self.say(&row.when), row.size);
            self.label(r.at(0., 25., words, 20.), plain(about), 12., self.p.muted);
            if row.text {
                self.button(
                    button,
                    t!("Copy"),
                    Action::CopyFailure(row.name.clone()),
                    false,
                );
            }
        }
        if !failures.rows.is_empty() {
            let forget = Action::Failure(FailureStep::Forget)
                .confirm(t!("Delete every crash report kept on this device?"));
            match &failures.folder {
                Some(folder) => self.group([
                    (t!("Open folder"), Action::Url(folder.clone()), false),
                    (t!("Delete reports"), forget, false),
                ]),
                None => self.group([(t!("Delete reports"), forget, false)]),
            }
        }
        if !failures.endings.is_empty() {
            self.section(t!("How Android ended Athena"));
            for row in &failures.endings {
                self.paragraph(&row.what, self.p.ink);
                let mut about = self.say(&row.when);
                if let Some(detail) = &row.detail {
                    about.push_str(" · ");
                    about.push_str(detail);
                }
                self.text(plain(about));
            }
        }
    }
}
