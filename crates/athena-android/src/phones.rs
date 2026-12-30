//! The other phones this phone reaches: a [`Desk`] that shares this phone's key, profile and settings with its owner, and
//! speaks ADB itself (a phone has no `adb` program, and leaves no port open that another app could use). The Connect page's
//! Other devices card and the Activity page's Terminal tab speak to it through [`DesktopBackend`]; what only a computer's own
//! pages ask (its profile, its look) is answered from the owner, as the phone's own pages answer it.
use crate::{java, own_profile, phone_name, refresh_card};
use athena_api::{Sentence, sentence};
use athena_app::{
    desk::Desk,
    owner::Owner,
    profile::{self, Profile},
};
use athena_ui::{
    Accent, Appearance, Face,
    desktop::{Called, ConsoleItem, DesktopBackend, NearbyItem, PhoneItem, RunItem},
};
use athena_view as view;
use std::sync::{Arc, OnceLock};

/// The runtime the desk's work runs on: connecting, the commands, the log. Made once, for the life of the process.
pub(crate) fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        // One worker: a second one is woken for every packet to share work that one does easily, which only costs
        // wakeups (battery) on an idle phone.
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .thread_name("athena-desk")
            .build()
            .expect("a runtime for reaching other phones")
    })
}

pub(crate) struct PhoneDesk {
    desk: Desk,
    owner: Arc<Owner>,
    activity: Arc<java::Activity>,
}

impl PhoneDesk {
    pub(crate) fn desk(&self) -> &Desk {
        &self.desk
    }

    /// The desk kept beside `owner`, in the same folder.
    pub(crate) fn open(
        owner: Arc<Owner>,
        activity: Arc<java::Activity>,
    ) -> Result<PhoneDesk, Sentence> {
        let desk = Desk::open_sharing(
            owner.home(),
            runtime().handle().clone(),
            owner.shared_settings(),
            Some(phone_name()),
        )?;
        // While the host runs, other phones are reached from its endpoint: one key is one endpoint to the relay, where two
        // would push each other out.
        let host = Arc::downgrade(&owner);
        desk.share_endpoint(move || {
            (host.upgrade()?.endpoint()).or_else(crate::connections::endpoint)
        });
        // With the screen off nobody reads the list: the paired devices are followed again when it comes on.
        desk.follow_while_awake(owner.sleeping());
        // A phone that was connected comes back by itself when it is reachable again, as Peersus devices do.
        desk.keep_connected();
        Ok(PhoneDesk {
            desk,
            owner,
            activity,
        })
    }

    /// The host started or stopped: other phones are reached from the endpoint there is now.
    pub(crate) fn endpoint_changed(&self) {
        self.desk.endpoint_changed();
    }

    /// This phone was given a new identity: the desk takes the new key, and every phone it reached must allow it again.
    pub(crate) fn identity_replaced(&self) {
        if let Err(error) = self.desk.identity_replaced() {
            log::error!("desk: {error}");
        }
    }
}

impl DesktopBackend for PhoneDesk {
    fn identity(&self) -> String {
        self.desk.identity()
    }

    fn appearance(&self) -> Appearance {
        self.owner
            .settings()
            .get("appearance")
            .and_then(|id| Appearance::from_id(&id))
            .unwrap_or_default()
    }

    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.owner.settings().set("appearance", &appearance.id())
    }

    fn accent(&self) -> Accent {
        self.owner
            .settings()
            .get("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }

    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.owner.settings().set("accent", &accent.id())
    }

    fn preference(&self, name: &str) -> Option<String> {
        self.owner.settings().get(&format!("ui.{name}"))
    }

    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.owner.settings().set(&format!("ui.{name}"), value)
    }

    fn open_url(&self, url: &str) -> Result<(), Sentence> {
        self.activity.open_url(url)
    }

    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.desk.changes()
    }

    fn called(&self) -> Option<Called> {
        crate::announce::called()
    }

    fn profile_name(&self) -> String {
        own_profile(&self.owner).name
    }

    fn profile_face(&self) -> Option<Face> {
        Face::new(profile::SIDE, own_profile(&self.owner).picture?)
    }

    fn set_profile_name(&self, name: &str) -> Result<(), Sentence> {
        Profile::set_name(self.owner.home(), name)?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn choose_profile_picture(&self) {
        if let Err(error) = self.activity.pick_picture() {
            log::error!("picture: {error}");
        }
    }

    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        Profile::clear_picture(self.owner.home())?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn reset_identity(&self) -> Result<(), Sentence> {
        Err(sentence!(
            "This phone's identity is made new on its Identity card."
        ))
    }

    fn phones(&self) -> Vec<PhoneItem> {
        view::phone_items(&self.desk)
    }

    fn add_phone(&self, code: &str) -> Result<(), Sentence> {
        if code.trim().split('@').next() == Some(self.owner.identity().to_string().as_str()) {
            return Err(sentence!(
                "That is this phone's own connect code: add the other phone's."
            ));
        }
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
        self.desk.forget_phone(key)?;
        if let Ok(device) = key.parse() {
            (self.owner.permissions().forget_app_links(&device)).map_err(Sentence::quoted)?;
        }
        Ok(())
    }

    fn rename(&self, key: &str, name: &str) -> Result<(), Sentence> {
        self.desk.rename_phone(key, name)
    }

    /// Pictures of other phones are chosen on a computer; the phone's card does not offer it.
    fn choose_phone_picture(&self, _key: &str) {}

    fn clear_phone_picture(&self, key: &str) -> Result<(), Sentence> {
        self.desk.clear_phone_picture(key)
    }

    fn set_target(&self, key: &str) {
        self.desk.set_target(key);
    }

    fn terminal(&self, key: &str, _serial: &str, io: athena_ui::desktop::TerminalIo) -> bool {
        let Some(link) = self
            .desk
            .open_shell(key)
            .or_else(|| self.desk.open_direct(key))
        else {
            return false;
        };
        // Empty command is the remote login shell (or the Android shell selected by adbd).
        let command = io.session.unwrap_or_default();
        runtime().spawn(async move {
            let result = async {
                if io.keys.is_closed() {
                    return Ok(None);
                }
                if !link.is_shell() {
                    let stream = link.open().await?;
                    return athena_adb::exec::terminal(
                        stream, &command, io.size, io.keys, io.output,
                    )
                    .await
                    .map_err(Sentence::quoted);
                }
                let (tx, rx) = link.open_bi().await?;
                if io.keys.is_closed() {
                    return Ok(None);
                }
                athena_net::shell::terminal(
                    tx,
                    rx,
                    &command,
                    "xterm-256color",
                    io.size,
                    io.keys,
                    io.output,
                )
                .await
            }
            .await;
            (io.finish)(result);
        });
        true
    }

    fn has_own_terminal(&self) -> bool {
        true
    }

    /// Through this phone's own `adbd`, as another device's terminal is: with the shell's rights, not this app's few.
    fn own_terminal(&self, io: athena_ui::desktop::TerminalIo) -> bool {
        let owner = self.owner.clone();
        runtime().spawn(async move {
            let result = async {
                let (address, key) = owner.own_adb().await.ok_or(sentence!("This phone's own terminal needs Wireless debugging on and paired once: Connect, Privileged service."))?;
                let (here, there) = tokio::io::duplex(64 * 1024);
                let command = io.session.unwrap_or_default();
                tokio::select! {
                    biased;
                    ended = athena_adb::exec::terminal(here, &command, io.size, io.keys, io.output) => {
                        ended.map_err(Sentence::quoted)
                    }
                    ended = athena_adb::speak_for(there, address, key) => Err(match ended {
                        Ok(()) => sentence!("this phone's ADB closed the terminal"),
                        Err(error) => Sentence::quoted(error),
                    }),
                }
            }
            .await;
            (io.finish)(result);
        });
        true
    }

    fn run(&self, key: &str, line: &str) -> Result<(), Sentence> {
        self.desk.run(key, line)
    }

    fn stop_run(&self, id: u64) {
        self.desk.stop_run(id);
    }

    fn runs(&self) -> Vec<RunItem> {
        view::run_items(self.desk.runs())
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
}
