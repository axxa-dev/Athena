//! Athena on a computer, in two processes. The background service (`athena-daemon`) holds this computer's host and the
//! phones it reaches: [`Window`] answers the interface (`athena_ui::desktop`) there, from a [`Desk`] (`athena_app::desk`),
//! the same library the `athena` command line uses. The window (`athena-desktop`) only shows it: a [`remote::Remote`]
//! asks the service over its socket ([`ipc`]), so that closing the window leaves the host running.
#[cfg(target_os = "linux")]
pub mod announce;
pub mod demo;
pub mod diagnostics;
mod extensions;
pub mod ipc;
#[cfg(target_os = "linux")]
pub mod lend;
pub mod remote;
#[cfg(target_os = "linux")]
mod shell;
#[cfg(target_os = "linux")]
pub mod sleep;
mod startup;
pub mod system_theme;
mod windows;

use athena_api::{Sentence, Words, languages::Language, sentence};
use athena_app::{
    desk::{Desk, Tone},
    failures,
    languages::Languages,
    owner::Owner,
    picture,
    updates::{Place, Updates},
};
use athena_net::{Permissions, identity, peer_key};
use athena_ui::{
    Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, LanguageChoices, LanguageStep,
    NetworkChoices, UpdateStep,
    desktop::{ConsoleItem, DesktopBackend, NearbyItem, PhoneItem, RunItem},
};
use athena_view as view;
use std::{path::Path, sync::Arc};
use tokio::runtime::Runtime;

/// Everything the window shows, answered in the background service.
pub struct Window {
    desk: Desk,
    /// This computer's host: what lets a paired device run commands here. `None` where only phones are reached.
    owner: Option<Arc<Owner>>,
    languages: Arc<Languages>,
    updates: Arc<Updates>,
    windows: windows::Windows,
    /// What lends the terminal to other applications, where it can be lent.
    #[cfg(target_os = "linux")]
    lending: Arc<std::sync::OnceLock<Arc<lend::Keeper>>>,
}

/// Switch `owner`'s host on, saying this computer's name and picture to whoever pairs, and have `desk` go out from its
/// endpoint.
pub fn start_host(owner: &Owner, desk: &Desk) -> Result<(), Sentence> {
    owner.permissions().set_own_card(desk.profile().card());
    owner.start()?;
    desk.endpoint_changed();
    Ok(())
}

impl Window {
    pub fn new(desk: Desk, runtime: &Runtime) -> Self {
        Window::hosting(desk, None, runtime)
    }

    /// The service that also drives this computer's host, `owner`: its switch, the devices that ask to pair, and the ones
    /// paired.
    pub fn hosting(desk: Desk, owner: Option<Arc<Owner>>, runtime: &Runtime) -> Self {
        if let Some(owner) = &owner {
            // A device that asks to pair, or a pairing that ended, is shown at once.
            let mut changes = owner.permissions().subscribe();
            let wake = desk.clone();
            runtime.spawn(async move {
                while changes.changed().await.is_ok() {
                    wake.wake();
                }
            });
        }
        #[cfg(target_os = "linux")]
        let lending: Arc<std::sync::OnceLock<Arc<lend::Keeper>>> = Default::default();
        let wake = desk.clone();
        #[cfg(target_os = "linux")]
        let lent = lending.clone();
        let languages = Languages::open(
            desk.home(),
            desk.shared_settings(),
            device_language(),
            move || {
                wake.wake();
                #[cfg(target_os = "linux")]
                if let Some(lending) = lent.get() {
                    lending.look();
                }
            },
        );
        let wake = desk.clone();
        let updates = Updates::open(
            desk.home(),
            desk.shared_settings(),
            Place::of_this_computer(),
            move || wake.wake(),
        );
        Window {
            desk,
            owner,
            languages: Arc::new(languages),
            updates: Arc::new(updates),
            windows: Default::default(),
            #[cfg(target_os = "linux")]
            lending,
        }
    }

    /// Fetches from `web` the language that is wanted, now and whenever it is another one, and looks there for a newer
    /// Athena.
    pub fn follow_web(&self, web: impl athena_net::web::Web + Clone + 'static, runtime: &Runtime) {
        runtime.spawn(self.languages.clone().follow(web.clone()));
        runtime.spawn(self.updates.clone().follow(web));
    }

    /// Keep the language file at `path`, which the person chose in the window, and use it.
    pub fn add_language(&self, path: &Path) -> Result<(), Sentence> {
        self.languages.add_file(path)
    }

    /// Has runs of `program` lend the terminal to other applications, while the person has that on.
    #[cfg(target_os = "linux")]
    pub fn lending_with(self, program: std::path::PathBuf) -> Self {
        let wake = self.desk.clone();
        let keeper = lend::Keeper::new(program, vec!["--lend".to_owned()], move || wake.wake());
        self.lending
            .get_or_init(|| keeper)
            .set(self.desk.settings().flag(lend::SETTING, false));
        self
    }

    /// Lends nothing any more, before the service ends.
    #[cfg(target_os = "linux")]
    pub fn end_lending(&self) {
        if let Some(lending) = self.lending.get() {
            lending.end();
        }
    }

    /// Whether the service stays when the last window is closed.
    pub fn stays(&self) -> bool {
        self.desk.settings().flag("ui.background", cfg!(unix))
    }

    /// Whether the person has Athena's programs watched for crashes.
    pub fn captures(&self) -> bool {
        self.desk.settings().flag(failures::CAPTURE, false)
    }

    /// Has this service watched for crashes from now on, or not. A window does the same for itself when it hears of it.
    pub fn set_capture(&self, on: bool) -> Result<(), Sentence> {
        self.desk.settings().set_flag(failures::CAPTURE, on)?;
        diagnostics::capture(on);
        self.desk.wake();
        Ok(())
    }

    /// The person chose how things look, which what is lent shows too.
    fn looks_different(&self) {
        #[cfg(target_os = "linux")]
        if let Some(lending) = self.lending.get() {
            lending.look();
        }
    }

    /// Make the picture at `path` this computer's, as the window chose it; what went wrong is also said in the console.
    pub fn set_profile_picture(&self, path: &Path) -> Result<(), Sentence> {
        let result = self.desk.set_picture(path);
        match &result {
            Ok(()) => self.refresh_card(),
            Err(words) => self.desk.say(Tone::Bad, words.clone()),
        }
        result
    }

    /// Ask the device `key` to wear the picture at `path`, as the window chose it; what went wrong is also said in the
    /// console.
    pub fn set_phone_picture(&self, key: &str, path: &Path) -> Result<(), Sentence> {
        let result = self.desk.set_phone_picture(key, Some(path));
        if let Err(words) = &result {
            self.desk.say(Tone::Bad, words.clone());
        }
        result
    }

    /// The desk: what the service keeps running after the window is closed.
    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    /// The windows that show it.
    pub fn windows(&self) -> &windows::Windows {
        &self.windows
    }

    pub(crate) fn runs_for(&self, target: Option<&str>) -> Vec<RunItem> {
        view::run_items(self.desk.runs_for(target))
    }

    fn permissions(&self) -> Result<&Permissions, Sentence> {
        self.owner
            .as_deref()
            .map(Owner::permissions)
            .ok_or(sentence!("This window does not host."))
    }

    /// Read again what is kept in the state folder, which another program of this person changed.
    pub fn look(&self) -> Result<(), Sentence> {
        let let_in = match &self.owner {
            Some(owner) => owner.permissions().reload().map_err(Sentence::quoted),
            None => Ok(()),
        };
        let settings = self.desk.settings().look();
        diagnostics::capture(self.captures());
        self.looks_different();
        let identity = identity::load(self.desk.home())
            .map_err(Sentence::quoted)
            .and_then(|key| {
                if peer_key(key.public()).to_string() == self.desk.identity() {
                    return Ok(());
                }
                self.identity_replaced()
            });
        if let Some(owner) = &self.owner
            && owner.permissions().own_card() != self.desk.profile().card()
        {
            self.refresh_card();
        }
        // All of it is looked at, whatever cannot be read.
        let_in.and(settings).and(identity).and(self.desk.look())
    }

    /// One key for the host and the desk: the host comes back with the one that is kept now, if it ran.
    fn identity_replaced(&self) -> Result<(), Sentence> {
        let Some(owner) = &self.owner else {
            return self.desk.identity_replaced();
        };
        let was_running = owner.identity_replaced()?;
        self.desk.identity_replaced()?;
        if was_running {
            start_host(owner, &self.desk)?;
        }
        Ok(())
    }

    /// Say this computer's name and picture as they are now to whoever pairs, and on the network while the host runs.
    fn refresh_card(&self) {
        if let Some(owner) = &self.owner {
            owner.permissions().set_own_card(self.desk.profile().card());
            owner.announce_again();
        }
    }
}

/// The language of the person's session.
fn device_language() -> Option<Language> {
    #[cfg(windows)]
    {
        let international = windows_registry::CURRENT_USER.open(r"Control Panel\International");
        let name = international.and_then(|key| key.get_string("LocaleName"));
        name.ok().as_deref().and_then(Language::from_locale)
    }
    #[cfg(target_os = "macos")]
    {
        // A program the desktop starts has no language in its environment there.
        let answer = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output();
        let name = answer
            .ok()
            .and_then(|said| String::from_utf8(said.stdout).ok());
        name.and_then(|name| Language::from_locale(name.trim()))
            .or_else(Language::of_environment)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Language::of_environment()
}

/// What the desktop asks of its windows, followed on `runtime`. The first answer is waited for briefly, so that nothing
/// moves in a window that opens where the person wants that still.
pub fn desktop_theme(runtime: &Runtime) -> tokio::sync::watch::Receiver<system_theme::Wishes> {
    let mut theme = system_theme::watch(runtime.handle());
    runtime.block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(600), theme.changed()).await;
    });
    theme
}

impl DesktopBackend for Window {
    fn identity(&self) -> String {
        self.desk.identity()
    }

    fn appearance(&self) -> Appearance {
        self.desk
            .settings()
            .get("appearance")
            .and_then(|id| Appearance::from_id(&id))
            .unwrap_or_default()
    }

    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.desk.settings().set("appearance", &appearance.id())?;
        self.looks_different();
        Ok(())
    }

    fn accent(&self) -> Accent {
        self.desk
            .settings()
            .get("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }

    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.desk.settings().set("accent", &accent.id())?;
        self.looks_different();
        Ok(())
    }

    fn words(&self) -> Words {
        self.languages.words()
    }

    fn languages(&self) -> Option<LanguageChoices> {
        Some(view::language_choices(&self.languages))
    }

    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        view::language_step(&self.languages, step)
    }

    fn updates(&self) -> Option<athena_ui::Updates> {
        Some(view::update_choices(&self.updates))
    }

    fn update(&self, step: UpdateStep) -> Result<(), Sentence> {
        view::update_step(&self.updates, step)
    }

    fn preference(&self, name: &str) -> Option<String> {
        self.desk.settings().get(&format!("ui.{name}"))
    }

    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.desk.settings().set(&format!("ui.{name}"), value)?;
        self.looks_different();
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn lending(&self) -> Option<athena_ui::desktop::Lending> {
        self.lending.get().map(|lending| lending.state())
    }

    #[cfg(target_os = "linux")]
    fn set_lending(&self, on: bool) -> Result<(), Sentence> {
        let lending = (self.lending.get()).ok_or(sentence!("Nothing is lent here."))?;
        self.desk.settings().set_flag(lend::SETTING, on)?;
        lending.set(on);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn show_lending(&self) -> Result<(), Sentence> {
        let lending = (self.lending.get()).ok_or(sentence!("Nothing is lent here."))?;
        lending.show()
    }

    fn open_url(&self, url: &str) -> Result<(), Sentence> {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| sentence!("the browser could not be opened: {reason}", reason = e))
    }

    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.desk.changes()
    }

    fn profile_name(&self) -> String {
        self.desk.profile().name
    }

    fn profile_face(&self) -> Option<Face> {
        Face::new(picture::SIDE, self.desk.profile().picture?)
    }

    fn set_profile_name(&self, name: &str) -> Result<(), Sentence> {
        self.desk.set_name(name)?;
        self.refresh_card();
        Ok(())
    }

    /// The service has no screen: the window asks for the file and sends its path ([`Window::set_profile_picture`]).
    fn choose_profile_picture(&self) {}

    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        self.desk.clear_picture()?;
        self.refresh_card();
        Ok(())
    }

    fn reset_identity(&self) -> Result<(), Sentence> {
        identity::reset(self.desk.home()).map_err(Sentence::quoted)?;
        self.identity_replaced()
    }

    fn phones(&self) -> Vec<PhoneItem> {
        view::phone_items(&self.desk)
    }

    fn add_phone(&self, code: &str) -> Result<(), Sentence> {
        self.desk.add_phone(code).map(|_| ())
    }

    fn connect(&self, key: &str) {
        self.desk.connect(key);
    }

    fn disconnect(&self, key: &str) {
        self.desk.disconnect(key);
    }

    fn pair(&self, key: &str) {
        self.desk.pair(key);
    }

    fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>) {
        self.desk.answer_pairing(key, sequence);
    }

    fn forget(&self, key: &str) -> Result<(), Sentence> {
        self.desk.forget_phone(key)
    }

    fn rename(&self, key: &str, name: &str) -> Result<(), Sentence> {
        self.desk.rename_phone(key, name)
    }

    /// The service has no screen: the window asks for the file and sends its path ([`Window::set_phone_picture`]).
    fn choose_phone_picture(&self, _key: &str) {}

    fn clear_phone_picture(&self, key: &str) -> Result<(), Sentence> {
        self.desk.set_phone_picture(key, None)
    }

    fn set_target(&self, key: &str) {
        self.desk.set_target(key);
    }

    fn run(&self, key: &str, line: &str) -> Result<(), Sentence> {
        self.desk.run(key, line)
    }

    fn stop_run(&self, id: u64) {
        self.desk.stop_run(id);
    }

    fn runs(&self) -> Vec<RunItem> {
        self.runs_for(self.desk.target().as_deref())
    }

    fn clear_runs(&self) {
        self.desk.clear_runs();
    }

    fn console(&self) -> Vec<ConsoleItem> {
        view::console_items(self.desk.console())
    }

    fn clear_console(&self) {
        self.desk.clear_console();
    }

    fn logcat(&self) -> Option<String> {
        self.desk.logcat()
    }

    fn set_logcat(&self, key: Option<String>) -> Result<(), Sentence> {
        self.desk.set_logcat(key)
    }

    fn log(&self) -> Vec<ConsoleItem> {
        view::console_items(self.desk.log())
    }

    fn clear_log(&self) {
        self.desk.clear_log();
    }

    fn nearby(&self) -> Vec<NearbyItem> {
        view::nearby_items(self.desk.nearby())
    }

    fn add_nearby(&self, key: &str) -> Result<(), Sentence> {
        self.desk.add_found(key).map(|_| ())
    }

    fn host_on(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.is_running())
    }

    fn set_host(&self, on: bool) -> Result<(), Sentence> {
        let owner = self
            .owner
            .as_ref()
            .ok_or(sentence!("This window does not host."))?;
        // Kept first: a host turned off in an emergency stays off even if what follows fails.
        owner.set_turned_off(!on)?;
        if on {
            start_host(owner, &self.desk)?;
        } else {
            owner.stop();
            self.desk.endpoint_changed();
        }
        self.desk.say(
            Tone::Info,
            if on {
                sentence!(
                    "This computer's host is on: devices beside it can pair, paired ones run commands here"
                )
            } else {
                sentence!("This computer's host is off")
            },
        );
        Ok(())
    }

    fn endpoints(&self) -> Vec<String> {
        self.owner
            .as_ref()
            .map(|owner| owner.endpoints().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    }

    fn connect_code(&self) -> Option<String> {
        self.owner.as_ref()?.connect_code()
    }

    fn network(&self) -> Option<NetworkChoices> {
        Some(view::network_choices(self.desk.settings()))
    }

    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, Sentence> {
        let choices = view::chosen_network(choices)?;
        let Some(owner) = &self.owner else {
            // Nothing hosts here: the choice is kept for what goes out to the phones.
            choices.save(self.desk.settings())?;
            self.desk.endpoint_changed();
            return Ok(false);
        };
        // The phones are reached from the host's endpoint: they let go of the old one, and take the new one.
        let restarted = owner.set_network(&choices, || self.desk.endpoint_changed())?;
        if restarted {
            self.desk.say(
                Tone::Info,
                sentence!("This computer's host started again on the network you chose"),
            );
        }
        Ok(restarted)
    }

    fn guests(&self) -> Vec<DeviceRow> {
        self.permissions().map_or_else(
            |_| Vec::new(),
            |permissions| {
                view::device_rows(permissions, &sentence!("Until unpaired"), |key| {
                    key.to_string()[..8].to_owned()
                })
            },
        )
    }

    fn unpair_guest(&self, device: &DeviceId) -> Result<(), Sentence> {
        view::revoke_device(self.permissions()?, device)
    }

    fn revoke_service(&self, device: &DeviceId, service: &str) -> Result<(), Sentence> {
        view::revoke_service(self.permissions()?, device, service)
    }

    fn guest_requests(&self) -> Vec<DeviceRequest> {
        self.permissions()
            .map(view::device_requests)
            .unwrap_or_default()
    }

    fn answer_guest(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        view::answer_pairing(self.permissions()?, device, sequence)
    }
}
