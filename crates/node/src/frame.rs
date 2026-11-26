use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("кадр длиной {len} байтов больше допустимого")]
    TooLarge { len: usize },
    #[error("соединение оборвалось посреди кадра")]
    Truncated,
    #[error("ошибка ввода-вывода: {0}")]
    Io(std::io::ErrorKind),
}

impl From<std::io::Error> for FrameError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::UnexpectedEof => FrameError::Truncated,
            kind => FrameError::Io(kind),
        }
    }
}

/// Читает один кадр.
///
/// # Errors
///
/// - [`FrameError::TooLarge`] если тело кадра превышает лимит
/// - [`FrameError::Truncated`] если соединение оборвалось посреди чтения
/// - [`FrameError::Io`] если произошла ошибка при чтении файла
pub async fn read_frame<R>(reader: &mut R) -> Result<Option<Vec<u8>>, FrameError>
where
    R: AsyncRead + Unpin,
{
    let mut len = [0u8; 4];
    if reader.read(&mut len[..1]).await? == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut len[1..]).await?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge { len });
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body).await?;
    Ok(Some(body))
}

/// Записывает один кадр.
///
/// # Errors
///
/// - [`FrameError::TooLarge`] если тело кадра превышает лимит
/// - [`FrameError::Truncated`] если соединение оборвалось посреди записи
/// - [`FrameError::Io`] если произошла ошибка при записи файла
pub async fn write_frame<W>(writer: &mut W, body: &[u8]) -> Result<(), FrameError>
where
    W: AsyncWrite + Unpin,
{
    let len = body.len();
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge { len });
    }
    let Ok(len) = u32::try_from(len) else {
        return Err(FrameError::TooLarge { len });
    };
    writer.write_all(&len.to_le_bytes()).await?;
    writer.write_all(body).await?;
    writer.flush().await?;

    Ok(())
}
