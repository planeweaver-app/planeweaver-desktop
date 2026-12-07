//! A receiver that discovery cannot find.
//!
//! mDNS and SSDP multicast are blocked on guest and "AP-isolated"
//! networks, and on some routers they are blocked outright. A receiver
//! that is perfectly reachable by its address is then invisible to a
//! broadcast search.
//!
//! This was found the hard way: a real Google TV answered on port 8009
//! while `discover` found nothing at all, and a raw SSDP sweep for
//! `ssdp:all` returned no responder.

use pw_cast::{Receiver, ReceiverKind, ReceiverList};

#[test]
fn a_receiver_can_be_named_by_its_address() {
    let receiver = Receiver::at_address("192.168.1.51").expect("the receiver");

    assert_eq!(receiver.address, "192.168.1.51");
    assert_eq!(
        receiver.name, "192.168.1.51",
        "the name is the address until discovery finds it"
    );
    assert_eq!(
        receiver.kind,
        ReceiverKind::Cast,
        "port 8009 means a Cast receiver"
    );
    assert!(receiver.is_address(), "it is an address, not a name");
}

#[test]
fn an_empty_address_is_refused() {
    assert!(
        Receiver::at_address("  ").is_err(),
        "an empty address is a mistake, not a receiver"
    );
}

#[test]
fn a_discovered_receiver_is_not_an_address() {
    let receiver = Receiver {
        id: "1".into(),
        name: "Living Room TV".into(),
        kind: ReceiverKind::Cast,
        address: "192.168.1.51".into(),
        paired: false,
    };

    assert!(
        !receiver.is_address(),
        "a name is something discovery found, even though it has an address"
    );
}

#[test]
fn the_list_holds_both_the_discovered_and_the_named() {
    let mut list = ReceiverList::default();

    list.discovered.push(Receiver {
        id: "1".into(),
        name: "Living Room TV".into(),
        kind: ReceiverKind::Cast,
        address: "192.168.1.51".into(),
        paired: false,
    });
    list.by_address
        .push(Receiver::at_address("192.168.1.99").expect("the receiver"));

    assert_eq!(list.all().len(), 2);
    // The discovered one comes first, because it has the name the user
    // recognises.
    assert_eq!(list.all()[0].name, "Living Room TV");
}

#[test]
fn a_receiver_can_be_found_by_either_its_name_or_its_address() {
    let mut list = ReceiverList::default();
    list.by_address
        .push(Receiver::at_address("192.168.1.51").expect("the receiver"));

    assert!(list.find("192.168.1.51").is_some(), "the address finds it");
    assert!(
        list.find("192.168.1.51")
            .is_some_and(|receiver| receiver.is_address()),
        "and it is the same receiver"
    );
    assert!(
        list.find("nothing").is_none(),
        "and an unknown name finds nothing"
    );
}

#[test]
fn a_list_with_nothing_in_it_finds_nothing() {
    let list = ReceiverList::default();
    assert!(list.all().is_empty());
    assert!(list.find("anything").is_none());
}
