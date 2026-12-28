//! `athena extension`: the extensions of this computer, from a terminal. The window is what runs them.
use athena_app::{
    extensions::{self, Deed, End, Extensions, Installed, Offer, Whose},
    phones::{Phone, Phones},
};
use athena_plugin_api::{
    Kind,
    file::Extension,
    folder,
    manifest::{Grant, Right},
};
use clap::Subcommand;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Action {
    /// What is installed, and what each may do.
    List,
    /// What a file is, what it adds and what it asks for. Nothing is installed.
    Show {
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
    /// Install the file of an extension, or another version of one that is here. It may do nothing until `allow` says so.
    Add {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// That you read its licence and its notice, and agree. `athena extension show FILE` prints them, and this with them.
        #[arg(long = "agree", value_name = "DIGEST")]
        agreed: Option<String>,
    },
    /// Give an extension a right it asks for, on one device. It holds from the next command on.
    Allow {
        #[arg(value_name = "ID")]
        id: String,
        /// As `athena extension show` names it.
        #[arg(value_name = "RIGHT")]
        right: String,
        /// The device by its name, or `here` for this computer.
        #[arg(long, value_name = "DEVICE")]
        on: String,
        /// Ask each time, and show the command first.
        #[arg(long)]
        ask: bool,
    },
    /// Take a right back, or all of them. The next command is refused.
    Deny {
        #[arg(value_name = "ID")]
        id: String,
        /// Only this one.
        #[arg(value_name = "RIGHT", requires = "on")]
        right: Option<String>,
        /// The device by its name, or `here` for this computer.
        #[arg(long, value_name = "DEVICE", requires = "right")]
        on: Option<String>,
    },
    /// What the extensions did: each command, where and when, and what came of it.
    Did,
    /// Let go of an extension, and of everything it kept.
    Remove {
        #[arg(value_name = "ID")]
        id: String,
    },
    /// For whoever makes one: put a module together with its extension.toml, languages/ and picture.png.
    Pack {
        /// Where those are.
        #[arg(value_name = "FOLDER")]
        folder: PathBuf,
        /// The WebAssembly the extension was compiled to.
        #[arg(value_name = "MODULE")]
        module: PathBuf,
        /// What to write. Without it, the extension's id and `.wasm`, here.
        #[arg(long, short, value_name = "FILE")]
        out: Option<PathBuf>,
    },
}

/// What an extension is, a line at a time.
fn told(extension: &Extension) -> Vec<String> {
    let manifest = &extension.manifest;
    let mut lines = vec![
        format!("{}  {}  {}", manifest.id, manifest.version, manifest.name),
        format!("    {}", manifest.summary),
    ];
    let kinds = |kinds: &[Kind]| {
        let kind = |kind: &Kind| match kind {
            Kind::Phone => "phones",
            Kind::Computer => "computers",
        };
        let kinds: Vec<_> = kinds.iter().map(kind).collect();
        kinds.join(" and ")
    };
    for page in &manifest.pages {
        lines.push(match &page.kinds[..] {
            [] => format!("    page   {}", page.title),
            on => format!("    page   {}, for {}", page.title, kinds(on)),
        });
    }
    for wish in &manifest.rights {
        let everything = match wish.right.is_all() {
            true => "  (anything at all)",
            false => "",
        };
        let only = match &wish.kinds[..] {
            [] => String::new(),
            on => format!(", for {}", kinds(on)),
        };
        lines.push(format!("    right  {}{only}: {}", wish.id, wish.why));
        let Right::Run(commands) = &wish.right;
        lines.extend(
            commands
                .iter()
                .map(|command| format!("           {command}{everything}")),
        );
    }
    lines
}

/// What a person reads before they install it, and how they say that they did.
fn to_read(offer: &Offer, file: &Path) -> Vec<String> {
    let manifest = &offer.extension.manifest;
    let (licence, notice) = (&manifest.licence, &manifest.notice);
    vec![
        String::new(),
        format!("Licence: {}  {}", licence.name, licence.link),
        format!("    {}", licence.explains),
        format!("    {}", licence.changes),
        "Notice".to_owned(),
        format!("    {}", notice.explains),
        format!("    {}", notice.changes),
        String::new(),
        "Nobody but whoever made it vouches for it. Installing it allows it nothing.".to_owned(),
        "If you agree to the licence and the notice:".to_owned(),
        format!(
            "    athena extension add {} --agree {}",
            file.display(),
            offer.digest
        ),
    ]
}

/// The key of a device by its name. None is this computer.
fn device(home: &Path, name: &str) -> Result<Option<Phone>, String> {
    Ok(match name {
        "here" => None,
        name => Some(Phones::new(home).find(name)?),
    })
}

/// Does it. What is said is a line each.
pub fn run(home: &Path, action: Action) -> Result<Vec<String>, String> {
    let here = Extensions::open(home);
    let named = |key: Option<&str>| match key {
        None => "here".to_owned(),
        Some(key) => Phones::new(home)
            .get(key)
            .map_or_else(|_| key.to_owned(), |phone| phone.name),
    };
    let given = |one: &Installed| {
        let mut lines = Vec::new();
        for key in one.devices() {
            for wish in &one.extension.manifest.rights {
                let how = match one.grant(key, &wish.id) {
                    None => continue,
                    Some(Grant::Ask) => "asks",
                    Some(Grant::Always) => "may",
                };
                lines.push(format!("    {how:<5}  {} on {}", wish.id, named(key)));
            }
        }
        if lines.is_empty() && !one.extension.manifest.rights.is_empty() {
            lines.push("    may do nothing".to_owned());
        }
        lines
    };
    Ok(match action {
        Action::List => {
            let list = here.list();
            let whole = list
                .extensions
                .iter()
                .flat_map(|one| [told(&one.extension), given(one)].concat());
            let broken = list.broken.iter().map(|(id, why)| format!("{id}  {why}"));
            whole.chain(broken).collect()
        }
        Action::Show { file } => {
            let offer = here.offer_file(&file)?;
            [told(&offer.extension), to_read(&offer, &file)].concat()
        }
        Action::Add { file, agreed } => {
            let offer = here.offer_file(&file)?;
            let Some(agreed) = agreed else {
                let whole = [told(&offer.extension), to_read(&offer, &file)].concat();
                return Err(format!(
                    "nothing is installed yet. Read this first.\n\n{}",
                    whole.join("\n")
                ));
            };
            here.install(&offer, &agreed)?;
            let mut lines = told(&offer.extension);
            if let Some(before) = &offer.instead_of {
                lines.push(format!(
                    "    instead of version {}",
                    before.extension.manifest.version
                ));
            }
            lines.push("    may do nothing until you allow it".to_owned());
            lines
        }
        Action::Allow { id, right, on, ask } => {
            let phone = device(home, &on)?;
            let key = phone.as_ref().map(|phone| phone.key.as_str());
            let (grant, how) = match ask {
                true => (Grant::Ask, "asks before"),
                false => (Grant::Always, "may use"),
            };
            here.allow(&id, &right, key, Some(grant))?;
            vec![format!("{id} {how} {right} on {}", named(key))]
        }
        Action::Deny { id, right, on } => match right.zip(on) {
            Some((right, on)) => {
                let phone = device(home, &on)?;
                let key = phone.as_ref().map(|phone| phone.key.as_str());
                here.allow(&id, &right, key, None)?;
                vec![format!(
                    "{id} may not use {right} on {} any more",
                    named(key)
                )]
            }
            None => {
                here.take_back(Whose::Extension(&id))?;
                vec![format!("{id} may do nothing any more")]
            }
        },
        Action::Did => {
            let line = |deed: Deed| {
                let end = match deed.end {
                    End::Ran(Some(code)) => format!("ended with {code}"),
                    End::Ran(None) => "ended".to_owned(),
                    End::Failed => "did not run".to_owned(),
                    End::Refused => "you refused".to_owned(),
                };
                let on = deed.device.map_or("here".to_owned(), |_| deed.on);
                format!(
                    "{}  {}  on {on}  {end}  {}",
                    athena_app::ago(deed.at),
                    deed.extension,
                    deed.command
                )
            };
            here.deeds().into_iter().map(line).collect()
        }
        Action::Remove { id } => {
            here.remove(&id)?;
            vec![format!("removed {id}")]
        }
        Action::Pack {
            folder,
            module,
            out,
        } => {
            let module = extensions::read(&module)
                .map_err(|error| format!("{}: {error}", module.display()))?;
            let file = folder::file_of(&folder, &module)?;
            let offer = here.offer(file.clone())?;
            let out = out.unwrap_or_else(|| format!("{}.wasm", offer.extension.manifest.id).into());
            std::fs::write(&out, &file).map_err(|error| format!("{}: {error}", out.display()))?;
            let mut lines = told(&offer.extension);
            lines.push(format!("wrote {} ({} bytes)", out.display(), file.len()));
            lines
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "extension = 1\nid = \"com.example.a\"\nname = \"Trial\"\nversion = \"1.0.0\"\n\
        summary = \"Tries it.\"\nauthor = \"A\"\n\
        [licence]\nname = \"MIT\"\nlink = \"https://example.com/mit\"\nexplains = \"Do as you like.\"\nchanges = \"Nothing.\"\n\
        [notice]\nexplains = \"It looks at the disk.\"\nchanges = \"Nothing.\"\n\
        [[page]]\nid = \"a\"\ntitle = \"Trial\"\nfor = [\"phone\", \"computer\"]\n\
        [[right]]\nid = \"disk\"\nname = \"device.run\"\ncommands = [\"df -k {any}\"]\nwhy = \"To see.\"\n";

    #[test]
    fn an_extension_is_put_together_looked_at_installed_allowed_and_removed() {
        let (home, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (module, file) = (made.path().join("a.wasm"), made.path().join("made.wasm"));
        std::fs::write(&module, b"\0asm\x01\0\0\0").unwrap();
        std::fs::write(made.path().join("extension.toml"), MANIFEST).unwrap();
        let run = |action| run(home.path(), action);
        let folder = made.path().to_owned();
        let packed = run(Action::Pack {
            folder,
            module,
            out: Some(file.clone()),
        })
        .unwrap();
        assert!(packed.last().unwrap().starts_with("wrote "));

        let shown = run(Action::Show { file: file.clone() }).unwrap();
        assert_eq!(shown[2], "    page   Trial, for phones and computers");
        assert_eq!(shown[3], "    right  disk: To see.");
        assert_eq!(shown[4], "           df -k {any}  (anything at all)");
        assert!(shown.contains(&"    It looks at the disk.".to_owned()));
        assert_eq!(run(Action::List).unwrap(), [""; 0]);

        // What is printed for whoever agrees is what installs it, and nothing else does.
        let add = |agreed: Option<&str>| {
            run(Action::Add {
                file: file.clone(),
                agreed: agreed.map(str::to_owned),
            })
        };
        let told = add(None).unwrap_err();
        assert!(told.contains("Do as you like.") && told.contains("--agree "));
        assert!(add(Some("yes")).is_err());
        assert_eq!(run(Action::List).unwrap(), [""; 0]);
        let digest = shown.last().unwrap().rsplit(' ').next().unwrap();
        add(Some(digest)).unwrap();
        let state = || run(Action::List).unwrap().last().unwrap().clone();
        assert_eq!(state(), "    may do nothing");

        let id = "com.example.a".to_owned();
        let allow = |right: &str, on: &str, ask| {
            run(Action::Allow {
                id: id.clone(),
                right: right.into(),
                on: on.into(),
                ask,
            })
        };
        allow("disk", "here", true).unwrap();
        assert_eq!(state(), "    asks   disk on here");
        allow("disk", "here", false).unwrap();
        assert_eq!(state(), "    may    disk on here");
        assert_eq!(
            allow("everything", "here", false).unwrap_err(),
            "Trial does not ask for everything."
        );
        assert!(allow("disk", "nobody", false).is_err());
        run(Action::Deny {
            id: id.clone(),
            right: Some("disk".into()),
            on: Some("here".into()),
        })
        .unwrap();
        assert_eq!(state(), "    may do nothing");
        // Installed again it has nothing, whatever the last one had.
        allow("disk", "here", false).unwrap();
        let again = add(Some(digest)).unwrap();
        assert!(again.contains(&"    instead of version 1.0.0".to_owned()));
        assert_eq!(state(), "    may do nothing");
        allow("disk", "here", false).unwrap();
        run(Action::Deny {
            id: id.clone(),
            right: None,
            on: None,
        })
        .unwrap();
        assert_eq!(state(), "    may do nothing");
        assert_eq!(run(Action::Did).unwrap(), [""; 0]);

        assert_eq!(
            run(Action::Remove { id: id.clone() }).unwrap(),
            ["removed com.example.a"]
        );
        assert_eq!(
            run(Action::Remove { id }).unwrap_err(),
            "No extension is called com.example.a."
        );
    }
}
