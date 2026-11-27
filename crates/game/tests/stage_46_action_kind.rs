use game::{Action, ActionKind, Direction, PlayerId};

#[test]
fn table_lists_every_kind_in_order() {
    assert_eq!(
        ActionKind::ALL,
        [
            ActionKind::Move,
            ActionKind::Attack,
            ActionKind::PickUp,
            ActionKind::UseItem,
            ActionKind::Give,
            ActionKind::Wait,
        ]
    );
}

#[test]
fn every_kind_has_its_word() {
    let words: Vec<&str> = ActionKind::ALL.iter().map(|kind| kind.verb()).collect();
    assert_eq!(words, ["move", "attack", "pick", "use", "give", "wait"]);
}

#[test]
fn word_turns_back_into_the_same_kind() {
    for kind in ActionKind::ALL {
        assert_eq!(ActionKind::parse_verb(kind.verb()), Some(*kind));
    }
}

#[test]
fn unknown_word_is_not_a_kind() {
    assert_eq!(ActionKind::parse_verb("fly"), None);
    assert_eq!(ActionKind::parse_verb(""), None);
    assert_eq!(ActionKind::parse_verb("Move"), None);
    assert_eq!(ActionKind::parse_verb("move "), None);
}

#[test]
fn words_do_not_repeat() {
    for (index, first) in ActionKind::ALL.iter().enumerate() {
        for second in &ActionKind::ALL[index + 1..] {
            assert_ne!(first.verb(), second.verb());
        }
    }
}

#[test]
fn every_action_knows_its_kind() {
    let actions = [
        (Action::Move(Direction::North), ActionKind::Move),
        (
            Action::Attack {
                target: PlayerId(2),
            },
            ActionKind::Attack,
        ),
        (Action::PickUp, ActionKind::PickUp),
        (
            Action::UseItem {
                item: String::from("potion"),
            },
            ActionKind::UseItem,
        ),
        (
            Action::Give {
                to: PlayerId(2),
                item: String::from("sword"),
            },
            ActionKind::Give,
        ),
        (Action::Wait, ActionKind::Wait),
    ];
    for (action, kind) in actions {
        assert_eq!(action.kind(), kind);
    }
}

#[test]
fn verb_is_usable_in_constants() {
    const WAIT_WORD: &str = ActionKind::Wait.verb();
    assert_eq!(WAIT_WORD, "wait");
}
