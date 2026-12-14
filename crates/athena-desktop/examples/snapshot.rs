//! Draw the computer's window without a screen, with the real state of this computer, one PNG per page:
//! `cargo run -p athena-desktop --example snapshot -- OUT_DIR [WIDTH HEIGHT] [connect KEY…]`; with `--features demo` and
//! `SNAPSHOT_DEMO=1`, the demo's fixture instead. `connect` opens those
//! phones first and waits until each is open or failed, so the pages show them as they are. A look at the window that
//! takes nobody's screen or keyboard.
use athena_app::{desk::Desk, state_dir};
use athena_desktop::Window;
use athena_ui::desktop::DeskRoot;
use freya_testing::TestingRunner;
use std::{path::PathBuf, sync::Arc, time::Duration};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("give a folder for the pictures"));
    let rest: Vec<String> = args.collect();
    let (width, height, connect) = match rest.as_slice() {
        [w, h, more @ ..] if w.parse::<f64>().is_ok() => (
            w.parse::<f32>().unwrap(),
            h.parse::<f32>().unwrap(),
            more.to_vec(),
        ),
        more => (520., 860., more.to_vec()),
    };
    std::fs::create_dir_all(&out).expect("the folder could not be made");
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap(),
    );
    let desk = Desk::open(&state_dir(None), runtime.handle().clone()).expect("no desk");
    if connect.first().map(String::as_str) == Some("connect") {
        for key in &connect[1..] {
            let found = desk
                .phones()
                .into_iter()
                .find(|view| view.phone.key.starts_with(key.as_str()) || view.phone.name == *key)
                .expect("no such phone");
            desk.connect(&found.phone.key);
            for _ in 0..600 {
                std::thread::sleep(Duration::from_millis(100));
                let state = desk
                    .phones()
                    .into_iter()
                    .find(|view| view.phone.key == found.phone.key)
                    .map(|view| view.state);
                if matches!(
                    state,
                    Some(athena_app::desk::LinkState::Open { .. })
                        | Some(athena_app::desk::LinkState::Failed(_))
                ) {
                    break;
                }
            }
        }
        if let Some(line) = std::env::var("SNAPSHOT_RUN").ok().filter(|l| !l.is_empty()) {
            let _ = desk.run(&line);
            std::thread::sleep(Duration::from_secs(3));
        }
    }
    let window: Arc<dyn athena_ui::desktop::DesktopBackend> =
        demo_or(Arc::new(Window::new(desk.clone(), &runtime)));
    let (mut runner, ()) = TestingRunner::new(
        move || DeskRoot::new(window.clone()),
        (width, height).into(),
        |_| {},
        1.,
    );
    let settle = |runner: &mut TestingRunner| {
        runner.poll_n(Duration::from_millis(30), 30);
        runner.sync_and_update();
    };
    settle(&mut runner);
    for (index, name) in ["Devices", "Terminal", "Console", "Computer"]
        .iter()
        .enumerate()
    {
        // The rail's slots are drawn, not labelled, at rest: the drum's right neighbour is the next page, and the fixed
        // button stands at the right end.
        if index > 0 {
            let x = if *name == "Computer" { 0.908 } else { 0.727 };
            runner.click_at((f64::from(width) * x, f64::from(height) - 37.));
            settle(&mut runner);
        }
        runner.render_to_file(out.join(format!("{index}-{}.png", name.to_lowercase())));
    }
    // With `SNAPSHOT_PRESS=1`, a second window is pressed as a person would: the first phone card's Terminal, a few
    // letters in the terminal's line (its completions), and Enter (what the run answers floats over the page).
    if std::env::var_os("SNAPSHOT_PRESS").is_some() {
        let window: Arc<dyn athena_ui::desktop::DesktopBackend> =
            demo_or(Arc::new(Window::new(desk.clone(), &runtime)));
        let (mut runner, ()) = TestingRunner::new(
            move || DeskRoot::new(window.clone()),
            (width, height).into(),
            |_| {},
            1.,
        );
        settle(&mut runner);
        let find = |runner: &TestingRunner, start: &str| {
            runner.find(|node, _| {
                node.text()
                    .filter(|text| text.starts_with(start))
                    .and_then(|_| node.is_visible().then(|| node.center()))
            })
        };
        let exact = |runner: &TestingRunner, text: &str| {
            runner.find(|node, _| {
                (node.text().as_deref() == Some(text) && node.is_visible()).then(|| node.center())
            })
        };
        match exact(&runner, "Terminal") {
            Some(at) => runner.click_at(at),
            None => eprintln!("no Terminal button"),
        }
        settle(&mut runner);
        runner.render_to_file(out.join("4-pressed-terminal.png"));
        match find(&runner, "Shell command") {
            Some(at) => runner.click_at(at),
            None => eprintln!("no terminal line"),
        }
        settle(&mut runner);
        runner.write_text("getp");
        settle(&mut runner);
        runner.render_to_file(out.join("5-typing.png"));
        runner.press_key(freya::prelude::Key::Named(freya::prelude::NamedKey::Enter));
        settle(&mut runner);
        runner.render_to_file(out.join("6-said.png"));
    }
    // With `SNAPSHOT_SWITCH=NAME`, the terminal is shown, then again after NAME is pressed in "Runs on": the device the
    // terminal speaks to, and its own commands, before and after.
    if let Some(name) = std::env::var("SNAPSHOT_SWITCH")
        .ok()
        .filter(|n| !n.is_empty())
    {
        let window: Arc<dyn athena_ui::desktop::DesktopBackend> =
            demo_or(Arc::new(Window::new(desk.clone(), &runtime)));
        let (mut runner, ()) = TestingRunner::new(
            move || DeskRoot::new(window.clone()),
            (width, height).into(),
            |_| {},
            1.,
        );
        settle(&mut runner);
        runner.click_at((f64::from(width) * 0.727, f64::from(height) - 37.));
        settle(&mut runner);
        let speaks_to = |desk: &Desk| {
            let target = desk.target();
            desk.phones()
                .into_iter()
                .find(|view| Some(&view.phone.key) == target.as_ref())
                .map(|view| view.phone.name)
        };
        println!(
            "runs on {:?}: {} commands",
            speaks_to(&desk),
            desk.runs().len()
        );
        runner.render_to_file(out.join("7-runs-on-before.png"));
        let segment = runner.find(|node, _| {
            (node.text().as_deref() == Some(name.as_str()) && node.is_visible())
                .then(|| node.center())
        });
        match segment {
            Some(at) => runner.click_at(at),
            None => eprintln!("no {name} over the terminal's line"),
        }
        settle(&mut runner);
        println!(
            "runs on {:?}: {} commands",
            speaks_to(&desk),
            desk.runs().len()
        );
        runner.render_to_file(out.join("8-runs-on-after.png"));
    }
    desk.shutdown();
}

/// The demo's fixture instead of this computer's state, when `SNAPSHOT_DEMO` is set in a build with the `demo` feature.
fn demo_or(
    real: Arc<dyn athena_ui::desktop::DesktopBackend>,
) -> Arc<dyn athena_ui::desktop::DesktopBackend> {
    #[cfg(feature = "demo")]
    if std::env::var_os("SNAPSHOT_DEMO").is_some() {
        return Arc::new(athena_desktop::demo::Demo::new());
    }
    real
}
