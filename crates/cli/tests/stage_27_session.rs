use std::fs;

use chain::{
    Block, ChainError, FileStorage, MemoryStorage, Storage, Transaction, TxError, parse_line,
};
use cli::{Session, parse_command};
use game::{Action, Event, GameError, PlayerId, Position};

fn play(session: &mut Session<impl Storage>, line: &str) -> Result<Vec<Event>, ChainError> {
    session.play(parse_command(line).expect("команда правильная"))
}

#[test]
fn new_session_starts_from_genesis() {
    let session = Session::new(MemoryStorage::new()).expect("пустое хранилище годится");
    assert_eq!(session.ledger().height(), 0);
    assert_eq!(session.ledger().tip(), Block::genesis().hash());
}

#[test]
fn every_command_becomes_a_block() {
    let mut session = Session::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let events = play(&mut session, "1 move east").expect("ход разрешён");
    assert_eq!(
        events,
        vec![Event::Moved {
            player: PlayerId(1),
            to: Position { x: 2, y: 1 }
        }]
    );
    play(&mut session, "2 wait").expect("ход разрешён");
    play(&mut session, "1 move east").expect("ход разрешён");
    assert_eq!(session.ledger().height(), 3);
    assert_eq!(session.ledger().storage().len(), 4);
    assert_eq!(session.ledger().state().next_nonce(PlayerId(1)), 2);
    assert_eq!(session.ledger().state().next_nonce(PlayerId(2)), 1);
    let last = session.ledger().block_at_height(3).expect("блок есть");
    assert_eq!(last.transactions().len(), 1);
    assert_eq!(last.transactions()[0].nonce, 1);
}

#[test]
fn refused_command_adds_no_block() {
    let mut session = Session::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let outcome = play(&mut session, "1 move north");
    assert_eq!(
        outcome,
        Err(ChainError::Transaction {
            index: 0,
            source: TxError::Game(GameError::Wall)
        })
    );
    assert_eq!(session.ledger().height(), 0);
    assert_eq!(session.ledger().state().next_nonce(PlayerId(1)), 0);
}

#[test]
fn raw_transaction_needs_right_number() {
    let mut session = Session::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let early = parse_line("1 5 wait")
        .expect("строка правильная")
        .to_transaction();
    assert_eq!(
        session.submit(early),
        Err(ChainError::Transaction {
            index: 0,
            source: TxError::BadNonce {
                expected: 0,
                got: 5
            }
        })
    );
    let right = parse_line("1 0 wait")
        .expect("строка правильная")
        .to_transaction();
    assert_eq!(
        session.submit(right.clone()),
        Ok(vec![Event::Waited {
            player: PlayerId(1)
        }])
    );
    assert_eq!(
        session.submit(right),
        Err(ChainError::Transaction {
            index: 0,
            source: TxError::BadNonce {
                expected: 1,
                got: 0
            }
        })
    );
    assert_eq!(session.ledger().height(), 1);
}

#[test]
fn submitted_transaction_is_stored_as_is() {
    let mut session = Session::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let transaction = Transaction {
        sender: PlayerId(2),
        nonce: 0,
        action: Action::Wait,
    };
    session.submit(transaction.clone()).expect("ход разрешён");
    let block = session.ledger().block_at_height(1).expect("блок есть");
    assert_eq!(block.transactions(), [transaction]);
}

#[test]
fn game_continues_from_file() {
    let path = std::env::temp_dir().join(format!("dungeon-{}-session.blocks", std::process::id()));
    let _ = fs::remove_file(&path);
    let state = {
        let mut session =
            Session::new(FileStorage::open(&path).expect("файл создаётся")).expect("файл пуст");
        play(&mut session, "1 move east").expect("ход разрешён");
        play(&mut session, "1 move east").expect("ход разрешён");
        play(&mut session, "1 pick").expect("ход разрешён");
        session.ledger().state().clone()
    };
    let mut session = Session::new(FileStorage::open(&path).expect("файл читается"))
        .expect("цепочка в файле верна");
    assert_eq!(session.ledger().height(), 3);
    assert_eq!(session.ledger().state(), &state);
    let events = play(&mut session, "1 use sword").expect("меч подобран в прошлый раз");
    assert_eq!(
        events,
        vec![Event::Equipped {
            player: PlayerId(1),
            item: String::from("sword")
        }]
    );
    fs::remove_file(&path).expect("файл удаляется");
}
