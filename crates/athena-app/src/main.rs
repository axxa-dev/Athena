//! `athena`: control a device's ADB from anywhere, from a terminal. Everything prints to standard output; a failure is
//! one line on standard error and a nonzero exit code. The window (`athena-desktop`) does the same through the same
//! library.
//!
//! Commands that only read or edit local state open no socket. `serve`, `connect`, `caps`, `adb`, `shell` and `logcat`
//! open one endpoint, for as long as they run.
#[cfg(unix)]
mod scrollback;

#[path = "main/extension.rs"]
mod extension;
mod offer;

use athena_api::{Capability, Sentence, ServiceName};
use athena_app::{
    adb, ago,
    devices::Devices,
    failures, lifetime,
    look::{self, Looked},
    network::{Choices, Mode},
    phones::Phones,
    profile::Profile,
    session::{self, NotOpen, Step},
    settings::Settings,
    state_dir, updates,
};
use athena_core::{Lifetime, PeerKey, Principal};
use athena_net::{
    Host, Network, Permissions, bind, control, identity, peer_key, permissions::now,
    tunnel::LoopbackTarget,
};
use clap::{Parser, Subcommand};
use std::{net::SocketAddr, path::PathBuf, process::ExitCode, sync::Arc};

#[derive(Parser)]
#[command(
    name = "athena",
    version = updates::version(),
    about = "Reach your devices over any network: a terminal on a computer, as ssh gives one, and a phone's ADB"
)]
struct Cli {
    /// Where the key and permissions are kept.
    #[arg(long, global = true, value_name = "DIR")]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print this computer's identity. Give it to the device that should trust it.
    Id,
    /// Make this computer a new one: a new key, which every device must allow again. The old key is kept once beside it.
    ResetIdentity {
        /// Yes, make the new identity.
        #[arg(long)]
        yes: bool,
    },
    /// Let a device use this one. Nothing is allowed until it is granted.
    Grant {
        /// The device's key: 64 hexadecimal characters.
        peer: String,
        /// How long, as 90s, 15m, 2h or 7d.
        #[arg(long = "for", value_name = "TIME")]
        duration: Option<String>,
        /// Until revoked.
        #[arg(long)]
        always: bool,
        /// What it may use: `adb_tunnel` (this device's ADB) or `shell` (commands on this computer, as the person
        /// signed in: what `authorized_keys` gives).
        #[arg(long, value_name = "WHAT", default_value = "adb_tunnel")]
        allow: String,
    },
    /// Take back a device's access. Sessions it has open end at once.
    Revoke { peer: String },
    /// Who is let in here: the devices that may use this computer, and what each may do. The devices this computer
    /// reaches are another list: `athena devices`.
    List {
        /// For another program: one line of JSON, with those that are let in now.
        #[arg(long)]
        json: bool,
    },
    /// Be a host without a window: this computer's commands (`--shell`, a server) or an ADB port (`--adb`), for the
    /// devices it granted.
    Serve {
        /// The ADB daemon to reach, on loopback. For example 127.0.0.1:5555.
        #[arg(long, value_name = "ADDR", required_unless_present = "shell")]
        adb: Option<SocketAddr>,
        /// Run the commands of granted devices as the person who started this, as `sshd` does for `ssh host command`.
        #[arg(long, conflicts_with = "adb")]
        shell: bool,
        /// Be reachable from anywhere, whatever is chosen under Network. Without this, as chosen there (anywhere, until
        /// someone chooses this network only).
        #[arg(long)]
        internet: bool,
    },
    /// What was kept of the times Athena failed on this computer. It stays here: nothing sends it anywhere.
    Reports {
        /// Print this one, by the name it is listed with.
        name: Option<String>,
        /// Have Athena's programs watched for crashes, which keeps a minidump of one, or not. Linux; those that run take it
        /// up when they start again, or at once where their window is asked.
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"], conflicts_with = "name")]
        capture: Option<String>,
        /// Delete them all.
        #[arg(long, conflicts_with_all = ["name", "capture"])]
        forget: bool,
    },
    /// Whether there is a newer Athena.
    Update {
        /// Put it in place of this one. What runs goes on as it is until it is started again.
        #[arg(long)]
        install: bool,
    },
    /// Pages others make for your devices. Each runs apart from Athena, and does only what you allow it.
    Extension {
        #[command(subcommand)]
        action: extension::Action,
    },
    /// Programs of this computer that paired devices may be let to, each by a name and for one device at a time.
    Offer {
        #[command(subcommand)]
        action: offer::Action,
    },
    /// Connect to a device, as `ssh` does. A computer: a terminal on it, until its shell ends. A phone: a local port
    /// that forwards to its ADB, with this computer's `adb` connected to it, until Ctrl-C.
    Connect {
        /// A name, key prefix or connect code (KEY@ip:port or KEY@dns:port). A code is remembered.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// Another program's service there, by its name (`athena offer` on that device), in place of a terminal.
        #[arg(value_name = "SERVICE", requires = "stdio")]
        service: Option<ServiceName>,
        /// Carry that service over this program's input and output.
        #[arg(long, requires = "service", conflicts_with_all = ["port", "no_adb"])]
        stdio: bool,
        /// For a phone: the local port. A free one by default.
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
        /// For a phone: only open the port and print it; do not run `adb connect`.
        #[arg(long)]
        no_adb: bool,
    },
    /// Ask a device what it lets this computer do: `shell` (a computer's commands and terminal), `adb_tunnel` (a
    /// phone's ADB).
    Caps {
        /// The device: its name here, the start of its key, or its connect code.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// Run one `adb` command on a phone through Athena: `athena adb NX install app.apk`. Its output is adb's own.
    #[command(trailing_var_arg = true)]
    Adb {
        /// The device: its name here, the start of its key, or its connect code.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// What follows `adb -s <phone>`.
        #[arg(required = true, allow_hyphen_values = true)]
        args: Vec<String>,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// A shell on a device, or one command in it: `athena shell NAME`, `athena shell NAME ls`. On a computer its own
    /// shell, as `ssh` gives; on a phone `adb shell`.
    #[command(trailing_var_arg = true)]
    Shell {
        /// The device: its name here, the start of its key, or its connect code.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// The command; none opens an interactive shell.
        #[arg(allow_hyphen_values = true)]
        command: Vec<String>,
        /// Give the command nothing on its input, as `ssh -n`. Without it a pipe, file or socket here is passed on.
        #[arg(short = 'n', long)]
        no_input: bool,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// Follow a phone's log, until Ctrl-C: `athena logcat NX -s ActivityManager`.
    #[command(trailing_var_arg = true)]
    Logcat {
        /// The device: its name here, the start of its key, or its connect code.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// What follows `adb logcat`.
        #[arg(allow_hyphen_values = true)]
        args: Vec<String>,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// Show or change who this computer says it is to other devices: a name and a picture.
    Profile {
        /// The name other devices show: 1 to 40 characters on one line.
        #[arg(long)]
        name: Option<String>,
        /// A PNG or JPEG picture; its middle square is kept.
        #[arg(long, value_name = "FILE", conflicts_with = "no_picture")]
        picture: Option<PathBuf>,
        /// Show no picture.
        #[arg(long)]
        no_picture: bool,
    },
    /// The devices this computer knows: what each is, whether it lets this computer in, and when it was last reached.
    #[command(alias = "phones")]
    Devices {
        /// For another program: one line of JSON, with whether each is there.
        #[arg(long)]
        json: bool,
        /// Another such line whenever something of them is different, until the service ends.
        #[arg(long, requires = "json")]
        watch: bool,
    },
    /// Remember a device by its connect code.
    Add {
        /// The connect code the device shows (a phone on its Connect page, a server when `athena serve` starts):
        /// KEY@ip:port or KEY@dns:port. DNS names are resolved again on reconnect.
        code: String,
    },
    /// Rename a device: it is asked to take the name, and keeps it itself. It has to be paired with this one and
    /// reachable now; nothing is kept here to be sent later.
    Rename {
        /// The device: its name here, or the start of its key.
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// The new name.
        name: String,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// Forget a device.
    Forget {
        /// The device: its name here, or the start of its key.
        #[arg(value_name = "DEVICE")]
        phone: String,
    },
    /// Pair with a device: both screens show five numbers, and a person at each taps them in the same order. Only a
    /// paired device lets this computer in. A device that is reached on its own network only pairs there only.
    Pair {
        /// A name, key prefix or connect code (KEY@ip:port or KEY@dns:port).
        #[arg(value_name = "DEVICE")]
        phone: String,
        /// Reach the device beyond this network even when Network says this network only.
        #[arg(long)]
        internet: bool,
    },
    /// Unpair a device: it is told to forget this computer, and is forgotten here.
    Unpair {
        /// The device: its name here, or the start of its key.
        #[arg(value_name = "DEVICE")]
        phone: String,
    },
    /// Keep this computer a host: a service of yours that the system starts with the computer and brings back when it
    /// fails. Linux with systemd.
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Subcommand)]
enum ServiceAction {
    /// Write the service for `athena serve` with these choices and start it; again, to change what it offers.
    Install {
        /// The ADB daemon to reach, on loopback. For example 127.0.0.1:5555.
        #[arg(long, value_name = "ADDR", required_unless_present = "shell")]
        adb: Option<SocketAddr>,
        /// Run the commands of granted devices as you, as `sshd` does for `ssh host command`.
        #[arg(long, conflicts_with = "adb")]
        shell: bool,
        /// Be reachable from anywhere, whatever is chosen under Network. Without this, as chosen there (anywhere, until
        /// someone chooses this network only).
        #[arg(long)]
        internet: bool,
    },
    /// Stop the service and take it away. The key and what was granted stay.
    Remove,
    /// Whether the service runs.
    Status,
}

/// The network a command goes out on: what this computer's person chose under Network (anywhere, until they choose;
/// this network only, on the address they chose to listen on; their own relay), or, when the command asks to reach
/// further than "this network only", their own relay when they named one and the public ones otherwise. A choice
/// that cannot be read opens nothing.
fn network(home: &std::path::Path, internet: bool) -> Result<Network, String> {
    let choices = Choices::read(&Settings::open(home)?)?;
    let mode = match (internet, choices.mode) {
        (false, mode) => mode,
        (true, Mode::Lan) if choices.relay.is_some() => Mode::Relay,
        (true, Mode::Lan) => Mode::Public,
        (true, mode) => mode,
    };
    Choices { mode, ..choices }.network().map_err(String::from)
}

fn principal(peer: &str) -> Result<Principal, String> {
    Ok(Principal::peer(peer.parse::<PeerKey>()?))
}

async fn run(cli: Cli) -> Result<ExitCode, String> {
    let home = state_dir(cli.home.clone());
    // One that stays with a device keeps nothing but when it was reached, and `serve` is a service itself.
    let stays = matches!(
        cli.command,
        Command::Serve { .. }
            | Command::Connect { .. }
            | Command::Shell { .. }
            | Command::Adb { .. }
            | Command::Logcat { .. }
    );
    let before = look::kept(&home);
    let ended = obey(cli).await;
    let told = if stays || look::kept(&home) == before {
        Ok(())
    } else {
        look::again(&home)
    };
    let code = ended?;
    told.map_err(|error| format!("it is kept, but {error}"))?;
    Ok(code)
}

async fn obey(cli: Cli) -> Result<ExitCode, String> {
    let chosen_home = cli.home.clone();
    let home = state_dir(cli.home);
    match cli.command {
        Command::ResetIdentity { yes } => {
            if !yes {
                return Err(
                    "this makes a new identity that every device must allow again; add --yes to do it".into(),
                );
            }
            let key = identity::reset(&home).map_err(|e| e.to_string())?;
            println!("{}", peer_key(key.public()));
        }
        Command::Id => {
            let key = identity::load(&home).map_err(|e| e.to_string())?;
            println!("{}", peer_key(key.public()));
        }
        Command::Grant {
            peer,
            duration,
            always,
            allow,
        } => {
            let principal = principal(&peer)?;
            let capability = Capability::from_name(&allow).ok_or_else(|| {
                format!("`{allow}` is not something to allow: adb_tunnel or shell")
            })?;
            let lifetime = lifetime(always, duration.as_deref(), now())?;
            let permissions = Permissions::open(&home).map_err(|e| e.to_string())?;
            permissions
                .grant(principal.clone(), capability, lifetime)
                .map_err(|e| e.to_string())?;
            match lifetime {
                Lifetime::Always => println!("{principal} may use {capability} until revoked"),
                Lifetime::Until { unix } => {
                    println!(
                        "{principal} may use {capability} for {}s",
                        unix.saturating_sub(now())
                    )
                }
            }
        }
        Command::Revoke { peer } => {
            let principal = principal(&peer)?;
            let permissions = Permissions::open(&home).map_err(|e| e.to_string())?;
            let count = permissions
                .revoke_principal(&principal)
                .map_err(|e| e.to_string())?;
            println!("{count} grant(s) revoked for {principal}");
            if count > 0 {
                println!("a running host ends its sessions now");
            }
        }
        Command::List { json: true } => {
            let permissions = Permissions::open(&home).map_err(|e| e.to_string())?;
            println!("{}", list_json(&permissions));
        }
        Command::List { json: false } => {
            let permissions = Permissions::open(&home).map_err(|e| e.to_string())?;
            let grants = permissions.list();
            // Said beside the list, not in it: these are the devices let in here, not the ones this computer reaches.
            if grants.is_empty() {
                println!("nothing is granted");
                eprintln!(
                    "nobody is let in here. The devices this computer reaches: athena devices"
                );
            } else {
                eprintln!(
                    "let in here (may use this computer). The devices this computer reaches: athena devices"
                );
            }
            for grant in grants {
                let left = permissions.seconds_left(&grant.principal, grant.capability);
                let name = permissions
                    .card(&grant.principal)
                    .map_or_else(String::new, |card| format!("  {}", card.name));
                match (grant.lifetime, left) {
                    (Lifetime::Until { .. }, Some(0)) => {
                        println!("{}  {}  expired{name}", grant.principal, grant.capability)
                    }
                    (_, Some(seconds)) => {
                        println!(
                            "{}  {}  {seconds}s left{name}",
                            grant.principal, grant.capability
                        )
                    }
                    (_, None) => {
                        println!(
                            "{}  {}  until revoked{name}",
                            grant.principal, grant.capability
                        )
                    }
                }
            }
        }
        Command::Serve {
            adb,
            shell,
            internet,
        } => {
            let target = adb
                .map(LoopbackTarget::new)
                .transpose()
                .map_err(|e| e.to_string())?;
            let _watched = keep_failures(&home)?;
            let key = identity::load(&home).map_err(|e| e.to_string())?;
            let permissions = Permissions::open(&home).map_err(|e| e.to_string())?;
            permissions.set_own_card(Profile::load(&home).card());
            // A device let in here may rename this one, as `athena profile --name` does here: kept in the profile, and said.
            let profile_home = home.clone();
            permissions.keep_changes_with(move |permissions, who, change| {
                let kept =
                    athena_app::profile::keep_change(&profile_home, permissions, who, change)?;
                println!("{}", kept.words);
                Ok(())
            });
            let network = network(&home, internet)?;
            let anywhere = network.reach == athena_net::Reach::Internet;
            let endpoint = bind(key, network).await.map_err(|e| e.to_string())?;
            let me = peer_key(endpoint.id());
            println!("identity {me}");
            if !anywhere {
                // Where this device listens on this network, for `athena connect`: not a loopback address.
                let here: Vec<SocketAddr> = endpoint
                    .addr()
                    .ip_addrs()
                    .copied()
                    .filter(|a| !a.ip().is_loopback() && !a.ip().is_unspecified())
                    .collect();
                println!("connect  {}", athena_app::connect_code(&me, &here));
            }
            let host = match (target, adb) {
                (Some(target), Some(adb)) => {
                    println!("serving ADB at {adb}; Ctrl-C to stop; `kill -HUP` reloads grants");
                    Host::start(endpoint, permissions.clone(), Some(Arc::new(target)))
                }
                _ => {
                    debug_assert!(shell);
                    println!(
                        "serving this computer's commands; Ctrl-C to stop; `kill -HUP` reloads grants"
                    );
                    Host::start_shell(endpoint, permissions.clone())
                }
            };
            host.pair_from_anywhere(anywhere);
            // The commands run beside this host go out from it: two endpoints with one key take the relay from each other.
            // Another run of this program may change who is let in, and who this computer says it is.
            let look = {
                let (home, permissions) = (home.clone(), permissions.clone());
                move || {
                    permissions.set_own_card(Profile::load(&home).card());
                    permissions.reload().map_err(Sentence::quoted)
                }
            };
            #[cfg(windows)]
            look::when_asked(&home, look.clone()).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            let lending = tokio::spawn({
                let (home, endpoint, look) = (home.clone(), host.endpoint().clone(), look.clone());
                async move {
                    if let Err(error) = athena_app::shell_link::lend(home, endpoint, look).await {
                        eprintln!(
                            "athena: commands run here cannot use this host's connection: {error}"
                        );
                    }
                }
            });
            wait_for_stop(look).await;
            #[cfg(unix)]
            {
                lending.abort();
                let _ = std::fs::remove_file(athena_app::shell_link::serve_socket(&home));
            }
            host.close().await;
        }
        Command::Offer { action } => {
            for line in offer::run(&home, action)? {
                println!("{line}");
            }
        }
        Command::Connect {
            phone,
            service: Some(name),
            internet,
            ..
        } => return offer::connect(&home, &phone, name, internet).await,
        Command::Connect {
            phone,
            port,
            internet,
            no_adb,
            ..
        } => {
            return operate(&home, &phone, internet, Action::Connect { port, no_adb }).await;
        }
        Command::Caps { phone, internet } => {
            let phones = Phones::new(&home);
            let found = phones.find(&phone)?;
            let (_, address) = athena_app::parse_connect_code(&found.code)?;
            let endpoint = endpoint(&home, internet).await?;
            let result = control::hello(&endpoint, address, Profile::load(&home).card()).await;
            endpoint.close().await;
            let welcome = result.map_err(|e| e.to_string())?;
            let _ = phones.answered(&found.key, welcome.card.as_ref(), now());
            let _ = phones.offered(&found.key, &welcome.offered);
            if let Some(card) = &welcome.card {
                println!("name {}", card.name);
            }
            for name in &welcome.offered {
                println!("{name}");
            }
            if welcome.offered.is_empty() {
                println!("nothing offered");
            }
        }
        Command::Adb {
            phone,
            args,
            internet,
        } => return operate(&home, &phone, internet, Action::Adb(args)).await,
        Command::Shell {
            phone,
            command,
            no_input,
            internet,
        } => return operate(&home, &phone, internet, Action::Shell(command, no_input)).await,
        Command::Logcat {
            phone,
            args,
            internet,
        } => {
            let mut all = vec!["logcat".to_owned()];
            all.extend(args);
            return operate(&home, &phone, internet, Action::Adb(all)).await;
        }
        Command::Profile {
            name,
            picture,
            no_picture,
        } => {
            if let Some(name) = name {
                Profile::set_name(&home, &name)?;
            }
            if let Some(path) = picture {
                Profile::set_picture_file(&home, &path)?;
            }
            if no_picture {
                Profile::clear_picture(&home)?;
            }
            let profile = Profile::load(&home);
            let key = identity::load(&home).map_err(|e| e.to_string())?;
            println!("name     {}", profile.name);
            println!(
                "picture  {}",
                if profile.picture.is_some() {
                    "set"
                } else {
                    "none"
                }
            );
            println!("identity {}", peer_key(key.public()));
        }
        Command::Devices { json: true, watch } => {
            use std::io::Write;
            let tell = |devices: &Devices| {
                let line = serde_json::to_string(devices).map_err(std::io::Error::from);
                let mut out = std::io::stdout();
                line.and_then(|line| writeln!(out, "{line}").and_then(|()| out.flush()))
                    // Whoever read it is gone.
                    .is_ok()
            };
            match watch {
                true => Devices::follow(&home, tell)?,
                false => drop(tell(&Devices::read(&home))),
            }
        }
        Command::Devices { .. } => {
            let phones = Phones::new(&home).list();
            if phones.is_empty() {
                println!("no devices yet: athena add <connect code>");
            }
            let widest = phones
                .iter()
                .map(|phone| phone.name.chars().count())
                .max()
                .unwrap_or(0);
            for phone in &phones {
                let seen = if phone.seen == 0 {
                    "never reached".to_owned()
                } else {
                    format!("reached {}s ago", now().saturating_sub(phone.seen))
                };
                // What it is, as it last said: known once it answered (`athena caps NAME` asks it).
                let kind = if phone.is_computer() {
                    "computer"
                } else if phone.offers.is_empty() {
                    "-"
                } else {
                    "phone"
                };
                let lets_in = if phone.paired { "paired" } else { "not paired" };
                println!(
                    "{}  {:widest$}  {kind:8}  {lets_in:10}  {seen}",
                    phone.short_key(),
                    phone.name
                );
            }
            if !phones.is_empty() {
                eprintln!(
                    "connect: athena connect NAME (a terminal on a computer, adb for a phone); one command: athena \
                     shell NAME COMMAND"
                );
            }
        }
        Command::Add { code } => {
            let phones = Phones::new(&home);
            let key = phones.add(&code)?;
            let phone = phones.find(&key)?;
            println!("{}  {}", phone.short_key(), phone.name);
        }
        Command::Rename {
            phone,
            name,
            internet,
        } => {
            let phones = Phones::new(&home);
            let found = phones.find(&phone)?;
            let (_, address) = athena_app::parse_connect_code(&found.code)?;
            let endpoint = endpoint(&home, internet).await?;
            let result = athena_net::card_change::change(
                &endpoint,
                address,
                athena_net::permissions::OwnChange::Name(name),
            )
            .await;
            endpoint.close().await;
            let card = result.map_err(|e| format!("{} was not renamed: {e}", found.name))?;
            let _ = phones.answered(&found.key, Some(&card), now());
            println!("{}  {}", found.short_key(), card.name);
        }
        Command::Update { install } => update(&home, install).await?,
        Command::Reports {
            name,
            capture,
            forget,
        } => {
            let folder = incidents::Folder::of(&home);
            if let Some(name) = name {
                let text = folder.read(&name).map_err(|e| format!("{name}: {e}"))?;
                print!("{text}");
            } else if let Some(capture) = capture {
                Settings::open(&home)?.set_flag(failures::CAPTURE, capture == "on")?;
                println!("capture {capture}");
            } else if forget {
                println!("deleted {}", folder.delete().map_err(|e| e.to_string())?);
            } else {
                for report in folder.reports().map_err(|e| e.to_string())? {
                    let (when, size) = (ago(report.at / 1000), failures::size(&report));
                    println!(
                        "{}  {when}  {size}  {}",
                        report.name,
                        failures::what(&report)
                    );
                }
            }
        }
        Command::Extension { action } => {
            for line in extension::run(&home, action)? {
                println!("{line}");
            }
        }
        Command::Forget { phone } => {
            let phones = Phones::new(&home);
            let found = phones.find(&phone)?;
            phones.forget(&found.key)?;
            println!("forgot {}", found.name);
        }
        Command::Pair { phone, internet } => {
            let phones = Phones::new(&home);
            let found = phones.find(&phone)?;
            let (_, address) = athena_app::parse_connect_code(&found.code)?;
            let endpoint = endpoint(&home, internet).await?;
            let pairing = athena_net::pair::pair(
                &endpoint,
                address,
                Profile::load(&home).card(),
                |numbers| {
                    let (answer, answered) = tokio::sync::oneshot::channel();
                    let shown: Vec<String> = numbers.iter().map(u8::to_string).collect();
                    eprintln!("numbers  {}", shown.join("  "));
                    eprintln!(
                        "Type the five numbers in an order you choose (\"5 22 1 67 23\"), then tap the same order on the \
                         phone. An empty line cancels."
                    );
                    // The person's sequence is read on a thread of its own: the ceremony goes on meanwhile, and stops if the
                    // phone's side cancels first.
                    std::thread::spawn(move || {
                        let mut line = String::new();
                        let sequence = std::io::stdin()
                            .read_line(&mut line)
                            .ok()
                            .map(|_| {
                                line.split_whitespace()
                                    .filter_map(|n| n.parse::<u8>().ok())
                                    .collect::<Vec<_>>()
                            })
                            .filter(|sequence| !sequence.is_empty());
                        let _ = answer.send(sequence);
                    });
                    answered
                },
            );
            let result = tokio::select! {
                result = pairing => result,
                // The other device is told as this end closes, and shows the question no longer.
                () = asked_to_end() => Err(athena_net::pair::PairError::Refused),
            };
            endpoint.close().await;
            let paired = result.map_err(|e| e.to_string())?;
            let _ = phones.answered(&found.key, paired.card.as_ref(), now());
            phones.set_paired(&found.key, true)?;
            println!("paired with {}", phones.find(&found.key)?.name);
        }
        Command::Unpair { phone } => {
            let phones = Phones::new(&home);
            let found = phones.find(&phone)?;
            let (_, address) = athena_app::parse_connect_code(&found.code)?;
            let endpoint = endpoint(&home, false).await?;
            let told = athena_net::pair::unpair(&endpoint, address).await;
            endpoint.close().await;
            phones.forget(&found.key)?;
            match told {
                Ok(()) => println!("unpaired {}", found.name),
                Err(_) => println!(
                    "forgot {} here; it could not be told: unpair this computer on it as well",
                    found.name
                ),
            }
        }
        Command::Service { action } => {
            let said = match action {
                ServiceAction::Install {
                    adb,
                    shell,
                    internet,
                } => {
                    let serve = match adb {
                        Some(adb) => {
                            LoopbackTarget::new(adb).map_err(|e| e.to_string())?;
                            vec!["--adb".to_owned(), adb.to_string()]
                        }
                        None => {
                            debug_assert!(shell);
                            vec!["--shell".to_owned()]
                        }
                    };
                    // Made now, so that the key the service runs with is the one `athena id` shows.
                    identity::load(&home).map_err(|e| e.to_string())?;
                    athena_app::service::install(&athena_app::service::Offer {
                        serve,
                        internet,
                        home: chosen_home,
                    })?
                }
                ServiceAction::Remove => athena_app::service::remove()?,
                ServiceAction::Status => vec![athena_app::service::status()],
            };
            for line in said {
                println!("{line}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn endpoint(home: &std::path::Path, internet: bool) -> Result<athena_net::Endpoint, String> {
    let key = identity::load(home).map_err(|e| e.to_string())?;
    bind(key, network(home, internet)?)
        .await
        .map_err(|e| e.to_string())
}

enum Action {
    Connect { port: u16, no_adb: bool },
    Shell(Vec<String>, bool),
    Adb(Vec<String>),
}

/// Use the window's open shell when possible. Otherwise negotiate once, exactly as the window does.
/// The control exchange and the selected service use the same local endpoint.
async fn operate(
    home: &std::path::Path,
    device: &str,
    internet: bool,
    action: Action,
) -> Result<ExitCode, String> {
    // As `ssh` does: a code of the command's is told from one of Athena's own.
    let failed = |code: u8, why: &dyn std::fmt::Display| {
        eprintln!("athena: {why}");
        Ok(ExitCode::from(code))
    };
    match opened(home, device, internet, action).await {
        Ok(code) => Ok(code),
        Err(NotOpen::NotPaired) => failed(77, &NotOpen::NotPaired),
        Err(why @ NotOpen::Away(_)) => failed(69, &why),
        Err(NotOpen::Said(why)) => failed(255, &why),
    }
}

/// Why the service has no shell of a device to lend. It says so in words only, and knows whether the device is there.
#[cfg(unix)]
fn not_lent(home: &std::path::Path, key: &str, why: Sentence) -> NotOpen {
    use athena_app::devices::State;
    let refused = Sentence::from(control::ControlError::Refused);
    let away = |devices: Devices| {
        let mut devices = devices.devices.into_iter();
        devices.any(|device| device.key == key && device.state == State::Away)
    };
    if why.to_string() == refused.to_string() {
        NotOpen::NotPaired
    } else if away(Devices::read(home)) {
        NotOpen::Away(why)
    } else {
        NotOpen::Said(why)
    }
}

/// The same, with why it was not opened.
async fn opened(
    home: &std::path::Path,
    device: &str,
    internet: bool,
    action: Action,
) -> Result<ExitCode, NotOpen> {
    let phones = Phones::new(home);
    let found = phones.find(device)?;
    #[cfg(unix)]
    if !matches!(action, Action::Adb(_))
        && (!internet || Choices::read(&Settings::open(home)?)?.mode != Mode::Lan)
        && let Some(stream) = athena_app::shell_link::attach(home, &found.key)
            .await
            .map_err(|why| not_lent(home, &found.key, why))?
    {
        let (rx, tx) = tokio::io::split(stream);
        return Ok(on_computer(tx, rx, &found.name, action).await?);
    }
    let (port, connect_adb) = match action {
        Action::Connect { port, no_adb } => (port, !no_adb),
        _ => (0, true),
    };
    let endpoint = endpoint(home, internet).await?;
    let result = async {
        let opened = session::open(
            &endpoint,
            &phones,
            &found.key,
            Profile::load(home).card(),
            port,
            connect_adb,
            |step| {
                if let Step::Tunnel(at) = step
                    && matches!(action, Action::Connect { .. })
                {
                    eprintln!("tunnel {at}");
                }
            },
        )
        .await?;
        let result = if let Some(shell) = opened.shell() {
            match shell.open_bi().await {
                Ok((tx, rx)) => on_computer(tx, rx, &found.name, action).await,
                Err(error) => Err(error.into()),
            }
        } else {
            on_phone(&opened.serial, action).await
        };
        opened.close().await;
        result.map_err(NotOpen::from)
    }
    .await;
    endpoint.close().await;
    result
}

/// Whether this program's input is something to pass on: a pipe, a file or a socket. A terminal or `/dev/null` is not,
/// so a command typed by hand, or run by a timer, asks nothing more of the other computer.
fn has_input() -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata("/dev/stdin").is_ok_and(|input| {
            let kind = input.file_type();
            input.is_file() || kind.is_fifo() || kind.is_socket()
        })
    }
    #[cfg(not(unix))]
    {
        use std::io::IsTerminal;
        !std::io::stdin().is_terminal()
    }
}

/// Read this program's input on a thread of its own: a read that never returns does not hold the program once the
/// command has ended.
fn read_input() -> athena_net::shell::Input {
    use std::io::Read;
    let (pieces, input) = tokio::sync::mpsc::channel(4);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let piece = match stdin.read(&mut buffer) {
                Ok(count) => Ok(buffer[..count].to_vec()),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => Err(error),
            };
            let last = !matches!(&piece, Ok(bytes) if !bytes.is_empty());
            if pieces.blocking_send(piece).is_err() || last {
                return;
            }
        }
    });
    input
}

async fn on_computer(
    tx: impl tokio::io::AsyncWrite + Unpin,
    rx: impl tokio::io::AsyncRead + Unpin,
    device: &str,
    action: Action,
) -> Result<ExitCode, String> {
    use std::io::Write;
    let (command, no_input) = match action {
        Action::Shell(args, no_input) if !args.is_empty() => (args.join(" "), no_input),
        Action::Connect { .. } | Action::Shell(..) => return terminal_on(tx, rx, device).await,
        Action::Adb(_) => return Err("a computer does not offer ADB".into()),
    };
    let mut out = std::io::stdout();
    let input = (!no_input && has_input()).then(read_input);
    let code = athena_net::shell::run_with_input(
        tx,
        rx,
        &command,
        input,
        |bytes| {
            let _ = out.write_all(bytes);
            let _ = out.flush();
        },
        asked_to_end(),
    )
    .await?;
    Ok(match code {
        Some(code) => ExitCode::from(u8::try_from(code.rem_euclid(256)).unwrap_or(255)),
        // Stopped from here, or the computer did not say how it ended.
        None => ExitCode::from(130),
    })
}

/// A terminal on the computer `device`, as `ssh host` gives one: this terminal is handed over to the computer's (every key
/// goes there, Ctrl-C too) until the shell there ends or, as with `ssh`, `~.` is typed at the start of a line. The shell's
/// exit code is this program's; 255 when Athena itself failed.
#[cfg(unix)]
async fn terminal_on(
    tx: impl tokio::io::AsyncWrite + Unpin,
    rx: impl tokio::io::AsyncRead + Unpin,
    device: &str,
) -> Result<ExitCode, String> {
    use athena_net::shell::Keys;
    use rustix::termios::{self, OptionalActions};
    use std::io::Read;
    let (keyboard, screen) = (std::io::stdin(), std::io::stdout());
    if !termios::isatty(&keyboard) || !termios::isatty(&screen) {
        return Err(
            "a terminal on a computer needs a terminal here: run this from one, or give a command, as in `athena \
             shell NAME uname -a`"
                .into(),
        );
    }
    // Register before sampling the controlling terminal: a resize during connection setup
    // must not be lost, and a transient zero size must not reset a live PTY to 80x24.
    let mut changes = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change())
        .map_err(|e| e.to_string())?;
    let size = || {
        termios::tcgetwinsize(std::io::stdin())
            .ok()
            .filter(|s| s.ws_row > 0 && s.ws_col > 0)
            .map(|s| (s.ws_row, s.ws_col))
    };
    // The kind of this terminal, as the computer's programs must know it; one with a name that cannot travel is a plain
    // one there.
    let term = std::env::var("TERM")
        .ok()
        .filter(|term| {
            !term.is_empty()
                && term.len() <= athena_api::shell::MAX_TERM
                && term
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
        })
        .unwrap_or_else(|| "xterm".to_owned());
    // From here every key belongs to the computer: this terminal no longer echoes, edits lines or makes signals of keys.
    // Put back however this ends.
    struct Restore(termios::Termios);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = termios::tcsetattr(std::io::stdin(), OptionalActions::Now, &self.0);
        }
    }
    let saved = termios::tcgetattr(&keyboard).map_err(|e| e.to_string())?;
    let mut raw = saved.clone();
    raw.make_raw();
    termios::tcsetattr(&keyboard, OptionalActions::Now, &raw).map_err(|e| e.to_string())?;
    let restore = Restore(saved);

    let initial = size().unwrap_or((24, 80));
    let history = Arc::new(std::sync::Mutex::new(scrollback::History::new(initial)));
    let (typing, typed) = tokio::sync::mpsc::channel(64);
    // A thread of its own reads the keys: it waits in the system for the next one, which nothing can interrupt, and a
    // runtime would wait for it when this program ends. It says when the person left (`~.`) or no key can come any more.
    let (leave, left) = tokio::sync::oneshot::channel::<()>();
    let keys = typing.clone();
    let input_history = history.clone();
    std::thread::spawn(move || {
        let mut keyboard = std::io::stdin().lock();
        let mut leaving = Leaving::default();
        let mut buffer = [0u8; 4096];
        loop {
            let count = match keyboard.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => count,
            };
            let bytes = {
                let mut history = input_history.lock().unwrap_or_else(|e| e.into_inner());
                let bytes = history.after_zoom(&buffer[..count]);
                let Ok(bytes) = history.pane_input(bytes, &mut std::io::stdout()) else {
                    break;
                };
                if bytes.is_empty() {
                    continue;
                }
                match history.input(&bytes, &mut std::io::stdout()) {
                    Ok(true) => continue,
                    Err(_) => break,
                    Ok(false) => bytes,
                }
            };
            let (bytes, gone) = leaving.through(&bytes);
            if !bytes.is_empty() && keys.blocking_send(Keys::Typed(bytes)).is_err() {
                return;
            }
            if gone {
                break;
            }
        }
        let _ = leave.send(());
    });
    let resized_history = history.clone();
    let resizing = tokio::spawn(async move {
        let mut last = initial;
        while changes.recv().await.is_some() {
            let Some(current @ (rows, columns)) = size() else {
                continue;
            };
            if current == last {
                continue;
            }
            last = current;
            let _ = resized_history
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .resize(current, &mut std::io::stdout());
            if typing.send(Keys::Resized { rows, columns }).await.is_err() {
                break;
            }
        }
    });
    let session = athena_net::shell::terminal(tx, rx, "", &term, initial, typed, |bytes| {
        let _ = history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .output(bytes, &mut std::io::stdout());
    });
    let outcome = tokio::select! {
        outcome = session => outcome,
        // Leaving lets go of the stream, which hangs the terminal up there.
        _ = left => Ok(None),
    };
    resizing.abort();
    let _ = history
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resume(&mut std::io::stdout());
    drop(restore);
    let code = outcome?;
    eprintln!("Connection to {device} closed.");
    Ok(match code {
        Some(code) => ExitCode::from(u8::try_from(code.rem_euclid(256)).unwrap_or(255)),
        None => ExitCode::SUCCESS,
    })
}

#[cfg(not(unix))]
async fn terminal_on(
    _tx: impl tokio::io::AsyncWrite + Unpin,
    _rx: impl tokio::io::AsyncRead + Unpin,
    _device: &str,
) -> Result<ExitCode, String> {
    Err("a terminal on a computer is not offered from this system yet: give a command, as in `athena shell NAME uname -a`".into())
}

/// Finds `~.` typed at the start of a line, which leaves the terminal as it leaves `ssh`: the computer never sees it. `~~`
/// there sends one `~`.
#[cfg(any(unix, test))]
#[derive(Debug)]
struct Leaving {
    /// The last key ended a line, or nothing was typed yet.
    line_start: bool,
    /// A `~` at the start of a line is held back until the next key says what it meant.
    held: bool,
}

#[cfg(any(unix, test))]
impl Default for Leaving {
    fn default() -> Self {
        Leaving {
            line_start: true,
            held: false,
        }
    }
}

#[cfg(any(unix, test))]
impl Leaving {
    /// What of `typed` goes to the computer, and whether the person left.
    fn through(&mut self, typed: &[u8]) -> (Vec<u8>, bool) {
        let mut sent = Vec::with_capacity(typed.len() + 1);
        for &key in typed {
            if self.held {
                self.held = false;
                match key {
                    b'.' => return (sent, true),
                    b'~' => sent.push(b'~'),
                    other => sent.extend_from_slice(&[b'~', other]),
                }
                self.line_start = matches!(key, b'\r' | b'\n');
            } else if self.line_start && key == b'~' {
                self.held = true;
            } else {
                sent.push(key);
                self.line_start = matches!(key, b'\r' | b'\n');
            }
        }
        (sent, false)
    }
}

async fn on_phone(serial: &str, action: Action) -> Result<ExitCode, String> {
    let args = match action {
        Action::Connect { no_adb, .. } => {
            if no_adb {
                println!("adb connect {serial}");
            } else {
                println!("adb -s {serial}");
            }
            println!("Ctrl-C to stop");
            asked_to_end().await;
            return Ok(ExitCode::SUCCESS);
        }
        Action::Adb(args) => args,
        Action::Shell(command, no_input) => {
            let mut args = vec!["shell".to_owned()];
            if no_input {
                args.push("-n".to_owned());
            }
            if !command.is_empty() {
                args.push(command.join(" "));
            }
            args
        }
    };
    let mut child = athena_net::outside::command(adb::program())
        .arg("-s")
        .arg(serial)
        .args(&args)
        .spawn()
        .map_err(|e| format!("adb could not be started: {e}"));
    let code = match &mut child {
        Ok(child) => {
            tokio::select! {
                status = child.wait() => status.ok().and_then(|s| s.code()).unwrap_or(1),
                () = asked_to_end() => {
                    let _ = child.kill().await;
                    130
                }
            }
        }
        Err(_) => 1,
    };
    child?;
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

/// Looks for a newer Athena, and with `install` puts it in place, as the window does.
async fn update(home: &std::path::Path, install: bool) -> Result<(), String> {
    use updates::{Place, Stage, Updates};
    let settings = Arc::new(Settings::open(home)?);
    let updates = Updates::open(home, settings, Place::of_this_computer(), || {});
    let web = athena_net::web::Https::new()?;
    if let Stage::Elsewhere(why) = updates.state().stage {
        return Err(format!("Athena {}: {why}", updates::version()));
    }
    updates.look_at(&web).await?;
    let (build, page) = match updates.state().stage {
        Stage::There {
            by_hand: Some(why),
            build,
            page,
        } => {
            println!("{build}  {page}");
            return if install { Err(why.into()) } else { Ok(()) };
        }
        Stage::There { build, page, .. } => (build, page),
        _ => {
            eprintln!("none is newer than {}", updates::version());
            return Ok(());
        }
    };
    println!("{build}  {page}");
    if install {
        updates.fetch(&web).await?;
        eprintln!("in place: what runs now is the old one until it is started again");
    } else {
        eprintln!("`athena update --install` puts it in place");
    }
    Ok(())
}

/// A host that fails leaves a report (`athena reports`), and is watched for crashes while its person has that on. It is, as
/// long as what is returned is there.
fn keep_failures(home: &std::path::Path) -> Result<incidents::Capture, String> {
    const NAME: &str = "athena-serve";
    let folder = incidents::Folder::of(home);
    // What a panic says may hold anything, and the log of a service is kept.
    std::panic::set_hook(Box::new(|panic| {
        eprintln!("athena: a panic at {}", incidents::said(panic));
    }));
    let program = incidents::Program {
        name: NAME,
        version: env!("CARGO_PKG_VERSION"),
    };
    incidents::watch_panics(program, folder.clone(), |_| ());
    let helper = incidents::beside(failures::HELPER);
    let capture = incidents::Capture::new(helper, NAME, folder, |status| {
        if let incidents::Status::Unavailable(_) = status {
            eprintln!(
                "athena: this host is not watched for crashes: {}",
                failures::state(status)
            );
        }
    });
    capture.set(Settings::open(home)?.flag(failures::CAPTURE, false));
    Ok(capture)
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    // It reads the key of this computer.
    if let Err(error) = incidents::leave_no_core() {
        tracing::warn!("the system may write this program's memory to the disk: {error}");
    }
    match run(Cli::parse()).await {
        Ok(code) => code,
        Err(message) => {
            eprintln!("athena: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Until this program is asked to end: Ctrl-C, or what a system sends to a service that it stops (Unix). Whoever is connected
/// is then told, and does not wait for the silence that makes a connection lost.
async fn asked_to_end() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminated) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminated.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Wait until this program is asked to end, and `look` again at what is kept on a hang-up (Unix), for whoever changed it by
/// other means than this program.
#[cfg(unix)]
async fn wait_for_stop(look: impl Fn() -> Looked) {
    use tokio::signal::unix::{SignalKind, signal};
    // One wait for the whole time: what is sent while `look` works counts too.
    let mut ended = std::pin::pin!(asked_to_end());
    let Ok(mut hangup) = signal(SignalKind::hangup()) else {
        return ended.await;
    };
    loop {
        tokio::select! {
            () = &mut ended => return,
            _ = hangup.recv() => match look() {
                Ok(()) => eprintln!("grants reloaded"),
                Err(error) => eprintln!("grants were not reloaded, the old ones stay: {error}"),
            },
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_stop(_: impl Fn() -> Looked) {
    asked_to_end().await;
}

/// Who is let in here now, for another program. What is here once stays as it is, and more may come beside it.
fn list_json(permissions: &Permissions) -> String {
    let now = now();
    let grants = permissions.list().into_iter();
    let allowed = grants.filter(|grant| grant.lifetime.holds_at(now));
    let allowed = allowed.filter_map(|grant| {
        let Principal::Peer { key } = &grant.principal else {
            return None;
        };
        let until = match grant.lifetime {
            Lifetime::Always => None,
            Lifetime::Until { unix } => Some(unix),
        };
        Some(serde_json::json!({
            "key": key.to_string(),
            "name": permissions.card(&grant.principal).map(|card| card.name),
            "what": grant.capability.to_string(),
            "until": until,
        }))
    });
    let allowed = serde_json::Value::from_iter(allowed);
    serde_json::json!({"version": 1, "allowed": allowed}).to_string()
}

#[cfg(test)]
mod tests {
    use super::Leaving;

    /// What reaches the computer of what is typed in `chunks`, and whether the person left.
    fn typed(chunks: &[&[u8]]) -> (Vec<u8>, bool) {
        let mut leaving = Leaving::default();
        let mut all = Vec::new();
        for chunk in chunks {
            let (sent, left) = leaving.through(chunk);
            all.extend(sent);
            if left {
                return (all, true);
            }
        }
        (all, false)
    }

    #[test]
    fn tilde_dot_at_the_start_of_a_line_leaves_and_never_reaches_the_computer() {
        assert_eq!(typed(&[b"~."]), (Vec::new(), true));
        assert_eq!(typed(&[b"ls\r", b"~", b"."]), (b"ls\r".to_vec(), true));
        // What was typed after it in the same read is not sent either.
        assert_eq!(typed(&[b"ls\r~.rm -rf\r"]), (b"ls\r".to_vec(), true));
    }

    #[test]
    fn a_tilde_elsewhere_is_only_a_tilde() {
        assert_eq!(
            typed(&[b"cd ~.config\r"]),
            (b"cd ~.config\r".to_vec(), false)
        );
        assert_eq!(typed(&[b"~/bin\r"]), (b"~/bin\r".to_vec(), false));
        assert_eq!(typed(&[b"~~."]), (b"~.".to_vec(), false));
        // A held tilde is sent with what follows it, and a line it ended starts another.
        assert_eq!(typed(&[b"~", b"\r", b"~."]), (b"~\r".to_vec(), true));
    }
}
