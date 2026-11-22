use chain::{
    ActionView, Block, BlockView, DecodeError, Encode, Ledger, MemoryStorage, Transaction, TxView,
};
use game::{Action, Direction, PlayerId};

fn tx(sender: u32, nonce: u64, action: Action) -> Transaction {
    Transaction {
        sender: PlayerId(sender),
        nonce,
        action,
    }
}

fn ledger_with_two_blocks() -> Ledger<MemoryStorage> {
    let mut ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let batches = [
        vec![
            tx(1, 0, Action::Move(Direction::East)),
            tx(2, 0, Action::Wait),
        ],
        vec![
            tx(1, 1, Action::Move(Direction::East)),
            tx(1, 2, Action::PickUp),
            tx(
                1,
                3,
                Action::UseItem {
                    item: String::from("sword"),
                },
            ),
        ],
    ];
    for batch in batches {
        let (block, rejected) = ledger.build_block(&batch);
        assert_eq!(rejected.len(), 0);
        ledger.add_block(block).expect("блок верен");
    }
    ledger
}

fn tip_block(ledger: &Ledger<MemoryStorage>) -> &Block {
    ledger
        .block_at_height(ledger.height())
        .expect("последний блок есть")
}

#[test]
fn view_reads_header_and_count() {
    let ledger = ledger_with_two_blocks();
    let block = tip_block(&ledger);
    let bytes = block.to_bytes();
    let view = BlockView::parse(&bytes).expect("байты правильные");
    assert_eq!(view.header(), block.header());
    assert_eq!(view.len(), 3);
    assert!(!view.is_empty());
}

#[test]
fn view_of_genesis_is_empty() {
    let bytes = Block::genesis().to_bytes();
    let view = BlockView::parse(&bytes).expect("байты правильные");
    assert!(view.is_empty());
    assert_eq!(view.transactions().count(), 0);
}

#[test]
fn transactions_are_decoded_on_demand() {
    let ledger = ledger_with_two_blocks();
    let block = tip_block(&ledger);
    let bytes = block.to_bytes();
    let view = BlockView::parse(&bytes).expect("байты правильные");
    let decoded: Vec<Transaction> = view
        .transactions()
        .map(|item| item.expect("транзакция правильная").to_transaction())
        .collect();
    assert_eq!(decoded, block.transactions());
    let last = view
        .transactions()
        .last()
        .expect("транзакции есть")
        .expect("транзакция правильная");
    assert_eq!(
        last,
        TxView {
            sender: PlayerId(1),
            nonce: 3,
            action: ActionView::UseItem { item: "sword" }
        }
    );
}

#[test]
fn views_outlive_the_block_view() {
    let ledger = ledger_with_two_blocks();
    let bytes = tip_block(&ledger).to_bytes();
    let first = {
        let view = BlockView::parse(&bytes).expect("байты правильные");
        view.transactions()
            .next()
            .expect("транзакции есть")
            .expect("транзакция правильная")
    };
    // Взгляда на блок уже нет, а взгляд на транзакцию жив: оба одолжены у одних и тех же байтов.
    assert_eq!(first.nonce, 1);
}

#[test]
fn damaged_body_stops_iteration_with_error() {
    let ledger = ledger_with_two_blocks();
    let mut bytes = tip_block(&ledger).to_bytes();
    bytes.truncate(bytes.len() - 3);
    let view = BlockView::parse(&bytes).expect("заголовок цел");
    let items: Vec<Result<TxView<'_>, DecodeError>> = view.transactions().collect();
    assert_eq!(items.len(), 3);
    assert!(items[0].is_ok());
    assert!(items[1].is_ok());
    assert!(items[2].is_err());
}

#[test]
fn cut_header_is_an_error() {
    let bytes = Block::genesis().to_bytes();
    assert!(BlockView::parse(&bytes[..50]).is_err());
    assert!(BlockView::parse(&[]).is_err());
}

#[test]
fn transactions_of_player_borrow_from_ledger() {
    let ledger = ledger_with_two_blocks();
    let newest: &Transaction = ledger
        .transactions_of(PlayerId(1))
        .next()
        .expect("у игрока есть ходы");
    assert_eq!(newest.nonce, 3);
    let stored = &tip_block(&ledger).transactions()[2];
    // Это та самая транзакция, что лежит в хранилище, а не её копия.
    assert!(std::ptr::eq(newest, stored));
}
