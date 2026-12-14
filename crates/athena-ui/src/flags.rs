//! The yes-or-no choices a person keeps about how this phone behaves. Each has a name that is kept on disk and never changes
//! once released, the words the person reads and the value it has until it is chosen.

/// One choice, on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    /// Keep the host running when the window is closed, with a notification the system requires for that.
    KeepAlive,
    /// Switch the host on again when the phone has started.
    StartOnBoot,
    /// Try the paired wireless debugging service at boot, without turning debugging on.
    ServiceOnBoot,
}

impl Flag {
    pub const ALL: [Flag; 3] = [Flag::KeepAlive, Flag::StartOnBoot, Flag::ServiceOnBoot];

    /// What is kept on disk.
    pub fn id(self) -> &'static str {
        match self {
            Flag::KeepAlive => "keep_alive",
            Flag::StartOnBoot => "start_on_boot",
            Flag::ServiceOnBoot => "service_on_boot",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Flag::KeepAlive => "Keep running in the background",
            Flag::StartOnBoot => "Start when the phone starts",
            Flag::ServiceOnBoot => "Start the privileged service when the phone starts",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Flag::KeepAlive => {
                "While the host is on, the phone keeps it running after you close the window and shows a notification for it. If notifications are blocked the system hides that one, and the host still runs."
            }
            Flag::StartOnBoot => {
                "Turns the host on after a restart, so the computers you allowed can reach the phone without opening Athena. It needs the choice above."
            }
            Flag::ServiceOnBoot => {
                "After a restart, tries to start the privileged service if this phone is paired, connected to Wi-Fi and Wireless debugging is already on. Athena won’t turn debugging on."
            }
        }
    }

    /// The value until the person chooses.
    pub fn default(self) -> bool {
        match self {
            Flag::KeepAlive => true,
            Flag::StartOnBoot => false,
            Flag::ServiceOnBoot => false,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|flag| flag.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flag_is_found_again_by_the_name_it_is_kept_under_and_names_are_distinct() {
        for flag in Flag::ALL {
            assert_eq!(Flag::from_id(flag.id()), Some(flag));
        }
        let mut ids: Vec<_> = Flag::ALL.iter().map(|flag| flag.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Flag::ALL.len());
        assert_eq!(Flag::from_id("host"), None);
    }

    #[test]
    fn the_words_are_there_for_every_flag() {
        for flag in Flag::ALL {
            assert!(!flag.title().is_empty() && !flag.help().is_empty());
        }
    }
}
