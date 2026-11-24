use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use crate::{Block, BlockHeader, Encode, Hash};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Search {
    pub nonce: Option<u64>,
    pub attempts: u64,
}

pub fn search_nonce(
    header: &BlockHeader,
    difficulty: u32,
    start: u64,
    step: u64,
    should_stop: impl Fn() -> bool,
) -> Search {
    let step = step.max(1);
    let mut bytes = header.to_bytes();
    let nonce_at = bytes.len() - 8;
    let mut attempts = 0;
    let mut nonce = start;
    loop {
        if should_stop() {
            return Search {
                nonce: None,
                attempts,
            };
        }
        bytes[nonce_at..].copy_from_slice(&nonce.to_le_bytes());
        attempts += 1;
        if Hash::of(&bytes).leading_zero_bits() >= difficulty {
            return Search {
                nonce: Some(nonce),
                attempts,
            };
        }
        match nonce.checked_add(step) {
            Some(num) => nonce = num,
            None => {
                return Search {
                    nonce: None,
                    attempts,
                };
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MineOutcome {
    pub header: Option<BlockHeader>,
    pub attempts: u64,
}

pub fn mine(
    header: &BlockHeader,
    difficulty: u32,
    threads: usize,
    stop: &AtomicBool,
) -> MineOutcome {
    let threads = threads.max(1);
    let stride = threads as u64;
    let is_found = AtomicBool::new(false);
    let searches: Vec<Search> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|worker| {
                let is_found = &is_found;
                let start = worker as u64;
                scope.spawn(move || {
                    //от этого значения не зависит чья-то логика и не страшно если будет сделано чуть больше расчётов чем нужно, зато сами расчёты будут быстрее.
                    let should_stop =
                        || stop.load(Ordering::Relaxed) || is_found.load(Ordering::Relaxed);
                    let search = search_nonce(header, difficulty, start, stride, should_stop);
                    if search.nonce.is_some() {
                        is_found.store(true, Ordering::Relaxed);
                    }
                    search
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    let attempts = searches.iter().fold(0, |acc, e| acc + e.attempts);
    let nonce = searches.iter().filter_map(|e| e.nonce).min();
    MineOutcome {
        header: nonce.map(|nonce| BlockHeader {
            nonce,
            ..header.clone()
        }),
        attempts,
    }
}

pub fn mine_block(
    block: &Block,
    difficulty: u32,
    threads: usize,
    stop: &AtomicBool,
) -> Option<Block> {
    let header = mine(block.header(), difficulty, threads, stop).header?;
    Some(Block::new(header, block.transactions().to_vec()))
}
