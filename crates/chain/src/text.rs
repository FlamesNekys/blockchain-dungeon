use std::str::SplitWhitespace;

use game::{ActionKind, Direction, PlayerId};
use thiserror::Error;

use crate::{ActionView, TxView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ParseError<'a> {
    #[error("пустой ввод")]
    Empty,
    #[error("неправильный номер игрока: {0}")]
    BadSender(&'a str),
    #[error("отсутствует номер хода")]
    MissingNonce,
    #[error("неправильный номер хода: {0}")]
    BadNonce(&'a str),
    #[error("отсутствует действие")]
    MissingVerb,
    #[error("неправильное действие: {0}")]
    UnknownVerb(&'a str),
    #[error("неправильное направление: {0}")]
    UnknownDirection(&'a str),
    #[error("неправильная цель: {0}")]
    BadTarget(&'a str),
    #[error("отсутствует аргумент")]
    MissingArgument,
    #[error("лишние аргументы: {0}")]
    ExtraArgument(&'a str),
}

/// # Errors
///
/// [`ParseError`] с первым словом, которое не удалось разобрать; ошибка одолжена у `line`.
pub fn parse_line(line: &str) -> Result<TxView<'_>, ParseError<'_>> {
    let mut words = line.split_whitespace();
    let sender_word = words.next().ok_or(ParseError::Empty)?;
    let sender = PlayerId(
        sender_word
            .parse()
            .map_err(|_| ParseError::BadSender(sender_word))?,
    );
    let nonce_word = words.next().ok_or(ParseError::MissingNonce)?;
    let nonce = nonce_word
        .parse()
        .map_err(|_| ParseError::BadNonce(nonce_word))?;
    let verb = words.next().ok_or(ParseError::MissingVerb)?;
    let action = parse_action(verb, &mut words)?;
    if let Some(extra) = words.next() {
        return Err(ParseError::ExtraArgument(extra));
    }
    Ok(TxView {
        sender,
        nonce,
        action,
    })
}

fn parse_action<'a>(
    verb: &'a str,
    words: &mut SplitWhitespace<'a>,
) -> Result<ActionView<'a>, ParseError<'a>> {
    let kind = ActionKind::parse_verb(verb).ok_or(ParseError::UnknownVerb(verb))?;
    let action = match kind {
        ActionKind::Move => ActionView::Move(parse_direction(next_word(words)?)?),
        ActionKind::UseItem => ActionView::UseItem {
            item: next_word(words)?,
        },
        ActionKind::Attack => ActionView::Attack {
            target: parse_target(next_word(words)?)?,
        },
        ActionKind::Give => ActionView::Give {
            to: parse_target(next_word(words)?)?,
            item: next_word(words)?,
        },
        ActionKind::PickUp => ActionView::PickUp,
        ActionKind::Wait => ActionView::Wait,
    };
    Ok(action)
}

fn next_word<'a>(words: &mut SplitWhitespace<'a>) -> Result<&'a str, ParseError<'a>> {
    words.next().ok_or(ParseError::MissingArgument)
}

fn parse_direction(word: &str) -> Result<Direction, ParseError<'_>> {
    let direction = match word {
        "north" => Direction::North,
        "south" => Direction::South,
        "east" => Direction::East,
        "west" => Direction::West,
        other => return Err(ParseError::UnknownDirection(other)),
    };
    Ok(direction)
}

fn parse_target(word: &str) -> Result<PlayerId, ParseError<'_>> {
    let id = word.parse().map_err(|_| ParseError::BadTarget(word))?;
    Ok(PlayerId(id))
}
