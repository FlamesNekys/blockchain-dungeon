use std::{net::SocketAddr, path::PathBuf, str::FromStr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub listen: SocketAddr,
    pub peers: Vec<SocketAddr>,
    pub data: Option<PathBuf>,
    pub difficulty: u32,
    pub threads: usize,
    pub is_mining: bool,
}

fn parse_value<T: FromStr>(name: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("ошибка при обработке параметра {name} со значением {value}"))
}

/// Разбирает параметры программы.
///
/// # Errors
///
/// Возвращает ошибку при неудачном парсинге строки в [`Args`]
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args {
        listen: SocketAddr::from(([127, 0, 0, 1], 7000)),
        peers: Vec::new(),
        data: None,
        difficulty: 16,
        threads: 2,
        is_mining: true,
    };
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        if name == "--no-mining" {
            parsed.is_mining = false;
            continue;
        }
        let value = args.next().ok_or("отсутствует аргумент")?;
        match name.as_str() {
            "--listen" => parsed.listen = parse_value(&name, &value)?,
            "--peer" => parsed.peers.push(parse_value(&name, &value)?),
            "--data" => parsed.data = Some(PathBuf::from(value)),
            "--difficulty" => parsed.difficulty = parse_value(&name, &value)?,
            "--threads" => parsed.threads = parse_value(&name, &value)?,
            other => return Err(format!("неизвестное имя параметра: {other}")),
        }
    }
    Ok(parsed)
}
