//! Pairing between two real endpoints in one process: the phone serves as a host would, the computer asks, and each side's
//! "person" is the test answering on that side.
use athena_api::{Capability, Card};
use athena_core::Principal;
use athena_net::{
    Endpoint, Host, Permissions, Reach, SecretKey, bind, control,
    pair::{self, PairError},
    peer_key,
};
use std::time::Duration;

struct Rig {
    phone: Host,
    phone_addr: iroh::EndpointAddr,
    computer: Endpoint,
    computer_principal: Principal,
    permissions: Permissions,
}

async fn rig() -> Rig {
    let permissions = Permissions::in_memory();
    permissions.set_own_card(Some(Card::new("Phone", None).unwrap()));
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let computer = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let computer_principal = Principal::peer(peer_key(computer.id()));
    let phone_addr = phone_endpoint.addr();
    let phone = Host::start(phone_endpoint, permissions.clone(), None);
    Rig {
        phone,
        phone_addr,
        computer,
        computer_principal,
        permissions,
    }
}

/// The sequence a person taps: the numbers sorted, so that the same person taps the same order on both screens.
fn tapped(numbers: &[u8]) -> Vec<u8> {
    let mut sequence = numbers.to_vec();
    sequence.sort_unstable();
    sequence
}

/// What a person does on one screen: the sequence they chose, a wrong one, or cancel.
#[derive(Clone, Copy)]
enum Taps {
    Chosen,
    Wrong,
    Cancel,
}

impl Taps {
    fn on(self, numbers: &[u8]) -> Option<Vec<u8>> {
        match self {
            Taps::Chosen => Some(tapped(numbers)),
            Taps::Wrong => {
                let mut sequence = tapped(numbers);
                sequence.swap(0, 1);
                Some(sequence)
            }
            Taps::Cancel => None,
        }
    }
}

/// The phone's person: waits for the pairing to be shown, taps, and says which numbers the phone showed (empty when the
/// pairing ended before it was shown).
async fn phone_person(permissions: Permissions, taps: Taps) -> Vec<u8> {
    for _ in 0..250 {
        if let Some(shown) = permissions.pairings().first().cloned() {
            permissions.answer_pairing(&shown.principal, taps.on(&shown.numbers));
            return shown.numbers;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Vec::new()
}

/// Run a pairing in which the person taps `on_computer` there and `on_phone` on the phone: the outcome, and the numbers the
/// two screens showed, each in its order.
async fn run(
    rig: &Rig,
    on_computer: Taps,
    on_phone: Taps,
) -> (Result<pair::Paired, PairError>, Vec<u8>, Vec<u8>) {
    let (shown_tx, shown_rx) = std::sync::mpsc::channel();
    let person = tokio::spawn(phone_person(rig.permissions.clone(), on_phone));
    let outcome = pair::pair(
        &rig.computer,
        rig.phone_addr.clone(),
        Some(Card::new("Laptop", None).unwrap()),
        move |numbers| {
            shown_tx.send(numbers.to_vec()).unwrap();
            let (answer, answered) = tokio::sync::oneshot::channel();
            answer.send(on_computer.on(&numbers)).unwrap();
            answered
        },
    )
    .await;
    let phone_code = person.await.unwrap();
    (outcome, shown_rx.recv().unwrap(), phone_code)
}

#[tokio::test]
async fn the_same_sequence_tapped_on_both_devices_pairs_them_and_the_computer_then_gets_adb() {
    let rig = rig().await;
    let (outcome, on_computer, on_phone) = run(&rig, Taps::Chosen, Taps::Chosen).await;
    assert_eq!(
        tapped(&on_computer),
        tapped(&on_phone),
        "both screens show the same numbers"
    );
    assert_ne!(on_computer, on_phone, "each in an order of its own");
    let paired = outcome.unwrap();
    assert_eq!(paired.card.map(|card| card.name).as_deref(), Some("Phone"));
    assert!(rig.permissions.paired(&rig.computer_principal));
    // The phone named who asked from its own card, and the request is no longer shown.
    assert_eq!(
        rig.permissions
            .card(&rig.computer_principal)
            .map(|card| card.name)
            .as_deref(),
        Some("Laptop")
    );
    assert!(rig.permissions.pairings().is_empty());
    let welcome = control::hello(&rig.computer, rig.phone_addr.clone(), None)
        .await
        .unwrap();
    assert_eq!(welcome.known(), vec![Capability::AdbTunnel]);

    // The computer unpairs: the phone forgets it, and it is a stranger again.
    pair::unpair(&rig.computer, rig.phone_addr.clone())
        .await
        .unwrap();
    assert!(!rig.permissions.paired(&rig.computer_principal));
    assert!(
        control::hello(&rig.computer, rig.phone_addr.clone(), None)
            .await
            .is_err()
    );
    rig.phone.close().await;
    rig.computer.close().await;
}

#[tokio::test]
async fn nothing_is_paired_for_another_sequence_or_a_cancel_on_either_side() {
    let rig = rig().await;
    let (outcome, _, _) = run(&rig, Taps::Chosen, Taps::Wrong).await;
    assert_eq!(outcome.unwrap_err(), PairError::Differs);
    assert!(!rig.permissions.paired(&rig.computer_principal));
    while !rig.permissions.pairings().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (outcome, _, _) = run(&rig, Taps::Chosen, Taps::Cancel).await;
    assert_eq!(outcome.unwrap_err(), PairError::Refused);
    assert!(!rig.permissions.paired(&rig.computer_principal));

    // The phone's pairing has ended before the next one is asked.
    while !rig.permissions.pairings().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (outcome, _, _) = run(&rig, Taps::Cancel, Taps::Chosen).await;
    assert_eq!(outcome.unwrap_err(), PairError::Refused);
    assert!(!rig.permissions.paired(&rig.computer_principal));
    assert!(rig.permissions.list().is_empty(), "no grant of any kind");
    rig.phone.close().await;
    rig.computer.close().await;
}

#[tokio::test]
async fn a_stranger_is_not_asked_to_be_allowed_any_more_it_has_to_pair() {
    let rig = rig().await;
    let refused = control::hello(&rig.computer, rig.phone_addr.clone(), None).await;
    assert!(refused.is_err());
    assert!(
        rig.permissions.requests().is_empty(),
        "a knock leaves no request to allow"
    );
    rig.phone.close().await;
    rig.computer.close().await;
}
