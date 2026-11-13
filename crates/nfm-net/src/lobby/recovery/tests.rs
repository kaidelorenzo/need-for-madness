use super::*;
use crate::lobby::{Member, Settings};

fn replica() -> Replica {
    let members: Vec<_> = (1..=5)
        .map(|id| Member {
            id,
            address: format!("127.0.0.1:{}", 10000 + id)
                .parse::<std::net::SocketAddr>()
                .unwrap()
                .into(),
            selection: nfm_sim::player::PlayerSelection::default(),
            ready: false,
        })
        .collect();
    let mut replica = Replica {
        key: [0; 32],
        room: 1,
        epoch: 1,
        primary: Endpoint {
            nonce: 1,
            address: members[0].address,
        },
        view: View {
            kind: Kind::Casual,
            owner: 1,
            departed: vec![],
            room_key: None,
            listed: true,
            visibility_revision: 0,
            settings: Settings::default(),
            generation: 1,
            settings_revision: 0,
            spectators: vec![],
            members,
        },
        verifiers: (1..=5)
            .map(|id| (id, *blake3::hash(credential(id).as_bytes()).as_bytes()))
            .collect(),
        frozen: false,
        payload: None,
    };
    replica.key = replica.digest();
    replica
}
fn credential(id: u64) -> String {
    format!("{id:032x}")
}
fn request(replica: &Replica, id: u64, term: u64) -> Request {
    Request {
        base: replica.id(),
        term,
        candidate: Endpoint {
            nonce: id,
            address: replica
                .view
                .members
                .iter()
                .find(|m| m.id == id)
                .unwrap()
                .address,
        },
        credential: credential(id),
    }
}

#[test]
fn a_voter_cannot_elect_two_candidates_in_one_term() {
    let replica = replica();
    let mut ballot = Ballot::default();
    assert!(ballot.grant(&request(&replica, 2, 2), &replica));
    assert!(ballot.grant(&request(&replica, 2, 2), &replica));
    assert!(!ballot.grant(&request(&replica, 3, 2), &replica));
    assert!(ballot.grant(&request(&replica, 3, 3), &replica));
    assert!(!ballot.grant(&request(&replica, 2, 2), &replica));
}

#[test]
fn a_partition_needs_a_majority_of_the_committed_drivers() {
    let replica = replica();
    let request = request(&replica, 2, 2);
    let mut ballot = Ballot::default();
    assert!(ballot.grant(&request, &replica));
    ballot.grants.extend([2, 3]);
    assert!(ballot.certificate(&replica, request.candidate).is_none());
    ballot.grants.insert(4);
    let certificate = ballot.certificate(&replica, request.candidate).unwrap();
    assert!(certificate.valid(&replica));
    for voters in [vec![2, 2, 3], vec![2, 3, 99], vec![2, 3]] {
        assert!(
            !Certificate {
                voters,
                ..certificate.clone()
            }
            .valid(&replica)
        );
    }
    assert!(
        !Certificate {
            term: 1,
            ..certificate.clone()
        }
        .valid(&replica)
    );
    assert!(
        !Certificate {
            base: [0; 32],
            ..certificate
        }
        .valid(&replica)
    );
}

#[test]
fn unknown_or_unauthenticated_candidates_cannot_vote() {
    let replica = replica();
    let mut ballot = Ballot::default();
    let mut forged = request(&replica, 2, 2);
    forged.credential = credential(3);
    assert!(!ballot.grant(&forged, &replica));
    forged = request(&replica, 2, 2);
    forged.base = [0; 32];
    assert!(!ballot.grant(&forged, &replica));
    assert!(!ballot.grant(&request(&replica, 1, 2), &replica));
    forged = request(&replica, 2, 2);
    forged.candidate.address = forged.candidate.address.with_port(9999);
    assert!(!ballot.grant(&forged, &replica));
    assert_eq!(ballot.term, 0);
}
