//! Files from the web: what Athena's own repository publishes for everybody. Nothing of the person's or of their devices is
//! sent with a request, and a server that names another one is followed only to where GitHub keeps the files of a release.
use athena_api::Sentence;
use iroh::tls::{CaTlsConfig, default_provider};
use std::{future::Future, io::Write, time::Duration};

/// How long a server may take until a file is here.
const LONGEST: Duration = Duration::from_secs(60);
/// The same for a file that is saved, and how long nothing of it may come.
const LONGEST_SAVED: Duration = Duration::from_secs(3 * 3600);
const SILENT: Duration = Duration::from_secs(30);
/// Where GitHub sends whoever wants a file of a release.
const FILES: &str = ".githubusercontent.com";

/// Why a file did not come.
#[derive(Debug)]
pub enum NotFetched {
    /// There is none at that address.
    Missing,
    /// The server does not want to be asked for so long.
    Busy(Duration),
    /// It is larger than what was asked for may be.
    TooLarge,
    /// The server did not answer, or not with a file: what was said of that.
    Failed(String),
}

/// Where files come from.
pub trait Web: Send + Sync {
    /// The file at `address`, of at most `most` bytes.
    fn get(
        &self,
        address: &str,
        most: usize,
    ) -> impl Future<Output = Result<Vec<u8>, NotFetched>> + Send;
    /// The same into `to`, for one that may be large. `came` hears how much is here, and how much there is where the
    /// server says so.
    fn save(
        &self,
        address: &str,
        most: u64,
        to: &mut (impl Write + Send),
        came: &(dyn Fn(u64, Option<u64>) + Sync),
    ) -> impl Future<Output = Result<(), NotFetched>> + Send {
        async move {
            let file = self.get(address, most as usize).await?;
            let written = to.write_all(&file);
            written.map_err(|error| NotFetched::Failed(error.to_string()))?;
            came(file.len() as u64, Some(file.len() as u64));
            Ok(())
        }
    }
}

/// The web itself, over HTTPS only.
#[derive(Clone)]
pub struct Https(reqwest::Client);

impl Https {
    pub fn new() -> Result<Self, Sentence> {
        // The certificates that come with the program, as on Android nothing else can be asked without its Java side.
        let tls = CaTlsConfig::embedded()
            .client_config(default_provider())
            .map_err(Sentence::quoted)?;
        reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::custom(|to| {
                let of_a_release = to
                    .url()
                    .host_str()
                    .is_some_and(|host| host.ends_with(FILES));
                match of_a_release && to.previous().len() < 4 {
                    true => to.follow(),
                    false => to.stop(),
                }
            }))
            .user_agent(concat!("Athena/", env!("CARGO_PKG_VERSION")))
            .timeout(LONGEST)
            .read_timeout(SILENT)
            .build()
            .map(Self)
            .map_err(Sentence::quoted)
    }
}

/// What reqwest says is only where it went wrong: the reason is under that.
fn failed(error: reqwest::Error) -> NotFetched {
    let mut said = error.to_string();
    let mut under = std::error::Error::source(&error);
    while let Some(why) = under {
        said = why.to_string();
        under = why.source();
    }
    NotFetched::Failed(said)
}
/// The answer of a server, if it is a file.
async fn answer(asked: reqwest::RequestBuilder) -> Result<reqwest::Response, NotFetched> {
    let answer = asked.send().await.map_err(failed)?;
    match answer.status().as_u16() {
        200 => Ok(answer),
        404 => Err(NotFetched::Missing),
        403 | 429 => {
            let wait = answer.headers().get("retry-after");
            let wait = wait.and_then(|wait| wait.to_str().ok()?.parse().ok());
            Err(NotFetched::Busy(Duration::from_secs(wait.unwrap_or(600))))
        }
        status => Err(NotFetched::Failed(format!("HTTP {status}"))),
    }
}

impl Web for Https {
    async fn get(&self, address: &str, most: usize) -> Result<Vec<u8>, NotFetched> {
        let mut answer = answer(self.0.get(address)).await?;
        let mut bytes = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(failed)? {
            if bytes.len() + part.len() > most {
                return Err(NotFetched::TooLarge);
            }
            bytes.extend_from_slice(&part);
        }
        Ok(bytes)
    }
    async fn save(
        &self,
        address: &str,
        most: u64,
        to: &mut (impl Write + Send),
        came: &(dyn Fn(u64, Option<u64>) + Sync),
    ) -> Result<(), NotFetched> {
        let mut answer = answer(self.0.get(address).timeout(LONGEST_SAVED)).await?;
        let all = answer.content_length();
        let mut here = 0;
        while let Some(part) = answer.chunk().await.map_err(failed)? {
            here += part.len() as u64;
            if here > most {
                return Err(NotFetched::TooLarge);
            }
            to.write_all(&part)
                .map_err(|error| NotFetched::Failed(error.to_string()))?;
            came(here, all);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It asks the real web: `cargo test -p athena-net the_web -- --ignored`.
    #[tokio::test]
    #[ignore = "needs the web"]
    async fn the_web_gives_a_file_and_says_why_it_does_not() {
        let web = Https::new().unwrap();
        let file =
            |name: &str| format!("https://raw.githubusercontent.com/github/gitignore/{name}");
        let text = web
            .get(&file("main/Rust.gitignore"), 64 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8(text).unwrap().contains("target"));
        let none = web.get(&file("main/no-such-file"), 1024).await;
        assert!(matches!(none, Err(NotFetched::Missing)), "{none:?}");
        let small = web.get(&file("main/Rust.gitignore"), 10).await;
        assert!(matches!(small, Err(NotFetched::TooLarge)), "{small:?}");
        let plain = web.get("http://example.com/", 1024).await;
        assert!(matches!(plain, Err(NotFetched::Failed(_))), "{plain:?}");
        let nobody = web.get("https://nobody.invalid/", 1024).await;
        assert!(matches!(nobody, Err(NotFetched::Failed(_))), "{nobody:?}");
        // A file of a release is somewhere else, where it is followed to; another server is not.
        let release =
            "https://github.com/cli/cli/releases/download/v2.40.0/gh_2.40.0_checksums.txt";
        let mut saved = Vec::new();
        let told = std::sync::Mutex::new(None);
        let came = |here, all| *told.lock().unwrap() = Some((here, all));
        web.save(release, 64 * 1024, &mut saved, &came)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&saved).contains("linux_amd64.tar.gz"));
        let all = saved.len() as u64;
        assert_eq!(*told.lock().unwrap(), Some((all, Some(all))));
        let away = web.get("https://github.com/cli/cli/wiki/", 1 << 20).await;
        assert!(!matches!(&away, Err(NotFetched::TooLarge)), "{away:?}");
        let moved = web
            .get("https://github.com/rust-lang/rust.git", 1 << 20)
            .await;
        assert!(matches!(moved, Err(NotFetched::Failed(_))), "{moved:?}");
    }
}
