use std::io::ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};

use chain::{Block, Decode, DecodeError, Encode, Hash, SecretKey, Transaction};
use game::{Action, PlayerId};
use node::{MAX_FRAME, Message};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_PATIENCE: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub height: u64,
    pub tip: Hash,
    pub next_nonce: u64,
    pub map: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    #[error("ошибка сети: {0}")]
    Io(ErrorKind),
    #[error("узел закрыл соединение")]
    Closed,
    #[error("узел прислал слишком длинный кадр: {0} байтов")]
    TooLarge(usize),
    #[error("узел прислал непонятное сообщение: {0}")]
    Decode(#[from] DecodeError),
    #[error("ход не попал в блок за отведённое время")]
    NotConfirmed,
}

impl From<std::io::Error> for RemoteError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            UnexpectedEof | ConnectionReset | BrokenPipe => RemoteError::Closed,
            kind => RemoteError::Io(kind),
        }
    }
}

pub struct Remote {
    stream: TcpStream,
    player: PlayerId,
    key: SecretKey,
    patience: Duration,
}

impl Remote {
    /// Подключается к узлу и здоровается с ним.
    ///
    /// # Errors
    ///
    /// `Closed` или `Io`, если узел недоступен или оборвал соединение.
    pub fn connect(
        addr: impl ToSocketAddrs,
        player: PlayerId,
        key: SecretKey,
    ) -> Result<Remote, RemoteError> {
        let stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(READ_TIMEOUT))?;
        let mut remote = Remote {
            stream,
            player,
            key,
            patience: DEFAULT_PATIENCE,
        };
        remote.send(&Message::Hello {
            height: 0,
            tip: Block::genesis().hash(),
        })?;
        Ok(remote)
    }

    #[must_use]
    pub fn with_patience(self, patience: Duration) -> Remote {
        Remote { patience, ..self }
    }

    /// Спрашивает у узла, что видит этот игрок.
    ///
    /// # Errors
    ///
    /// Любая ошибка обмена с узлом.
    pub fn view(&mut self) -> Result<View, RemoteError> {
        self.send(&Message::GetStatus {
            player: self.player,
        })?;
        loop {
            if let Message::Status {
                height,
                tip,
                next_nonce,
                map,
                ..
            } = self.receive()?
            {
                return Ok(View {
                    height,
                    tip,
                    next_nonce,
                    map,
                });
            }
        }
    }

    /// Подписывает ход, отправляет его и ждёт, пока он попадёт в блок.
    ///
    /// # Errors
    ///
    /// `NotConfirmed`, если ход не попал в блок за время терпения; любая ошибка обмена с узлом.
    pub fn play(&mut self, action: Action) -> Result<View, RemoteError> {
        let before = self.view()?;
        let message = Message::NewTx(self.key.sign(Transaction {
            sender: self.player,
            nonce: before.next_nonce,
            action,
        }));
        self.send(&message)?;
        let deadline = Instant::now() + self.patience;
        loop {
            let view = self.view()?;
            if view.next_nonce > before.next_nonce {
                return Ok(view);
            }
            if Instant::now() >= deadline {
                return Err(RemoteError::NotConfirmed);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn send(&mut self, message: &Message) -> Result<(), RemoteError> {
        let body = message.to_bytes();
        let len = u32::try_from(body.len()).map_err(|_| RemoteError::TooLarge(body.len()))?;
        self.stream.write_all(&len.to_le_bytes())?;
        self.stream.write_all(&body)?;
        self.stream.flush()?;
        Ok(())
    }

    fn receive(&mut self) -> Result<Message, RemoteError> {
        let mut len = [0u8; 4];
        self.stream.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if len > MAX_FRAME {
            return Err(RemoteError::TooLarge(len));
        }
        let mut body = vec![0; len];
        self.stream.read_exact(&mut body)?;
        Ok(Message::from_bytes(&body)?)
    }
}
