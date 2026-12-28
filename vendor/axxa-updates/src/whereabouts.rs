//! Where a release is, as GitHub says it. None of that is believed: it only says where to look.
use crate::{Build, Channel, LIST, Refused, SIGNATURE};
use serde::Deserialize;

/// Which releases a person wants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Follow {
    /// Only those that are for everybody.
    Stable,
    /// Every one, as soon as it is there.
    Early,
}
impl Follow {
    /// What a build that is of this channel follows until its person says otherwise.
    pub fn of(channel: Channel) -> Self {
        if channel == Channel::Stable { Self::Stable } else { Self::Early }
    }
    fn takes(self, channel: Channel) -> bool {
        self == Self::Early || channel == Channel::Stable
    }
}

/// What to ask for: the releases of `repository`, which is `owner/name`. The answer is some hundred kilobytes.
pub fn listing(repository: &str) -> String {
    format!("https://api.github.com/repos/{repository}/releases?per_page=40")
}

#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
}

/// A release that is newer than what runs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    /// Which one it says it is.
    pub build: Build,
    /// Whether it has a list and a signature.
    pub signed: bool,
    repository: String,
}
impl Found {
    /// Where this file of it is.
    pub fn address(&self, file: &str) -> String {
        format!("https://github.com/{}/releases/download/{}/{file}", self.repository, self.build.tag())
    }
    /// Where a person reads about it.
    pub fn page(&self) -> String {
        format!("https://github.com/{}/releases/tag/{}", self.repository, self.build.tag())
    }
}

/// The newest release of what was `answer`ed that is newer than `running`, whose version it does not go behind.
pub fn newest(repository: &str, answer: &[u8], follow: Follow, running: Build) -> Result<Option<Found>, Refused> {
    let listed: Vec<Listed> = serde_json::from_slice(answer).map_err(|_| Refused::Unreadable)?;
    let newer = listed.iter().filter(|one| !one.draft).filter_map(|one| {
        let build = Build::from_tag(&one.tag_name)?;
        let after = build.number > running.number && build.version >= running.version;
        (after && follow.takes(build.channel)).then_some((build, one))
    });
    Ok(newer.max_by_key(|(build, _)| build.number).map(|(build, one)| {
        let has = |file: &str| one.assets.iter().any(|asset| asset.name == file);
        Found { build, signed: has(LIST) && has(SIGNATURE), repository: repository.to_owned() }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"[
        {"tag_name": "v0.2.0-dev.46", "draft": true, "assets": [], "body": "not yet"},
        {"tag_name": "v0.2.0-dev.45", "draft": false, "assets": [{"name": "SHA256SUMS"}, {"name": "SHA256SUMS.sig"}]},
        {"tag_name": "v0.1.0-stable.44", "draft": false, "assets": [{"name": "SHA256SUMS"}]},
        {"tag_name": "nightly", "draft": false, "assets": []},
        {"tag_name": "v0.1.0-dev.43", "draft": false, "assets": []}
    ]"#;
    fn found(follow: Follow, running: &str) -> Option<String> {
        let running = Build::parse(running).unwrap();
        let found = newest("axxa-dev/Athena", ANSWER.as_bytes(), follow, running).unwrap();
        found.map(|found| found.build.to_string())
    }

    #[test]
    fn the_newest_that_is_wanted_is_found_and_never_an_older_one() {
        assert_eq!(found(Follow::Early, "0.1.0-dev.42").as_deref(), Some("0.2.0-dev.45"));
        assert_eq!(found(Follow::Stable, "0.1.0-dev.42").as_deref(), Some("0.1.0-stable.44"));
        assert_eq!(found(Follow::Stable, "0.1.0-dev.45"), None);
        assert_eq!(found(Follow::Early, "0.2.0-dev.45"), None);
        assert_eq!(found(Follow::Stable, "0.2.0-dev.43"), None, "an older version, though it was built later");
    }

    #[test]
    fn where_it_is_is_made_of_its_name() {
        let running = Build::parse("0.1.0-dev.42").unwrap();
        let found = newest("axxa-dev/Athena", ANSWER.as_bytes(), Follow::Early, running).unwrap().unwrap();
        assert!(found.signed);
        assert_eq!(
            found.address(LIST),
            "https://github.com/axxa-dev/Athena/releases/download/v0.2.0-dev.45/SHA256SUMS"
        );
        assert_eq!(found.page(), "https://github.com/axxa-dev/Athena/releases/tag/v0.2.0-dev.45");
        let stable = newest("axxa-dev/Athena", ANSWER.as_bytes(), Follow::Stable, running).unwrap().unwrap();
        assert!(!stable.signed, "it has no signature");
        assert_eq!(newest("a/b", b"<html>", Follow::Early, running), Err(Refused::Unreadable));
    }
}
