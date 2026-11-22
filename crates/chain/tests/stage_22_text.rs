use chain::{ActionView, ParseError, Transaction, TxView, parse_line};
use game::{Action, Direction, PlayerId};

#[test]
fn every_action_is_parsed() {
    let cases = [
        ("1 0 move north", ActionView::Move(Direction::North)),
        ("1 0 move south", ActionView::Move(Direction::South)),
        ("1 0 move east", ActionView::Move(Direction::East)),
        ("1 0 move west", ActionView::Move(Direction::West)),
        (
            "1 0 attack 2",
            ActionView::Attack {
                target: PlayerId(2),
            },
        ),
        ("1 0 pick", ActionView::PickUp),
        ("1 0 use potion", ActionView::UseItem { item: "potion" }),
        (
            "1 0 give 2 sword",
            ActionView::Give {
                to: PlayerId(2),
                item: "sword",
            },
        ),
        ("1 0 wait", ActionView::Wait),
    ];
    for (line, action) in cases {
        assert_eq!(
            parse_line(line),
            Ok(TxView {
                sender: PlayerId(1),
                nonce: 0,
                action
            }),
            "строка: {line}"
        );
    }
}

#[test]
fn sender_and_nonce_are_read_as_numbers() {
    let view = parse_line("42 18446744073709551615 wait").expect("строка правильная");
    assert_eq!(view.sender, PlayerId(42));
    assert_eq!(view.nonce, u64::MAX);
}

#[test]
fn extra_spaces_do_not_matter() {
    assert_eq!(
        parse_line("  1   3  give   2   sword  "),
        parse_line("1 3 give 2 sword")
    );
}

#[test]
fn item_name_is_a_slice_of_the_line() {
    let line = String::from("1 0 use potion");
    let view = parse_line(&line).expect("строка правильная");
    let ActionView::UseItem { item } = view.action else {
        panic!("ожидалось использование предмета");
    };
    // Адрес названия предмета лежит внутри исходной строки: текст не копировался.
    assert!(line.as_bytes().as_ptr_range().contains(&item.as_ptr()));
}

#[test]
fn view_becomes_owned_transaction() {
    let transaction = {
        let line = String::from("2 7 give 1 sword");
        let view = parse_line(&line).expect("строка правильная");
        view.to_transaction()
    };
    // Исходной строки уже нет, а транзакция живёт: она владеет своим текстом.
    let expected = Transaction {
        sender: PlayerId(2),
        nonce: 7,
        action: Action::Give {
            to: PlayerId(1),
            item: String::from("sword"),
        },
    };
    assert_eq!(transaction, expected);
}

#[test]
fn problems_are_reported_with_the_offending_word() {
    assert_eq!(parse_line(""), Err(ParseError::Empty));
    assert_eq!(parse_line("   "), Err(ParseError::Empty));
    assert_eq!(
        parse_line("anna 0 wait"),
        Err(ParseError::BadSender("anna"))
    );
    assert_eq!(parse_line("-1 0 wait"), Err(ParseError::BadSender("-1")));
    assert_eq!(parse_line("1"), Err(ParseError::MissingNonce));
    assert_eq!(parse_line("1 x wait"), Err(ParseError::BadNonce("x")));
    assert_eq!(parse_line("1 0"), Err(ParseError::MissingVerb));
    assert_eq!(parse_line("1 0 fly"), Err(ParseError::UnknownVerb("fly")));
    assert_eq!(
        parse_line("1 0 move up"),
        Err(ParseError::UnknownDirection("up"))
    );
    assert_eq!(
        parse_line("1 0 attack boris"),
        Err(ParseError::BadTarget("boris"))
    );
    assert_eq!(
        parse_line("1 0 give x sword"),
        Err(ParseError::BadTarget("x"))
    );
}

#[test]
fn missing_and_extra_arguments_are_reported() {
    assert_eq!(parse_line("1 0 move"), Err(ParseError::MissingArgument));
    assert_eq!(parse_line("1 0 attack"), Err(ParseError::MissingArgument));
    assert_eq!(parse_line("1 0 use"), Err(ParseError::MissingArgument));
    assert_eq!(parse_line("1 0 give 2"), Err(ParseError::MissingArgument));
    assert_eq!(
        parse_line("1 0 wait now"),
        Err(ParseError::ExtraArgument("now"))
    );
    assert_eq!(
        parse_line("1 0 pick sword"),
        Err(ParseError::ExtraArgument("sword"))
    );
    assert_eq!(
        parse_line("1 0 move north fast"),
        Err(ParseError::ExtraArgument("fast"))
    );
}

#[test]
fn error_text_shows_the_word() {
    let line = String::from("1 0 fly");
    let Err(error) = parse_line(&line) else {
        panic!("строка неправильная");
    };
    assert!(error.to_string().contains("fly"));
}
