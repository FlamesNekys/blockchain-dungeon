use std::error::Error;
use std::io;

use chain::{ChainError, FileStorage, MemoryStorage, SecretKey, Storage, parse_line};
use cli::{Remote, RemoteError, Session, View, parse_command};
use game::{Event, PlayerId, render};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--node", addr, "--player", number] => run_remote(addr, PlayerId(number.parse()?))?,
        [path] => run(Session::new(FileStorage::open(path)?)?)?,
        [] => run(Session::new(MemoryStorage::new())?)?,
        _ => return Err("запуск: cli [ФАЙЛ] или cli --node АДРЕС --player НОМЕР".into()),
    }
    Ok(())
}

fn run_remote(addr: &str, player: PlayerId) -> Result<(), Box<dyn Error>> {
    let mut remote = Remote::connect(addr, player, SecretKey::training(player))?;
    print_view(&remote.view()?);
    for line in io::stdin().lines() {
        let line = line?;
        let line = line.trim();
        if line == "quit" {
            break;
        }
        let view = match fresh_view(&mut remote, addr, player) {
            Ok(view) => view,
            Err(error) => {
                println!("отказ: {error}");
                continue;
            }
        };
        if line.is_empty() {
            print_view(&view);
            continue;
        }
        match parse_command(&format!("{} {line}", player.0)) {
            Ok(command) => match remote.play(command.action) {
                Ok(view) => print_view(&view),
                Err(error) => println!("отказ: {error}"),
            },
            Err(error) => println!("не понял команду: {error}"),
        }
    }
    Ok(())
}

/// Состояние от узла; если узел закрыл соединение, одно переподключение и повтор.
fn fresh_view(remote: &mut Remote, addr: &str, player: PlayerId) -> Result<View, RemoteError> {
    match remote.view() {
        Err(RemoteError::Closed) => {
            *remote = Remote::connect(addr, player, SecretKey::training(player))?;
            remote.view()
        }
        other => other,
    }
}

fn print_view(view: &View) {
    println!("блок {} {}", view.height, view.tip);
    print!("{}", view.map);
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
