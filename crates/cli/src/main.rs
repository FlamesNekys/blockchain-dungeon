use std::error::Error;
use std::io;

use chain::{ChainError, FileStorage, MemoryStorage, Storage, parse_line};
use cli::{Session, parse_command};
use game::{Event, render};

fn main() -> Result<(), Box<dyn Error>> {
    match std::env::args().nth(1) {
        Some(path) => run(Session::new(FileStorage::open(path)?)?)?,
        None => run(Session::new(MemoryStorage::new())?)?,
    }
    Ok(())
}

fn run<S: Storage>(mut session: Session<S>) -> io::Result<()> {
    print_tip(&session);
    for line in io::stdin().lines() {
        let line = line?;
        if line.trim() == "quit" {
            break;
        }
        execute(&mut session, line.trim());
        print_tip(&session);
    }
    Ok(())
}

fn execute<S: Storage>(session: &mut Session<S>, line: &str) {
    if let Some(rest) = line.strip_prefix("tx ") {
        match parse_line(rest) {
            Ok(view) => print_outcome(&session.submit(view.to_transaction())),
            Err(error) => println!("отказ: {error}"),
        }
    } else {
        match parse_command(line) {
            Ok(command) => print_outcome(&session.play(command)),
            Err(error) => println!("не понял команду: {error}"),
        }
    }
}

fn print_outcome(outcome: &Result<Vec<Event>, ChainError>) {
    match outcome {
        Ok(events) => {
            for event in events {
                println!("событие: {event:?}");
            }
        }
        Err(error) => println!("отказ: {error}"),
    }
}

fn print_tip<S: Storage>(session: &Session<S>) {
    let ledger = session.ledger();
    println!("блок {} {}", ledger.height(), ledger.tip());
    print!("{}", render(ledger.state().game()));
}
