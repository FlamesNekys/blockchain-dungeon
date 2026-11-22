use std::fmt::Debug;

use chain::{
    ActionView, Block, BlockHeader, Decode, DecodeError, Encode, Hash, Transaction, TxView,
};
use game::{Action, Direction, PlayerId};

// Значение кодируется, разбирается обратно и должно совпасть с исходным.
fn round_trip<T>(value: &T)
where
    T: Encode + for<'a> Decode<'a> + PartialEq + Debug,
{
    let bytes = value.to_bytes();
    assert_eq!(T::from_bytes(&bytes).as_ref(), Ok(value));
}

// Любое начало правильных байтов, кроме целого, должно давать ошибку, а не остановку программы.
fn every_cut_is_an_error<T>(value: &T)
where
    T: Encode + for<'a> Decode<'a> + Debug,
{
    let bytes = value.to_bytes();
    for cut in 0..bytes.len() {
        assert!(
            T::from_bytes(&bytes[..cut]).is_err(),
            "обрезка до {cut} байтов должна быть ошибкой"
        );
    }
}

fn all_actions() -> Vec<Action> {
    vec![
        Action::Move(Direction::North),
        Action::Move(Direction::South),
        Action::Move(Direction::East),
        Action::Move(Direction::West),
        Action::Attack {
            target: PlayerId(2),
        },
        Action::PickUp,
        Action::UseItem {
            item: String::from("potion"),
        },
        Action::Give {
            to: PlayerId(2),
            item: String::from("меч"),
        },
        Action::Wait,
    ]
}

fn sample_block() -> Block {
    let transactions: Vec<Transaction> = all_actions()
        .into_iter()
        .zip(0_u64..)
        .map(|(action, nonce)| Transaction {
            sender: PlayerId(1),
            nonce,
            action,
        })
        .collect();
    let header = BlockHeader {
        parent: Hash::from_bytes([1; 32]),
        height: 77,
        state_root: Hash::from_bytes([2; 32]),
        tx_root: Block::tx_root(&transactions),
        nonce: u64::MAX,
    };
    Block::new(header, transactions)
}

#[test]
fn simple_values_survive_round_trip() {
    round_trip(&0_u8);
    round_trip(&u32::MAX);
    round_trip(&u64::MAX);
    round_trip(&i32::MIN);
    round_trip(&[1_u8, 2, 3, 4]);
    round_trip(&String::from("привет"));
    round_trip(&String::new());
    round_trip(&vec![1_u32, 2, 3]);
    round_trip(&Vec::<u64>::new());
    round_trip(&Some(5_u32));
    round_trip(&None::<u32>);
    round_trip(&vec![Some(String::from("a")), None]);
    round_trip(&Hash::of(b"abc"));
    round_trip(&PlayerId(7));
}

#[test]
fn chain_values_survive_round_trip() {
    for direction in [
        Direction::North,
        Direction::South,
        Direction::East,
        Direction::West,
    ] {
        round_trip(&direction);
    }
    for action in all_actions() {
        round_trip(&action);
        round_trip(&Transaction {
            sender: PlayerId(3),
            nonce: 9,
            action,
        });
    }
    round_trip(sample_block().header());
    round_trip(&sample_block());
    round_trip(&Block::genesis());
}

#[test]
fn cut_data_is_an_error_never_a_crash() {
    every_cut_is_an_error(&u64::MAX);
    every_cut_is_an_error(&String::from("привет"));
    every_cut_is_an_error(&vec![1_u32, 2, 3]);
    every_cut_is_an_error(&Some(5_u32));
    every_cut_is_an_error(&sample_block());
    for action in all_actions() {
        every_cut_is_an_error(&Transaction {
            sender: PlayerId(3),
            nonce: 9,
            action,
        });
    }
}

#[test]
fn empty_data_is_an_error() {
    assert_eq!(
        u8::from_bytes(&[]),
        Err(DecodeError::UnexpectedEnd {
            needed: 1,
            available: 0
        })
    );
    assert!(Block::from_bytes(&[]).is_err());
    assert!(Transaction::from_bytes(&[]).is_err());
}

#[test]
fn unknown_variant_numbers_are_errors() {
    assert_eq!(
        Direction::from_bytes(&[4]),
        Err(DecodeError::BadTag {
            what: "Direction",
            tag: 4
        })
    );
    assert_eq!(
        Action::from_bytes(&[6]),
        Err(DecodeError::BadTag {
            what: "Action",
            tag: 6
        })
    );
    assert_eq!(
        Option::<u8>::from_bytes(&[2, 0]),
        Err(DecodeError::BadTag {
            what: "Option",
            tag: 2
        })
    );
}

#[test]
fn extra_bytes_are_errors() {
    assert_eq!(u8::from_bytes(&[1, 2]), Err(DecodeError::TrailingBytes(1)));
    let mut bytes = Block::genesis().to_bytes();
    bytes.push(0);
    assert_eq!(
        Block::from_bytes(&bytes),
        Err(DecodeError::TrailingBytes(1))
    );
}

#[test]
fn broken_text_is_an_error() {
    assert_eq!(
        String::from_bytes(&[1, 0, 0, 0, 0xff]),
        Err(DecodeError::BadUtf8)
    );
    assert_eq!(
        Action::from_bytes(&[3, 1, 0, 0, 0, 0xff]),
        Err(DecodeError::BadUtf8)
    );
}

#[test]
fn huge_declared_count_does_not_reserve_memory() {
    // В данных заявлено четыре миллиарда элементов, а самих элементов нет.
    let bytes = [0xff, 0xff, 0xff, 0xff];
    assert!(Vec::<u64>::from_bytes(&bytes).is_err());
    assert!(Vec::<Transaction>::from_bytes(&bytes).is_err());
}

#[test]
fn borrowed_text_points_into_the_bytes() {
    let bytes = "sword".to_bytes();
    let text = <&str>::from_bytes(&bytes).expect("байты правильные");
    assert_eq!(text, "sword");
    assert!(bytes.as_ptr_range().contains(&text.as_ptr()));
}

#[test]
fn transaction_view_borrows_item_name() {
    let transaction = Transaction {
        sender: PlayerId(1),
        nonce: 4,
        action: Action::UseItem {
            item: String::from("potion"),
        },
    };
    let bytes = transaction.to_bytes();
    let view = TxView::from_bytes(&bytes).expect("байты правильные");
    assert_eq!(
        view,
        TxView {
            sender: PlayerId(1),
            nonce: 4,
            action: ActionView::UseItem { item: "potion" }
        }
    );
    let ActionView::UseItem { item } = view.action else {
        panic!("ожидалось использование предмета");
    };
    assert!(bytes.as_ptr_range().contains(&item.as_ptr()));
    assert_eq!(view.to_transaction(), transaction);
}
