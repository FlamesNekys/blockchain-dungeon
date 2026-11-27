//! Цепочка блоков для игры «Blockchain Dungeon».

// Необходимо для процедурного макроса, чтобы внутри этого пакета он мог узнавать себя по имени chain
extern crate self as chain;

mod block;
mod decode;
mod encode;
mod file_storage;
mod hash;
mod ledger;
mod mempool;
mod pipeline;
mod pow;
mod recent;
mod ring_buffer;
mod rules;
mod sign;
mod state;
mod storage;
mod text;
mod view;

pub use block::{Block, BlockHeader};
pub use decode::{Decode, DecodeError, Reader};
pub use encode::Encode;
pub use encode_derive::Encode;
pub use file_storage::FileStorage;
pub use hash::{Hash, WrongHashLength};
pub use ledger::{Ancestors, ChainError, Ledger, Outcome, Rejected};
pub use mempool::{Admission, Mempool};
pub use pipeline::{Pipeline, PipelineConfig, Report, Status, SubmitError};
pub use pow::{MineOutcome, Search, mine, mine_block, search_nonce};
pub use recent::Recent;
pub use ring_buffer::RingBuffer;
pub use rules::{MaxActionsPerPlayer, NoWaiting, Rule};
pub use sign::{KeyRing, PublicKey, SecretKey, Signature, SignatureError, SignedTransaction};
pub use state::{ChainState, Transaction, TxError};
pub use storage::{CountingStorage, MemoryStorage, Storage, StorageError};
pub use text::{ParseError, parse_line};
pub use view::{ActionView, BlockView, TxIter, TxView};
