use chain::{Block, Decode, DecodeError, Encode, Hash, SecretKey, Transaction};
use game::{Action, Direction, PlayerId};
use node::Message;

fn sample_transaction() -> chain::SignedTransaction {
    SecretKey::training(PlayerId(1)).sign(Transaction {
        sender: PlayerId(1),
        nonce: 3,
        action: Action::Move(Direction::East),
    })
}

fn every_message() -> Vec<Message> {
    vec![
        Message::Hello {
            height: 7,
            tip: Hash::of(b"tip"),
        },
        Message::NewTx(sample_transaction()),
        Message::NewBlock(Block::genesis()),
        Message::GetBlocks { from: 5, count: 32 },
        Message::Blocks(vec![Block::genesis(), Block::genesis()]),
        Message::Ping(11),
        Message::Pong(11),
        Message::GetStatus {
            player: PlayerId(2),
        },
        Message::Status {
            height: 4,
            tip: Hash::of(b"tip"),
            state_root: Hash::of(b"state"),
            next_nonce: 9,
            map: String::from("#.#\n"),
        },
    ]
}

#[test]
fn every_message_survives_the_round_trip() {
    for message in every_message() {
        let bytes = message.to_bytes();
        assert_eq!(Message::from_bytes(&bytes), Ok(message));
    }
}

#[test]
fn first_byte_is_the_variant_number() {
    let tags: Vec<u8> = every_message()
        .iter()
        .map(|message| message.to_bytes()[0])
        .collect();
    assert_eq!(tags, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn hello_has_a_fixed_layout() {
    let hello = Message::Hello {
        height: 0x0102,
        tip: Hash::ZERO,
    };
    let mut expected = vec![0, 0x02, 0x01, 0, 0, 0, 0, 0, 0];
    expected.extend_from_slice(&[0; 32]);
    assert_eq!(hello.to_bytes(), expected);
}

#[test]
fn ping_and_get_blocks_have_fixed_layouts() {
    assert_eq!(Message::Ping(1).to_bytes(), [5, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        Message::GetBlocks { from: 2, count: 3 }.to_bytes(),
        [3, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0]
    );
}

#[test]
fn unknown_variant_number_is_an_error() {
    assert_eq!(
        Message::from_bytes(&[9]),
        Err(DecodeError::BadTag {
            what: "Message",
            tag: 9
        })
    );
}

#[test]
fn cut_and_padded_messages_are_errors() {
    let bytes = Message::Ping(1).to_bytes();
    assert!(matches!(
        Message::from_bytes(&bytes[..bytes.len() - 1]),
        Err(DecodeError::UnexpectedEnd { .. })
    ));
    let mut padded = bytes;
    padded.push(0);
    assert_eq!(
        Message::from_bytes(&padded),
        Err(DecodeError::TrailingBytes(1))
    );
    assert!(Message::from_bytes(&[]).is_err());
}

#[test]
fn huge_declared_block_count_is_an_error_not_a_crash() {
    // Вариант «блоки» с заявленным числом блоков четыре миллиарда и без единого блока.
    let bytes = [4, 0xff, 0xff, 0xff, 0xff];
    assert!(matches!(
        Message::from_bytes(&bytes),
        Err(DecodeError::UnexpectedEnd { .. })
    ));
}
