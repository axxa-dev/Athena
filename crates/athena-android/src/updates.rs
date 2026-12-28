//! A newer Athena on a phone: Android installs it, and asks its person. One that a store brought is brought by it again.
use crate::{java::Activity, phones};
use athena_api::{Sentence, sentence};
use athena_app::{
    owner::Owner,
    updates::{Place, Updates},
};
use std::sync::{Arc, Mutex, OnceLock};

/// Said when the bundle for a store is built.
const OF_A_STORE: bool = option_env!("ATHENA_STORE").is_some();

static UPDATES: OnceLock<Arc<Updates>> = OnceLock::new();
/// The window that is open now, which speaks with Android.
static ACTIVITY: Mutex<Option<Arc<Activity>>> = Mutex::new(None);

/// Those of this process, from its first window on.
pub fn shared(owner: &Arc<Owner>, activity: &Arc<Activity>) -> Arc<Updates> {
    *ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()) = Some(activity.clone());
    let open = || {
        let place = if OF_A_STORE {
            Place::Elsewhere(sentence!("Google Play keeps Athena up to date."))
        } else {
            Place::Package(Box::new(|file| {
                let open = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let open = open.ok_or(sentence!("Open Athena to install it."))?;
                open.install(file)
            }))
        };
        let (settings, changed) = (owner.shared_settings(), owner.clone());
        let updates = Updates::open(owner.home(), settings, place, move || {
            changed.permissions().touch()
        });
        let updates = Arc::new(updates);
        match athena_net::web::Https::new() {
            Ok(web) => {
                phones::runtime().spawn(updates.clone().follow(web));
            }
            Err(error) => log::error!("web: {error}"),
        }
        updates
    };
    UPDATES.get_or_init(open).clone()
}

/// Android did not install it, for this reason or because its person did not want it now.
pub fn refused(why: Option<Sentence>) {
    if let Some(updates) = UPDATES.get() {
        updates.refused(why);
    }
}
