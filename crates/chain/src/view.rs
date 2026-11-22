use game::{Action, Direction, PlayerId};

use crate::{BlockHeader, DecodeError, Reader, Transaction, decode::Decode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionView<'a> {
    Move(Direction),
    Attack { target: PlayerId },
    PickUp,
    UseItem { item: &'a str },
    Give { to: PlayerId, item: &'a str },
    Wait,
}

impl ActionView<'_> {
    #[must_use]
    pub fn to_action(&self) -> Action {
        match *self {
            ActionView::Move(direction) => Action::Move(direction),
            ActionView::UseItem { item } => Action::UseItem {
                item: item.to_owned(),
            },
            ActionView::Attack { target } => Action::Attack { target },
            ActionView::Give { to, item } => Action::Give {
                to,
                item: item.to_owned(),
            },
            ActionView::PickUp => Action::PickUp,
            ActionView::Wait => Action::Wait,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxView<'a> {
    pub sender: PlayerId,
    pub nonce: u64,
    pub action: ActionView<'a>,
}

impl TxView<'_> {
    #[must_use]
    pub fn to_transaction(&self) -> Transaction {
        Transaction {
            sender: self.sender,
            nonce: self.nonce,
            action: self.action.to_action(),
        }
    }
}

impl<'a> Decode<'a> for ActionView<'a> {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let action = match reader.read_u8()? {
            0 => ActionView::Move(Direction::decode(reader)?),
            1 => ActionView::Attack {
                target: PlayerId::decode(reader)?,
            },
            2 => ActionView::PickUp,
            3 => ActionView::UseItem {
                item: reader.read_str()?,
            },
            4 => ActionView::Give {
                to: PlayerId::decode(reader)?,
                item: reader.read_str()?,
            },
            5 => ActionView::Wait,
            tag => {
                return Err(DecodeError::BadTag {
                    what: "Action",
                    tag,
                });
            }
        };
        Ok(action)
    }
}

impl<'a> Decode<'a> for TxView<'a> {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        Ok(Self {
            sender: PlayerId::decode(reader)?,
            nonce: reader.read_u64()?,
            action: ActionView::decode(reader)?,
        })
    }
}

pub struct BlockView<'a> {
    header: BlockHeader,
    count: usize,
    body: &'a [u8],
}

pub struct TxIter<'a> {
    reader: Reader<'a>,
    left: usize,
}

impl<'a> BlockView<'a> {
    /// # Errors
    ///
    /// [`DecodeError`], если заголовок или число транзакций оборваны.
    pub fn parse(bytes: &'a [u8]) -> Result<BlockView<'a>, DecodeError> {
        let mut reader = Reader::new(bytes);
        let header = BlockHeader::decode(&mut reader)?;
        let count = reader.read_len()?;
        let body = reader.read_bytes(reader.remaining())?;
        Ok(BlockView {
            header,
            count,
            body,
        })
    }

    #[must_use]
    pub fn header(&self) -> &BlockHeader {
        &self.header
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.count
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[must_use]
    pub fn transactions(&self) -> TxIter<'a> {
        TxIter {
            reader: Reader::new(self.body),
            left: self.count,
        }
    }
}

impl<'a> Iterator for TxIter<'a> {
    type Item = Result<TxView<'a>, DecodeError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.left = self.left.checked_sub(1)?;
        let item = TxView::decode(&mut self.reader);
        if item.is_err() {
            self.left = 0;
        }
        Some(item)
    }
}
