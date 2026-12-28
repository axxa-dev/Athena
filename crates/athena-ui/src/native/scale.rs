use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    Interface,
    Text,
    Terminal,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Sizes {
    ui: u16,
    text: u16,
    terminal: u16,
    separate: bool,
}
impl Default for Sizes {
    fn default() -> Self {
        Self {
            ui: 100,
            text: 100,
            terminal: 100,
            separate: false,
        }
    }
}
impl Sizes {
    pub fn load(b: &dyn Backend) -> Self {
        b.preference("scales")
            .as_deref()
            .and_then(Self::parse)
            .unwrap_or_default()
    }
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(':');
        let mut number = || {
            fields
                .next()?
                .parse::<u16>()
                .ok()
                .filter(|n| (75..=200).contains(n))
        };
        let sizes = Self {
            ui: number()?,
            text: number()?,
            terminal: number()?,
            separate: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(sizes)
    }
    fn encode(self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.ui, self.text, self.terminal, self.separate
        )
    }
    pub fn max_ui(width: f32, height: f32) -> u16 {
        ((width / 340.)
            .min(height / 400.)
            .mul_add(20., 0.0001)
            .floor() as u16)
            .clamp(20, 40)
            * 5
    }
    pub fn zoom(self, width: f32, height: f32) -> f32 {
        f32::from(self.ui.min(Self::max_ui(width, height))) / 100.
    }
    pub fn text(self, zoom: f32) -> f32 {
        if self.separate {
            self.text as f32 / (100. * zoom)
        } else {
            1.
        }
    }
    pub fn terminal(self, zoom: f32) -> f32 {
        self.terminal as f32 / (100. * zoom)
    }
    fn value(self, axis: Axis) -> u16 {
        match axis {
            Axis::Interface => self.ui,
            Axis::Text => self.text,
            Axis::Terminal => self.terminal,
        }
    }
    fn set(&mut self, axis: Axis, value: u16) {
        match axis {
            Axis::Interface => self.ui = value,
            Axis::Text => self.text = value,
            Axis::Terminal => self.terminal = value,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Track {
    pub axis: Axis,
    x: i32,
    width: i32,
    max: u16,
}
impl Track {
    fn at(self, x: f32) -> u16 {
        let t = ((x - self.x as f32) / self.width.max(1) as f32).clamp(0., 1.);
        75 + 5 * (t * f32::from((self.max - 75) / 5)).round() as u16
    }
}
impl App {
    fn save_sizes(&mut self, previous: Sizes) {
        if self.sizes != previous
            && let Err(e) = self.backend.set_preference("scales", &self.sizes.encode())
        {
            self.sizes = previous;
            self.notices.post(e, Kind::Error);
        }
    }
    pub fn begin_scale(&mut self, id: u64, x: f32) -> bool {
        let Some((_, Action::Scale(track))) = self.actions.current.iter().find(|(i, _)| *i == id)
        else {
            return false;
        };
        self.scaling = Some((*track, self.sizes));
        self.move_scale(x, false);
        true
    }
    pub fn move_scale(&mut self, x: f32, released: bool) {
        let Some((track, old)) = self.scaling else {
            return;
        };
        self.sizes.set(track.axis, track.at(x));
        if released {
            self.scaling = None;
            self.save_sizes(old);
        }
    }
    pub fn separate(&mut self, on: bool) {
        let old = self.sizes;
        if on {
            self.sizes.text = self.sizes.ui;
        }
        self.sizes.separate = on;
        self.save_sizes(old);
    }
    /// So many steps larger, or smaller where they are less than none.
    #[cfg(not(target_os = "android"))]
    pub fn step_size(&mut self, axis: Axis, steps: i16) {
        let old = self.sizes;
        let most = match axis {
            Axis::Interface => self.max_ui,
            _ => 200,
        };
        let now = self.sizes.value(axis).min(most);
        let next = now.saturating_add_signed(steps * 10).clamp(75, most);
        self.sizes.set(axis, next);
        self.save_sizes(old);
    }
    pub fn reset_size(&mut self, axis: Axis) {
        let old = self.sizes;
        self.sizes.set(axis, 100);
        self.save_sizes(old);
    }
}
impl Ui<'_> {
    pub fn sizes(&mut self) {
        self.section(t!("Scale"));
        self.known_as(t!("Zoom, size, larger, smaller, letters"));
        self.slider(Axis::Interface, t!("Interface"));
        let separate = self.app.sizes.separate;
        self.toggle(
            t!("Separate text size"),
            separate,
            Action::Separate(!separate),
        );
        if separate {
            self.slider(Axis::Text, t!("Text"));
        }
        self.slider(Axis::Terminal, t!("Terminal text"));
        let px = 15. * self.app.sizes.terminal(self.s.ui_scale);
        let r = self.row((px * 1.5).max(28.));
        if let Some(font) = self.app.assets.mono(self.app.font) {
            font.ligatures(self.app.ligatures).paint(
                self.s,
                r,
                px,
                self.p.muted,
                "$ echo 'Aa 0O 1Il →'",
            );
        }
    }
    fn slider(&mut self, axis: Axis, title: Sentence) {
        let r = self.row(55.);
        let z = self.s.ui_scale;
        let max = if axis == Axis::Interface {
            self.app.max_ui
        } else {
            200
        };
        let value = self.app.sizes.value(axis).min(max);
        let line = r.at(8., 37., r.w - 16., 3.);
        let fill = line.w * f32::from(value - 75) / f32::from(max - 75);
        let track = Track {
            axis,
            x: (line.x * z).round() as i32,
            width: (line.w * z).round() as i32,
            max,
        };
        let id = self.ids.bind(Action::Scale(track));
        self.s.control(r.band(22., 33.), id);
        self.label(r.at(3., 0., r.w - 68., 24.), title, 14., self.p.ink);
        let reset = r.at(r.w - 67., 0., 66., 24.);
        self.s
            .control(reset, self.ids.bind(Action::ResetSize(axis)));
        xen::Label::new(&format!("{value}%"), 13., self.p.gold)
            .align(xen::Align::End)
            .paint(self.s, reset);
        self.s.quad(line, 1.5, self.p.line);
        self.s.quad(line.at(0., 0., fill, 3.), 1.5, self.p.gold);
        self.s
            .quad(line.at(fill - 7., -5.5, 14., 14.), 7., self.p.gold);
    }
}
#[test]
fn drag_uses_original_window_coordinates_and_independent_text() {
    let track = Track {
        axis: Axis::Interface,
        x: 25,
        width: 250,
        max: 200,
    };
    let mut sizes = Sizes {
        separate: true,
        terminal: 125,
        ..Default::default()
    };
    for (x, wanted) in [(75., 100), (175., 150), (175., 150), (75., 100)] {
        let zoom = sizes.zoom(1020., 800.);
        sizes.set(track.axis, track.at((x / zoom) * zoom));
        assert_eq!(sizes.ui, wanted);
        let zoom = sizes.zoom(1020., 800.);
        assert_eq!(sizes.text(zoom) * zoom, 1.);
        assert_eq!(sizes.terminal(zoom) * zoom, 1.25);
    }
    assert_eq!(Sizes::max_ui(510., 800.), 150);
    assert_eq!(Sizes::max_ui(340., 400.), 100);
    assert_eq!(Sizes::parse("0:100:100:true"), None);
}
