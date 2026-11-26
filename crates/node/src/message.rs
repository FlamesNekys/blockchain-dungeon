use chain::{Block, Decode, DecodeError, Encode, Hash, SignedTransaction};
use game::PlayerId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Hello {
        height: u64,
        tip: Hash,
    },
    NewTx(SignedTransaction),
    NewBlock(Block),
    GetBlocks {
        from: u64,
        count: u32,
    },
    Blocks(Vec<Block>),
    Ping(u64),
    Pong(u64),
    GetStatus {
        player: PlayerId,
    },
    Status {
        height: u64,
        tip: Hash,
        state_root: Hash,
        next_nonce: u64,
        map: String,
    },
}

impl Encode for Message {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Message::Hello { height, tip } => {
                out.push(0);
                height.encode(out);
                tip.encode(out);
            }
            Message::NewTx(signed) => {
                out.push(1);
                signed.encode(out);
            }
            Message::NewBlock(block) => {
                out.push(2);
                block.encode(out);
            }
            Message::GetBlocks { from, count } => {
                out.push(3);
                from.encode(out);
                count.encode(out);
            }
            Message::Blocks(vec) => {
                out.push(4);
                vec.encode(out);
            }
            Message::Ping(num) => {
                out.push(5);
                num.encode(out);
            }
            Message::Pong(num) => {
                out.push(6);
                num.encode(out);
            }
            Message::GetStatus { player } => {
                out.push(7);
                player.encode(out);
            }
            Message::Status {
                height,
                tip,
                state_root,
                next_nonce,
                map,
            } => {
                out.push(8);
                height.encode(out);
                tip.encode(out);
                state_root.encode(out);
                next_nonce.encode(out);
                map.encode(out);
            }
        }
    }
}

impl<'a> Decode<'a> for Message {
    fn decode(reader: &mut chain::Reader<'a>) -> Result<Self, chain::DecodeError> {
        let message = match reader.read_u8()? {
            0 => Message::Hello {
                height: u64::decode(reader)?,
                tip: Hash::decode(reader)?,
            },
            1 => Message::NewTx(SignedTransaction::decode(reader)?),
            2 => Message::NewBlock(Block::decode(reader)?),
            3 => Message::GetBlocks {
                from: reader.read_u64()?,
                count: reader.read_u32()?,
            },
            4 => Message::Blocks(Vec::decode(reader)?),
            5 => Message::Ping(reader.read_u64()?),
            6 => Message::Pong(reader.read_u64()?),
            7 => Message::GetStatus {
                player: PlayerId::decode(reader)?,
            },
            8 => Message::Status {
                height: reader.read_u64()?,
                tip: Hash::decode(reader)?,
                state_root: Hash::decode(reader)?,
                next_nonce: reader.read_u64()?,
                map: String::decode(reader)?,
            },
            tag => {
                return Err(DecodeError::BadTag {
                    what: "Message",
                    tag,
                });
            }
        };
        Ok(message)
    }
}
