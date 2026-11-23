use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::mem::DropGuard;
use std::path::Path;

use crate::{Block, Decode, Encode, Hash, Reader, Storage, StorageError};

pub struct FileStorage {
    file: File,
    blocks: Vec<Block>,
    index: BTreeMap<Hash, usize>,
}

impl FileStorage {
    /// # Errors
    ///
    /// [`StorageError::Io`], если файл не открывается или не читается;
    /// [`StorageError::Corrupted`], если целая запись в нём испорчена или повторяется.
    pub fn open(path: impl AsRef<Path>) -> Result<FileStorage, StorageError> {
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let mut storage = FileStorage {
            file,
            blocks: Vec::new(),
            index: BTreeMap::new(),
        };
        let intact = storage.load(&bytes)?;
        if intact < bytes.len() {
            storage
                .file
                .set_len(u64::try_from(intact).map_err(|_| StorageError::TooLarge)?)?;
        }
        Ok(storage)
    }

    fn load(&mut self, bytes: &[u8]) -> Result<usize, StorageError> {
        let mut reader = Reader::new(bytes);
        let mut intact = 0;
        while reader.remaining() > 0 {
            let Ok(len) = reader.read_len() else { break };
            let Ok(record) = reader.read_bytes(len) else {
                break;
            };
            let position = self.blocks.len();
            let block =
                Block::from_bytes(record).map_err(|_| StorageError::Corrupted { position })?;
            let hash = block.hash();
            if self.index.contains_key(&hash) {
                return Err(StorageError::Corrupted { position });
            }
            self.remember(hash, block);
            intact = bytes.len().saturating_sub(reader.remaining());
        }
        Ok(intact)
    }

    fn remember(&mut self, hash: Hash, block: Block) {
        self.index.insert(hash, self.blocks.len());
        self.blocks.push(block);
    }
}

fn encode_record(block: &Block) -> Result<Vec<u8>, StorageError> {
    let body = block.to_bytes();
    let len = u32::try_from(body.len()).map_err(|_| StorageError::TooLarge)?;
    let mut record = len.to_bytes();
    record.extend_from_slice(&body);
    Ok(record)
}

impl Storage for FileStorage {
    fn put(&mut self, block: Block) -> Result<(), StorageError> {
        let hash = block.hash();
        if self.index.contains_key(&hash) {
            return Err(StorageError::Duplicate(hash));
        }
        let record = encode_record(&block)?;
        let start = self.file.metadata()?.len();
        let mut file = DropGuard::new(&mut self.file, move |file| {
            let _ = file.set_len(start);
        });
        file.write_all(&record)?;
        file.flush()?;
        DropGuard::dismiss(file);
        self.remember(hash, block);
        Ok(())
    }

    fn get(&self, hash: &Hash) -> Option<&Block> {
        let pos = self.index.get(hash)?;
        self.blocks.get(*pos)
    }

    fn get_at(&self, position: usize) -> Option<&Block> {
        self.blocks.get(position)
    }

    fn len(&self) -> usize {
        self.blocks.len()
    }
}
