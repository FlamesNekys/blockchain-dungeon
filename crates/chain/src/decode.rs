use game::{Action, Direction, PlayerId};
use thiserror::Error;

use crate::{ActionView, Block, BlockHeader, Hash, Transaction, TxView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DecodeError {
    #[error("данные оборвались: нужно: {needed}, доступно: {available}")]
    UnexpectedEnd { needed: usize, available: usize },
    #[error("неизвестный номер варианта: тип: {what}, номер: {tag}")]
    BadTag { what: &'static str, tag: u8 },
    #[error("байты строки не образуют правильный текст")]
    BadUtf8,
    #[error("после значения остались лишние байты: {0}")]
    TrailingBytes(usize),
}

#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf }
    }

    #[must_use]
    pub fn remaining(&self) -> usize {
        self.buf.len()
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если непрочитанных байтов меньше, чем `count`.
    pub fn read_bytes(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        let Some((head, tail)) = self.buf.split_at_checked(count) else {
            return Err(DecodeError::UnexpectedEnd {
                needed: count,
                available: self.buf.len(),
            });
        };
        self.buf = tail;
        Ok(head)
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если непрочитанных байтов меньше `N`.
    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let Some((head, tail)) = self.buf.split_first_chunk::<N>() else {
            return Err(DecodeError::UnexpectedEnd {
                needed: N,
                available: self.buf.len(),
            });
        };
        self.buf = tail;
        Ok(*head)
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если данные кончились раньше числа.
    pub fn read_u8(&mut self) -> Result<u8, DecodeError> {
        let [byte] = self.read_array()?;
        Ok(byte)
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если данные кончились раньше числа.
    pub fn read_u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.read_array()?))
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если данные кончились раньше числа.
    pub fn read_u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.read_array()?))
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если данные кончились раньше числа.
    pub fn read_i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.read_array()?))
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если данные кончились раньше длины.
    pub fn read_len(&mut self) -> Result<usize, DecodeError> {
        let len = self.read_u32()?;
        usize::try_from(len).map_err(|_| DecodeError::UnexpectedEnd {
            needed: usize::MAX,
            available: self.remaining(),
        })
    }

    /// # Errors
    ///
    /// [`DecodeError::UnexpectedEnd`], если строка оборвана;
    /// [`DecodeError::BadUtf8`], если её байты не являются правильным UTF-8.
    pub fn read_str(&mut self) -> Result<&'a str, DecodeError> {
        let len = self.read_len()?;
        let bytes = self.read_bytes(len)?;
        std::str::from_utf8(bytes).map_err(|_| DecodeError::BadUtf8)
    }

    /// # Errors
    ///
    /// [`DecodeError::TrailingBytes`], если остались непрочитанные байты.
    pub fn finish(self) -> Result<(), DecodeError> {
        let size = self.remaining();
        if size == 0 {
            Ok(())
        } else {
            Err(DecodeError::TrailingBytes(size))
        }
    }
}

pub trait Decode<'a>: Sized {
    /// # Errors
    ///
    /// [`DecodeError`], если байты оборваны или не описывают значение этого типа.
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError>;

    /// # Errors
    ///
    /// Те же, что у [`Decode::decode`], и [`DecodeError::TrailingBytes`],
    /// если после значения остались байты.
    fn from_bytes(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let value = Self::decode(&mut reader)?;
        reader.finish()?;
        Ok(value)
    }
}

impl<'a> Decode<'a> for u32 {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_u32()
    }
}

impl<'a> Decode<'a> for u8 {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_u8()
    }
}

impl<'a> Decode<'a> for u64 {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_u64()
    }
}

impl<'a> Decode<'a> for i32 {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_i32()
    }
}

impl<'a, const N: usize> Decode<'a> for [u8; N] {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_array()
    }
}

impl<'a> Decode<'a> for &'a str {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        reader.read_str()
    }
}

impl<'a> Decode<'a> for String {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        Ok(reader.read_str()?.to_owned())
    }
}

impl<'a, T: Decode<'a>> Decode<'a> for Vec<T> {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let count = reader.read_len()?;
        let mut items = Vec::with_capacity(count.min(reader.remaining()));
        for _ in 0..count {
            items.push(T::decode(reader)?);
        }
        Ok(items)
    }
}

impl<'a, T: Decode<'a>> Decode<'a> for Option<T> {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        match reader.read_u8()? {
            0 => Ok(None),
            1 => Ok(Some(T::decode(reader)?)),
            tag => Err(DecodeError::BadTag {
                what: "Option",
                tag,
            }),
        }
    }
}

impl<'a> Decode<'a> for Hash {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let bytes = reader.read_array()?;
        Ok(Hash::from_bytes(bytes))
    }
}

impl<'a> Decode<'a> for PlayerId {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let id = reader.read_u32()?;
        Ok(PlayerId(id))
    }
}

impl<'a> Decode<'a> for Direction {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        match reader.read_u8()? {
            0 => Ok(Direction::North),
            1 => Ok(Direction::South),
            2 => Ok(Direction::East),
            3 => Ok(Direction::West),
            tag => Err(DecodeError::BadTag {
                what: "Direction",
                tag,
            }),
        }
    }
}

impl<'a> Decode<'a> for Transaction {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        TxView::decode(reader).map(|view| view.to_transaction())
    }
}

impl<'a> Decode<'a> for Action {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        ActionView::decode(reader).map(|view| view.to_action())
    }
}

impl<'a> Decode<'a> for BlockHeader {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        Ok(Self {
            parent: Hash::decode(reader)?,
            height: reader.read_u64()?,
            state_root: Hash::decode(reader)?,
            tx_root: Hash::decode(reader)?,
            nonce: reader.read_u64()?,
        })
    }
}

impl<'a> Decode<'a> for Block {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let header = BlockHeader::decode(reader)?;
        let transactions = Vec::<Transaction>::decode(reader)?;
        Ok(Block::new(header, transactions))
    }
}
