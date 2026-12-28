//! What is said of a newer Athena among the settings, and once where the person is.
use super::*;

impl App {
    /// Tells of a newer one, once: whoever leaves it for later knows where it is.
    pub(super) fn look_at_updates(&mut self) {
        let Some(updates) = self.backend.updates() else {
            return;
        };
        let Some((name, said)) = updates.stage.news() else {
            return;
        };
        let told = (std::mem::discriminant(&updates.stage), name.to_owned());
        if self.told_update.replace(told.clone()) != Some(told) {
            self.notices.post(said, Kind::Success);
        }
    }
}

impl Ui<'_> {
    pub fn updates(&mut self) {
        let b = &self.app.backend;
        let updates = self.app.view.updates.get_or_init(|| b.updates());
        let Some(updates) = updates else { return };
        self.section(t!("Updates"));
        self.known_as(t!("Version, release, upgrade, new"));
        self.pair(
            t!("Installed"),
            plain(format!("Athena {}", updates.running)),
        );
        let look = (t!("Look now"), Action::Update(UpdateStep::Look), false);
        let new = |page: &String| (t!("What is new  ↗"), Action::Url(page.clone()), false);
        match &updates.stage {
            UpdateStage::Elsewhere(why) => return self.text(why),
            UpdateStage::None => {
                self.text(t!("There is none that is newer, as far as is known."));
                self.group([look]);
            }
            UpdateStage::Looking => self.text(t!("Looking…")),
            UpdateStage::There {
                name,
                page,
                by_hand,
            } => {
                self.paragraph(
                    t!("Athena {version} is there.", version = name),
                    self.p.gold,
                );
                match by_hand {
                    Some(why) => {
                        self.text(why);
                        self.group([(t!("Get it  ↗"), Action::Url(page.clone()), true)]);
                    }
                    None => {
                        let install = Action::Update(UpdateStep::Install);
                        self.group([(t!("Install it"), install, true), new(page)]);
                    }
                }
            }
            UpdateStage::Coming { name, percent } => {
                self.text(t!("Athena {version} is on its way…", version = name));
                let r = self.row(14.);
                let line = r.at(0., 5., r.w, 4.);
                let here = line.w * f32::from(*percent) / 100.;
                self.s.quad(line, 2., self.p.line);
                self.s.quad(line.at(0., 0., here, 4.), 2., self.p.gold);
            }
            UpdateStage::Given { name } => self.text(t!(
                "The system has Athena {version}, and asks you whether to install it.",
                version = name
            )),
            UpdateStage::InPlace { name } => {
                self.paragraph(
                    t!(
                        "Athena {version} is in place. It runs from the next start.",
                        version = name
                    ),
                    self.p.gold,
                );
                let restart = Action::Update(UpdateStep::Restart).confirm(t!(
                    "Start Athena again? Open terminals and connections end."
                ));
                self.group([(t!("Start it now"), restart, true)]);
            }
            UpdateStage::Failed(why) => {
                self.paragraph(self.begin(why), self.p.danger);
                self.group([look]);
            }
        }
        let on = |step: UpdateStep| Action::Update(step);
        let daily = updates.daily;
        self.toggle(t!("Look once a day"), daily, on(UpdateStep::Daily(!daily)));
        if let Some(alone) = updates.alone {
            self.toggle(
                t!("Install without asking"),
                alone,
                on(UpdateStep::Alone(!alone)),
            );
        }
        let early = updates.early;
        self.toggle(
            t!("Early releases too"),
            early,
            on(UpdateStep::Early(!early)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PhoneFixture, frame};
    use super::*;

    fn there(by_hand: Option<Sentence>) -> Updates {
        Updates {
            running: "0.1.0-dev.42".to_owned(),
            daily: true,
            early: true,
            alone: Some(false),
            stage: UpdateStage::There {
                name: "0.2.0-dev.43".to_owned(),
                page: "https://example.com/43".to_owned(),
                by_hand,
            },
        }
    }
    fn press(app: &mut App, action: Action) {
        frame(app, 6000.);
        let mut all = app.actions.current.iter();
        let id = all.find(|(_, one)| *one == action).map(|(id, _)| *id);
        app.event(id.expect("it is on the page"), UiEvent::Press);
    }

    #[test]
    fn a_newer_one_is_told_of_once_and_installed_when_it_is_wanted() {
        let phone = Arc::new(PhoneFixture::default());
        let mut app = App::new(phone.clone(), None).unwrap();
        let mut tells = |stage: Option<UpdateStage>| {
            if let Some(stage) = stage {
                let updates = Updates {
                    stage,
                    ..there(None)
                };
                *phone.updates.lock().unwrap() = Some(updates);
            }
            phone.changed.send_modify(|n| *n += 1);
            frame(&mut app, 810.);
            app.notices.count()
        };
        assert_eq!(tells(None), 0);
        assert_eq!(tells(Some(UpdateStage::Looking)), 0);
        assert_eq!(tells(Some(there(None).stage)), 1);
        assert_eq!(tells(None), 1, "the same one is not told of again");
        let name = "0.2.0-dev.43".to_owned();
        assert_eq!(tells(Some(UpdateStage::InPlace { name })), 2);
        *phone.updates.lock().unwrap() = Some(there(None));
        app.go(Page::Device);
        press(&mut app, Action::Update(UpdateStep::Install));
        press(&mut app, Action::Update(UpdateStep::Alone(true)));
        let done = phone.update_steps.lock().unwrap().clone();
        assert_eq!(done, [UpdateStep::Install, UpdateStep::Alone(true)]);
    }

    #[test]
    fn one_that_is_got_by_hand_says_why_and_leads_to_its_page() {
        let phone = Arc::new(PhoneFixture::default());
        *phone.updates.lock().unwrap() = Some(there(Some(t!("Its files are not signed yet."))));
        let mut app = App::new(phone, None).unwrap();
        app.go(Page::Device);
        frame(&mut app, 6000.);
        let offers = |action: Action| app.actions.current.iter().any(|(_, one)| *one == action);
        assert!(offers(Action::Url("https://example.com/43".to_owned())));
        assert!(!offers(Action::Update(UpdateStep::Install)));
    }

    #[test]
    fn starting_it_again_is_asked_first_and_closes_this_window() {
        let phone = Arc::new(PhoneFixture::default());
        let name = "0.2.0-dev.43".to_owned();
        let stage = UpdateStage::InPlace { name };
        *phone.updates.lock().unwrap() = Some(Updates {
            stage,
            ..there(None)
        });
        let mut app = App::new(phone.clone(), None).unwrap();
        app.go(Page::Device);
        frame(&mut app, 6000.);
        let asks = |(id, one): &(u64, Action)| match one {
            Action::Confirm(_, then) if **then == Action::Update(UpdateStep::Restart) => Some(*id),
            _ => None,
        };
        let id = app.actions.current.iter().find_map(asks).unwrap();
        app.event(id, UiEvent::Press);
        assert!(phone.update_steps.lock().unwrap().is_empty());
        press(&mut app, Action::Accept);
        assert_eq!(app.window_command, Some(xen::WindowCommand::Close));
    }
}
