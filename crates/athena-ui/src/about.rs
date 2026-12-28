//! What the About page says, as data, so that it can be checked: the projects Athena stands on, with what each does for it,
//! its licence and where to find it, the notices those licences ask for, the project's own notice and the risks of what
//! Athena does. The page only draws this. Laid out as Peersus's About, with Athena's own facts.
use athena_api::languages::title;

/// One project Athena stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credit {
    /// Its name, as its authors write it.
    pub name: &'static str,
    /// What it does for Athena, in a line.
    pub purpose: &'static str,
    /// Its licence, as an SPDX expression.
    pub licence: &'static str,
    /// Where it lives, always an `https` address.
    pub url: &'static str,
}

/// A titled group of credits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub credits: &'static [Credit],
}

/// Athena's own licence, as the package declares it: the page can never say one thing while the package says another.
pub const APPLICATION_LICENCE: &str = env!("CARGO_PKG_LICENSE");

/// The project's notice, the `NOTICE` file at the root of the repository, word for word. Apache-2.0 section 4(d) asks anyone
/// who redistributes Athena to keep it, so it is shown in the application and read from the file, never retyped.
pub const PROJECT_NOTICE: &str = include_str!("../../../NOTICE");

/// A risk notice, not a promise of security nor a replacement for the licence.
pub const DISCLAIMER: &[&str] = &[
    title!(
        "This software is provided AS IS, without warranties or conditions of any kind, as described in sections 7 and 8 of the Apache License 2.0. To the extent permitted by applicable law, the authors and contributors are not liable for losses arising from its use."
    ),
    title!(
        "Athena gives what you allow a shell's power over this phone: a computer you approve gets this phone's ADB, and an app you allow gets the privileged service, which can install and remove apps, change permissions and settings, and read what the shell can read. Allow only computers and apps you trust, and revoke what you no longer use."
    ),
    title!(
        "Security measures reduce risk; they cannot guarantee that vulnerabilities, unauthorised access or disclosure will never happen. A compromised computer, app or extension that you allowed can do what you allowed it to do."
    ),
    title!(
        "Athena relies on third-party libraries, the operating system and, when you use it, the network between your devices. Third-party components keep their own licences, terms and notices."
    ),
    title!(
        "Nothing in this notice excludes liability that applicable law does not allow to be excluded, or limits rights that cannot legally be waived."
    ),
];

const fn credit(
    name: &'static str,
    purpose: &'static str,
    licence: &'static str,
    url: &'static str,
) -> Credit {
    Credit {
        name,
        purpose,
        licence,
        url,
    }
}

/// The projects a person would want to know of, grouped by what they do for them. Versions are not written here: they are
/// in `Cargo.lock`, and a number kept in two places is wrong in one of them.
pub const SECTIONS: &[Section] = &[
    Section {
        title: title!("Interface"),
        credits: &[credit(
            "xen-ui",
            title!("The native window, input, components and scene compositor."),
            "Apache-2.0",
            "https://github.com/axxa-dev/Xen",
        )],
    },
    Section {
        title: title!("Rendering"),
        credits: &[
            credit(
                "harfrust",
                title!(
                    "Shapes the text in the window: which glyph each letter becomes and where it sits."
                ),
                "MIT",
                "https://github.com/harfbuzz/harfrust",
            ),
            credit(
                "read-fonts",
                title!(
                    "Reads font files: the application's own typeface and the fonts installed on the device, for letters it lacks."
                ),
                "MIT OR Apache-2.0",
                "https://github.com/googlefonts/fontations",
            ),
            credit(
                "tiny-skia",
                title!("Rasterises vector shapes in the window."),
                "BSD-3-Clause",
                "https://github.com/RazrFalcon/tiny-skia",
            ),
        ],
    },
    Section {
        title: title!("Network"),
        credits: &[
            credit(
                "iroh",
                title!(
                    "The encrypted connection between a computer you allowed and this phone, over any network."
                ),
                "MIT OR Apache-2.0",
                "https://github.com/n0-computer/iroh",
            ),
            credit(
                "netwatch",
                title!(
                    "Notices when the phone's networks change. A local copy keeps the unmaintained chrono out of the build."
                ),
                "MIT OR Apache-2.0",
                "https://github.com/n0-computer/net-tools",
            ),
            credit(
                "rustls",
                title!("The encryption of those connections."),
                "Apache-2.0 OR ISC OR MIT",
                "https://github.com/rustls/rustls",
            ),
            credit(
                "ring",
                title!("The cryptographic building blocks under rustls."),
                "Apache-2.0 AND ISC",
                "https://github.com/briansmith/ring",
            ),
        ],
    },
    Section {
        title: title!("Engine"),
        credits: &[
            credit(
                "wasmi",
                title!("The interpreter that extensions run in, apart from everything else."),
                "MIT OR Apache-2.0",
                "https://github.com/wasmi-labs/wasmi",
            ),
            credit(
                "Tokio",
                title!(
                    "Runs the connections and the window's waiting without blocking each other."
                ),
                "MIT",
                "https://github.com/tokio-rs/tokio",
            ),
            credit(
                "Serde",
                title!(
                    "Reads and writes the saved permissions and the messages between the parts of Athena."
                ),
                "MIT OR Apache-2.0",
                "https://github.com/serde-rs/serde",
            ),
        ],
    },
    Section {
        title: title!("Compatibility"),
        credits: &[
            credit(
                "Shizuku",
                title!(
                    "Apps written for Shizuku reach Athena's privileged service through the same interface. Studied for its design; no code is copied."
                ),
                "Apache-2.0",
                "https://github.com/RikkaApps/Shizuku",
            ),
            credit(
                "Shizuku-Next",
                title!(
                    "The user services and the way they start, studied for their design; no code is copied."
                ),
                "Apache-2.0",
                "https://github.com/rushiranpise/Shizuku-Next",
            ),
            credit(
                "Stellar",
                title!(
                    "Apps written for Stellar reach the same service through its interface. Studied for its design; no code is copied."
                ),
                "MPL-2.0",
                "https://github.com/roro2239/Stellar",
            ),
        ],
    },
];

/// What the licences above ask to be said, in Athena's own words. Each is a statement about Athena as it is built.
pub const NOTICES: &[&str] = &[
    title!(
        "Everything else listed is under MIT, Apache-2.0, BSD or ISC licences, which ask that their notices travel with the software."
    ),
    title!(
        "Terminal fonts: JetBrains Mono and Fira Code, patched by Nerd Fonts v3.5.1. Both use the SIL Open Font License 1.1."
    ),
];

pub const LICENCES: &[(&str, &str)] = &[
    (
        "Attyx vtcore · MIT",
        include_str!("../../../vendor/vtcore/LICENSE"),
    ),
    (
        "JetBrains Mono · OFL",
        include_str!("../../../assets/fonts/JetBrainsMono/OFL.txt"),
    ),
    (
        "Fira Code · OFL",
        include_str!("../../../assets/fonts/FiraCode/LICENSE"),
    ),
    (
        "Nerd Fonts · Licences",
        include_str!("../../../assets/fonts/NERD-FONTS-LICENSE"),
    ),
    (
        "Newsreader · OFL",
        include_str!("../../../assets/site/display-OFL.txt"),
    ),
];

/// A text whose lines were broken at a fixed width, as a NOTICE file is, as paragraphs the page wraps to its own width: the
/// lines of one paragraph are joined by a space, and paragraphs stay apart. Every word is kept, in order.
pub fn paragraphs(text: &str) -> String {
    text.split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .split(|line| line.is_empty())
        .filter(|paragraph| !paragraph.is_empty())
        .map(|paragraph| paragraph.join(" "))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Voluntary support, apart from the credits and from everything Athena does: opening About opens nothing, only a press of
/// the button does.
pub mod support {
    use athena_api::languages::title;

    /// The creator's page, the same as Peersus's.
    pub const KO_FI_URL: &str = "https://ko-fi.com/DarkPhilosophy";
    pub const DESCRIPTION: &str = title!(
        "If Athena is useful to you, you can leave a voluntary tip. Everything Athena does stays free, with no ads, paid features or priority access."
    );
    pub const PAYMENT_NOTE: &str = title!(
        "Card payments use the creator's linked Stripe account where Ko-fi offers it; payment methods vary. Athena never handles your card details."
    );
    pub const TERMS: &str = title!(
        "A tip buys no product, service, access or reward. Processor fees may apply. No charitable tax-deductibility is promised."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the packages in `Cargo.lock`, read as text so that no parser is added for it.
    fn locked_packages() -> Vec<String> {
        include_str!("../../../Cargo.lock")
            .lines()
            .filter_map(|line| line.strip_prefix("name = \""))
            .map(|name| name.trim_end_matches('"').to_owned())
            .collect()
    }

    /// A credit for a crate names a crate that is really in the build, so that the list cannot drift from it. The
    /// compatibility credits name interfaces, not code.
    #[test]
    fn every_credited_crate_is_really_in_the_build() {
        let locked = locked_packages();
        for section in SECTIONS {
            for credit in section.credits {
                let package = match credit.name {
                    "Shizuku" | "Shizuku-Next" | "Stellar" => continue,
                    name => &name.to_ascii_lowercase(),
                };
                assert!(
                    locked.iter().any(|name| name == package),
                    "{} is credited but {package} is not in Cargo.lock",
                    credit.name
                );
            }
        }
    }

    #[test]
    fn no_project_is_credited_twice_and_every_address_is_https() {
        let mut names: Vec<_> = SECTIONS
            .iter()
            .flat_map(|section| section.credits)
            .map(|credit| credit.name)
            .collect();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
        for credit in SECTIONS.iter().flat_map(|section| section.credits) {
            assert!(credit.url.starts_with("https://"), "{}", credit.name);
            assert!(!credit.purpose.is_empty() && !credit.licence.is_empty());
        }
    }

    /// The notice shown is the file, and the licence shown is the one the package declares.
    #[test]
    fn the_notice_and_the_licence_are_the_projects_own() {
        assert!(PROJECT_NOTICE.starts_with("Athena\nCopyright "));
        assert!(PROJECT_NOTICE.contains("section 4(d)"));
        assert_eq!(APPLICATION_LICENCE, "Apache-2.0");
        assert!(NOTICES.iter().any(|notice| notice.contains("Nerd Fonts")));
    }

    #[test]
    fn a_notice_is_shown_as_paragraphs_with_every_word_kept() {
        let text = "One line\nand its end.\n\nTwo.\n";
        assert_eq!(paragraphs(text), "One line and its end.\n\nTwo.");
        let words = |t: &str| t.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(words(&paragraphs(PROJECT_NOTICE)), words(PROJECT_NOTICE));
    }
}
