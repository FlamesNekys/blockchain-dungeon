use chain::{FileStorage, KeyRing, MemoryStorage, Storage};
use node::{NodeConfig, parse_args, start};
use tracing::{info, warn};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let config = NodeConfig {
        listen: args.listen,
        peers: args.peers,
        difficulty: args.difficulty,
        miner_threads: args.threads,
        is_mining: args.is_mining,
        ..NodeConfig::local()
    };
    match args.data {
        // Блокирующее чтение файла внутри async: допустимо, оно одно, при запуске,
        // до того как узел начал принимать соединения.
        Some(path) => match FileStorage::open(path) {
            Ok(storage) => run(storage, config).await,
            Err(error) => eprintln!("{error}"),
        },
        None => run(MemoryStorage::new(), config).await,
    }
}

async fn run<S: Storage + Send + 'static>(storage: S, config: NodeConfig) {
    let node = match start(storage, KeyRing::training(), config).await {
        Ok(node) => node,
        Err(error) => {
            eprintln!("{error}");
            return;
        }
    };
    info!(addr = %node.addr(), "узел запущен, остановка по Ctrl+C");
    let _ = tokio::signal::ctrl_c().await;
    if let Some(ledger) = node.shutdown().await {
        info!(height = ledger.height(), tip = %ledger.tip(), "узел остановлен");
    } else {
        warn!("узел остановился аварийно");
    }
}
