//! A device's name and picture changed from another device, between two real endpoints in one process: only a device
//! that is let in may, and what it is shown afterwards is what the device answered.
use athena_api::sentence;
use athena_api::{ALPN_CONTROL, Capability, Card, card::KEPT_BYTES};
use athena_core::Principal;
use athena_net::{
    Endpoint, Host, Permissions, Reach, SecretKey, bind,
    card_change::{self, ChangeError},
    peer_key,
    permissions::OwnChange,
};
use std::sync::{Arc, Mutex};

struct Rig {
    _phone: Host,
    phone_addr: iroh::EndpointAddr,
    computer: Endpoint,
    computer_principal: Principal,
    permissions: Permissions,
    /// Every change the phone was asked to keep, with who asked.
    kept: Arc<Mutex<Vec<(Principal, OwnChange)>>>,
}

/// A phone called "Phone" that keeps a change as an app does: in its own card, the picture only as "there is one".
async fn rig(takes_changes: bool) -> Rig {
    let permissions = Permissions::in_memory();
    permissions.set_own_card(Some(Card::new("Phone", None).unwrap()));
    let kept = Arc::new(Mutex::new(Vec::new()));
    if takes_changes {
        let kept = kept.clone();
        permissions.keep_changes_with(move |permissions, who, change| {
            let name = match &change {
                OwnChange::Name(name) => name.clone(),
                OwnChange::Picture(_) => permissions.own_card().unwrap().name,
            };
            if name == "Unkeepable" {
                return Err(sentence!("the disk is full"));
            }
            kept.lock().unwrap().push((who.clone(), change));
            permissions.set_own_card(Card::new(&name, None));
            Ok(())
        });
    }
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let computer = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let computer_principal = Principal::peer(peer_key(computer.id()));
    let phone_addr = phone_endpoint.addr();
    let phone = Host::start(phone_endpoint, permissions.clone(), None);
    Rig {
        _phone: phone,
        phone_addr,
        computer,
        computer_principal,
        permissions,
        kept,
    }
}

impl Rig {
    fn pair(&self) {
        self.permissions
            .pair(self.computer_principal.clone(), Capability::AdbTunnel)
            .unwrap();
    }

    async fn ask(&self, change: OwnChange) -> Result<Card, ChangeError> {
        card_change::change(&self.computer, self.phone_addr.clone(), change).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_let_in_renames_the_other_and_is_answered_with_who_it_is_now() {
    let rig = rig(true).await;
    rig.pair();
    let card = rig.ask(OwnChange::Name("  Pocket ".into())).await.unwrap();
    assert_eq!(card.name, "Pocket");
    assert_eq!(rig.permissions.own_card().unwrap().name, "Pocket");
    assert_eq!(
        *rig.kept.lock().unwrap(),
        [(
            rig.computer_principal.clone(),
            OwnChange::Name("Pocket".into())
        )]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_arrives_whole_and_can_be_taken_away() {
    let rig = rig(true).await;
    rig.pair();
    let pixels: Vec<u8> = (0..KEPT_BYTES).map(|i| (i % 251) as u8).collect();
    rig.ask(OwnChange::Picture(Some(pixels.clone())))
        .await
        .unwrap();
    rig.ask(OwnChange::Picture(None)).await.unwrap();
    let kept: Vec<OwnChange> = rig
        .kept
        .lock()
        .unwrap()
        .iter()
        .map(|(_, change)| change.clone())
        .collect();
    assert_eq!(
        kept,
        [OwnChange::Picture(Some(pixels)), OwnChange::Picture(None)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_is_not_let_in_changes_nothing() {
    let rig = rig(true).await;
    assert_eq!(
        rig.ask(OwnChange::Name("Mine now".into())).await,
        Err(ChangeError::Refused)
    );
    // Refused before its picture is read, too.
    assert_eq!(
        rig.ask(OwnChange::Picture(Some(vec![9; KEPT_BYTES]))).await,
        Err(ChangeError::Refused)
    );
    // Once unpaired it is a stranger again.
    rig.pair();
    rig.ask(OwnChange::Name("Pocket".into())).await.unwrap();
    rig.permissions
        .revoke(&rig.computer_principal, Capability::AdbTunnel)
        .unwrap();
    assert_eq!(
        rig.ask(OwnChange::Name("Again".into())).await,
        Err(ChangeError::Refused)
    );
    assert_eq!(rig.permissions.own_card().unwrap().name, "Pocket");
    assert_eq!(rig.kept.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_a_name_or_a_picture_never_leaves_and_is_never_kept() {
    let rig = rig(true).await;
    rig.pair();
    for name in ["  ", "a\nb", &"x".repeat(41)] {
        assert_eq!(
            rig.ask(OwnChange::Name(name.into())).await,
            Err(ChangeError::Invalid)
        );
    }
    assert_eq!(
        rig.ask(OwnChange::Picture(Some(vec![0; 12]))).await,
        Err(ChangeError::Invalid)
    );
    assert!(rig.kept.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_takes_no_changes_or_cannot_keep_one_says_so() {
    let silent = rig(false).await;
    silent.pair();
    assert_eq!(
        silent.ask(OwnChange::Name("Pocket".into())).await,
        Err(ChangeError::Unavailable)
    );
    assert_eq!(silent.permissions.own_card().unwrap().name, "Phone");

    let full = rig(true).await;
    full.pair();
    assert_eq!(
        full.ask(OwnChange::Name("Unkeepable".into())).await,
        Err(ChangeError::Unavailable)
    );
    assert_eq!(full.permissions.own_card().unwrap().name, "Phone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_whose_athena_is_older_is_told_apart_from_one_that_is_away() {
    let rig = rig(true).await;
    rig.pair();
    // An older Athena does not offer this protocol at all.
    let older = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    older.set_alpns(vec![ALPN_CONTROL.to_vec()]);
    let address = older.addr();
    let permissions = Permissions::in_memory();
    permissions
        .pair(rig.computer_principal.clone(), Capability::AdbTunnel)
        .unwrap();
    let _older = Host::start(older, permissions, None);
    let answer =
        card_change::change(&rig.computer, address, OwnChange::Name("Pocket".into())).await;
    assert_eq!(answer, Err(ChangeError::Older), "{answer:?}");
}
