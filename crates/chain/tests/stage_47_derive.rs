use chain::{Block, BlockHeader, ChainState, Encode, Hash, SecretKey, Transaction};
use game::{Action, Direction, PlayerId};

#[derive(Encode)]
struct Sample {
    small: u8,
    number: u32,
    name: String,
}

#[derive(Encode)]
struct Outer {
    first: Sample,
    marks: Vec<u8>,
    note: Option<String>,
}

#[derive(Encode)]
struct Borrowed<'a> {
    name: &'a str,
    id: u64,
}

#[derive(Encode)]
struct Pair<T: Encode> {
    left: T,
    right: T,
}

#[derive(Encode)]
struct Empty {}

#[test]
fn fields_are_encoded_in_declaration_order() {
    let sample = Sample {
        small: 7,
        number: 0x0102_0304,
        name: String::from("ab"),
    };
    assert_eq!(sample.to_bytes(), [7, 4, 3, 2, 1, 2, 0, 0, 0, b'a', b'b']);
}

#[test]
fn nested_structs_use_their_own_implementations() {
    let outer = Outer {
        first: Sample {
            small: 1,
            number: 2,
            name: String::new(),
        },
        marks: vec![9, 8],
        note: None,
    };
    assert_eq!(
        outer.to_bytes(),
        [1, 2, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 9, 8, 0]
    );
}

#[test]
fn structs_with_lifetimes_and_type_parameters_work() {
    let borrowed = Borrowed { name: "x", id: 5 };
    assert_eq!(
        borrowed.to_bytes(),
        [1, 0, 0, 0, b'x', 5, 0, 0, 0, 0, 0, 0, 0]
    );
    let pair = Pair {
        left: 1_u32,
        right: 2_u32,
    };
    assert_eq!(pair.to_bytes(), [1, 0, 0, 0, 2, 0, 0, 0]);
}

#[test]
fn struct_without_fields_encodes_to_nothing() {
    assert_eq!(Empty {}.to_bytes().len(), 0);
}

#[test]
fn derived_digest_matches_hash_of_bytes() {
    let sample = Sample {
        small: 1,
        number: 2,
        name: String::from("z"),
    };
    assert_eq!(sample.digest(), Hash::of(&sample.to_bytes()));
}

#[test]
fn transaction_bytes_did_not_change() {
    let transaction = Transaction {
        sender: PlayerId(1),
        nonce: 3,
        action: Action::Move(Direction::East),
    };
    assert_eq!(
        transaction.to_bytes(),
        [1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 2]
    );
}

#[test]
fn header_is_still_112_bytes_in_the_same_order() {
    let header = BlockHeader {
        parent: Hash::from_bytes([1; 32]),
        height: 2,
        state_root: Hash::from_bytes([3; 32]),
        tx_root: Hash::from_bytes([4; 32]),
        nonce: 5,
    };
    let bytes = header.to_bytes();
    assert_eq!(bytes.len(), 112);
    assert_eq!(&bytes[..32], &[1; 32]);
    assert_eq!(&bytes[32..40], &2_u64.to_le_bytes());
    assert_eq!(&bytes[40..72], &[3; 32]);
    assert_eq!(&bytes[72..104], &[4; 32]);
    assert_eq!(&bytes[104..], &5_u64.to_le_bytes());
}

#[test]
fn pinned_sums_did_not_change() {
    assert_eq!(
        Block::genesis().hash().to_string(),
        "07980648143f1e6eab0bd4838dd5a9d05c31cbd6579af0c391f6cc6eda9cf0ec"
    );
    assert_eq!(
        ChainState::genesis().digest().to_string(),
        "38180e2c7806b0aa37045b575273c80ae587c4f788467f4762a876fa67485ec7"
    );
    assert_eq!(
        Block::tx_root(&[]).to_string(),
        "df3f619804a92fdb4057192dc43dd748ea778adc52bc498ce80524c014b81119"
    );
}

#[test]
fn signed_transaction_is_transaction_then_signature() {
    let transaction = Transaction {
        sender: PlayerId(1),
        nonce: 0,
        action: Action::Wait,
    };
    let signed = SecretKey::training(PlayerId(1)).sign(transaction.clone());
    let bytes = signed.to_bytes();
    let plain = transaction.to_bytes();
    assert_eq!(bytes.len(), plain.len() + 64);
    assert_eq!(&bytes[..plain.len()], plain.as_slice());
    assert_eq!(&bytes[plain.len()..], signed.signature.as_bytes());
}
