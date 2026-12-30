//! `athena offer`: the services of other programs that this computer offers its paired devices, and
//! `athena connect DEVICE NAME --stdio`, which reaches one on another device. See `docs/decisions/0003-named-services.md`.
use athena_api::{Sentence, ServiceName};
use athena_app::{
    lifetime,
    phones::Phones,
    service_link::{Links, Refusal, Wanted, Why},
};
use athena_core::{Lifetime, PeerKey, Principal, Service, services::Address};
use athena_net::{Permissions, permissions::now};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(clap::Subcommand)]
pub enum Action {
    /// Name a program of this computer that paired devices may be let to. This lets nobody in.
    Add {
        /// Small letters, digits and `-`, at most 32.
        name: ServiceName,
        /// The Unix socket the program listens on, as a whole path. It is first told which device calls.
        #[arg(long, value_name = "PATH", required_unless_present = "port")]
        socket: Option<PathBuf>,
        /// The loopback port the program listens on. It is not told which device calls.
        #[arg(long, value_name = "PORT", conflicts_with = "socket")]
        port: Option<u16>,
        /// Do not tell the program on a socket which device calls: it gets the bytes alone.
        #[arg(long, requires = "socket")]
        plain: bool,
    },
    /// Offer it no more. Whoever was let to it is not, and its streams end.
    Remove { name: ServiceName },
    /// Let one paired device to it.
    Allow {
        name: ServiceName,
        /// The device: its name here, or the start of its key.
        #[arg(long, value_name = "DEVICE")]
        on: String,
        /// How long, as 90s, 15m, 2h or 7d.
        #[arg(long = "for", value_name = "TIME")]
        duration: Option<String>,
        /// Until it is taken back.
        #[arg(long)]
        always: bool,
    },
    /// Take that back. Streams the device has open to it end at once.
    Deny {
        name: ServiceName,
        /// The device: its name here, or the start of its key.
        #[arg(long, value_name = "DEVICE")]
        on: String,
    },
    /// What is offered, where it is, and to whom.
    List {
        /// For another program: one line of JSON, with the devices let to each service now.
        #[arg(long)]
        json: bool,
    },
}

fn device(home: &Path, said: &str) -> Result<Principal, Sentence> {
    let key = match said.parse::<PeerKey>() {
        Ok(key) => key,
        Err(_) => Phones::new(home).find(said)?.key.parse()?,
    };
    Ok(Principal::peer(key))
}

fn until(lifetime: Lifetime) -> String {
    match lifetime {
        Lifetime::Always => "until it is taken back".to_owned(),
        Lifetime::Until { unix } => match unix.saturating_sub(now()) {
            0 => "expired".to_owned(),
            left => format!("{left}s left"),
        },
    }
}

pub fn run(home: &Path, action: Action) -> Result<Vec<String>, String> {
    let permissions = Permissions::open(home).map_err(|e| e.to_string())?;
    let line = match action {
        Action::Add {
            name,
            socket,
            port,
            plain,
        } => {
            let told = socket.is_some() && !plain;
            let address = match (socket, port) {
                (Some(path), _) => Address::Socket { path },
                (None, port) => Address::Port {
                    port: port.unwrap_or_default(),
                },
            };
            let service = Service {
                name: name.clone(),
                address,
                told,
            };
            permissions
                .register_service(service)
                .map_err(|e| e.to_string())?;
            format!(
                "{name} is offered; nobody is let to it yet: athena offer allow {name} --on DEVICE --always"
            )
        }
        Action::Remove { name } => match permissions.unregister_service(&name) {
            Ok(true) => format!("{name} is offered no more"),
            Ok(false) => return Err(format!("no service is called {name} here")),
            Err(error) => return Err(error.to_string()),
        },
        Action::Allow {
            name,
            on,
            duration,
            always,
        } => {
            let lifetime = lifetime(always, duration.as_deref(), now())?;
            permissions
                .allow_service(device(home, &on)?, name.clone(), lifetime)
                .map_err(|e| e.to_string())?;
            format!("{on} may reach {name}, {}", until(lifetime))
        }
        Action::Deny { name, on } => {
            let taken = permissions
                .deny_service(&device(home, &on)?, &name)
                .map_err(|e| e.to_string())?;
            if taken {
                format!("{on} may no longer reach {name}")
            } else {
                format!("{on} was not let to {name}")
            }
        }
        Action::List { json: true } => return Ok(vec![json(&permissions)]),
        Action::List { json: false } => return Ok(list(&permissions)),
    };
    Ok(vec![line])
}

fn list(permissions: &Permissions) -> Vec<String> {
    let table = permissions.services();
    let mut lines = Vec::new();
    for service in table.services() {
        let at = match &service.address {
            Address::Socket { path } => path.display().to_string(),
            Address::Port { port } => format!("port {port}"),
            Address::App { app } => app.to_string(),
        };
        let told = if service.told {
            "told who calls"
        } else {
            "plain"
        };
        lines.push(format!("{}  {at}  {told}", service.name));
        for right in table.rights().iter().filter(|r| r.service == service.name) {
            let name = permissions
                .card(&right.principal)
                .map_or_else(String::new, |card| format!("  {}", card.name));
            let left = until(right.lifetime);
            lines.push(format!("  {}  {left}{name}", right.principal));
        }
    }
    if lines.is_empty() {
        lines.push("no service is offered".to_owned());
    }
    lines
}

/// What another program may read. What is here once stays as it is, and more may come beside it.
fn json(permissions: &Permissions) -> String {
    let (table, now) = (permissions.services(), now());
    let services = table.services().iter().map(|service| {
        let rights = table.rights().iter();
        let holds = rights.filter(|r| r.service == service.name && r.lifetime.holds_at(now));
        let allowed = holds.filter_map(|right| {
            let Principal::Peer { key } = &right.principal else {
                return None;
            };
            let until = match right.lifetime {
                Lifetime::Always => None,
                Lifetime::Until { unix } => Some(unix),
            };
            Some(serde_json::json!({"key": key.to_string(), "until": until}))
        });
        let allowed = serde_json::Value::from_iter(allowed);
        serde_json::json!({"name": service.name, "allowed": allowed})
    });
    let services = serde_json::Value::from_iter(services);
    serde_json::json!({"version": 1, "services": services}).to_string()
}

/// Carries this program's input and output over the service `name` of `device`, until that side ends or this output closes.
pub async fn connect(
    home: &Path,
    device: &str,
    name: ServiceName,
    internet: bool,
) -> Result<ExitCode, String> {
    let wanted = Wanted {
        device: Phones::new(home).find(device)?.key,
        service: name,
    };
    match reach(home, &wanted, internet).await {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(refusal) => {
            eprintln!("athena: {}", refusal.words);
            Ok(ExitCode::from(match refusal.why {
                Why::Away => 69,
                Why::NotRunning => 76,
                Why::NotAllowed => 77,
                Why::Other => 255,
            }))
        }
    }
}

async fn reach(home: &Path, wanted: &Wanted, internet: bool) -> Result<(), Refusal> {
    #[cfg(unix)]
    if let Some(stream) = athena_app::service_link::attach(home, wanted).await? {
        let (rx, tx) = stream.into_split();
        carry(rx, tx).await;
        return Ok(());
    }
    let other = |words: String| Refusal {
        why: Why::Other,
        words,
    };
    let endpoint = crate::endpoint(home, internet).await.map_err(other)?;
    let carried = async {
        let mut stream = Links::default().open(home, &endpoint, wanted).await?;
        carry(&mut stream.rx, &mut stream.tx).await;
        Ok(())
    }
    .await;
    endpoint.close().await;
    carried
}

async fn carry(mut rx: impl AsyncRead + Unpin, mut tx: impl AsyncWrite + Unpin) {
    let mut input = crate::read_input();
    let sent = async {
        while let Some(Ok(piece)) = input.recv().await {
            if piece.is_empty() || tx.write_all(&piece).await.is_err() || tx.flush().await.is_err()
            {
                break;
            }
        }
        // This side is done; the other may still answer.
        let _ = tx.shutdown().await;
        std::future::pending::<()>().await;
    };
    let shown = async {
        let mut out = std::io::stdout();
        let mut buffer = vec![0u8; 64 * 1024];
        while let Ok(count) = rx.read(&mut buffer).await {
            if count == 0 || out.write_all(&buffer[..count]).is_err() || out.flush().is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = shown => {}
        () = sent => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_program_reads_who_is_let_in_now() {
        let permissions = Permissions::in_memory();
        let device = |n| Principal::peer(PeerKey::from_bytes([n; 32]));
        let notes: ServiceName = "notes".parse().unwrap();
        let service = Service {
            name: notes.clone(),
            address: Address::Port { port: 9 },
            told: false,
        };
        permissions.register_service(service).unwrap();
        let ended = Lifetime::Until { unix: 1 };
        for (n, lifetime) in [(1, Lifetime::Always), (2, ended)] {
            (permissions.pair(device(n), athena_api::Capability::Shell)).unwrap();
            (permissions.allow_service(device(n), notes.clone(), lifetime)).unwrap();
        }
        let line = json(&permissions);
        assert!(!line.contains('\n'));
        let said: serde_json::Value = serde_json::from_str(&line).unwrap();
        let key = PeerKey::from_bytes([1; 32]).to_string();
        let allowed = serde_json::json!([{"key": key, "until": null}]);
        let services = serde_json::json!([{"name": "notes", "allowed": allowed}]);
        assert_eq!(
            said,
            serde_json::json!({"version": 1, "services": services})
        );
    }
}
