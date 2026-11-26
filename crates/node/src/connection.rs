use std::mem::DropGuard;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chain::{Decode, Encode};
use tokio::io::AsyncWriteExt;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};
use tracing::{Instrument, info, info_span, warn};

use crate::owner::{Event, PeerId};
use crate::{Message, read_frame, write_frame};

pub(crate) const OUTBOX_CAPACITY: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Всё, что задаче соединения нужно от узла. Каждая задача получает свою копию.
#[derive(Clone)]
pub(crate) struct Links {
    events: mpsc::Sender<Event>,
    stopping: watch::Receiver<bool>,
    next_id: Arc<AtomicU64>,
    handshake_timeout: Duration,
}

impl Links {
    pub(crate) fn new(
        events: mpsc::Sender<Event>,
        stopping: watch::Receiver<bool>,
        handshake_timeout: Duration,
    ) -> Links {
        Links {
            events,
            stopping,
            next_id: Arc::new(AtomicU64::new(0)),
            handshake_timeout,
        }
    }

    fn next_id(&self) -> PeerId {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

async fn stopped(stopping: &mut watch::Receiver<bool>) {
    let _ = stopping.wait_for(|is_stopping| *is_stopping).await;
}

pub(crate) async fn accept(listener: TcpListener, max_connections: usize, mut links: Links) {
    let permits = Arc::new(Semaphore::new(max_connections));
    let mut connections: JoinSet<()> = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() =>  {
                let (stream, addr) = match accepted {
                    Ok(pair) => pair,
                    Err(error) => {
                        warn!(%error);
                        continue;
                    }
                };
                let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                    warn!(%addr);
                    drop(stream);
                    continue;
                };
                let id = links.next_id();
                let serving = serve(stream, id, addr, links.clone());
                connections.spawn(async move {
                    serving.await;
                    drop(permit);
                }
                .instrument(info_span!("peer", id, %addr))
                );
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
                () = stopped(&mut links.stopping) => break,
        }
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

async fn serve(stream: TcpStream, id: PeerId, addr: SocketAddr, mut links: Links) {
    let Ok(closing) = links.events.reserve().await else {
        return;
    };
    let closed = DropGuard::new(closing, move |permit| {
        permit.send(Event::Closed { id });
    });
    let (mut reading, writing) = stream.into_split();
    let (outbox, inbox) = mpsc::channel(OUTBOX_CAPACITY);
    let mut writing = tokio::spawn(write_loop(writing, inbox));
    if links
        .events
        .send(Event::Connected { id, addr, outbox })
        .await
        .is_err()
    {
        return;
    }
    info!("соединение открыто");
    tokio::select! {
        () = read_loop(&mut reading, id, &links.events, links.handshake_timeout) => {}
        _ = &mut writing => {}
        () = stopped(&mut links.stopping) => {}
    }
    drop(closed);
    if !writing.is_finished() {
        let _ = writing.await;
    }
}

/// Один кадр, разобранный в сообщение. None: соединение кончилось или сосед прислал негодное.
async fn read_message(reading: &mut OwnedReadHalf) -> Option<Message> {
    let message = {
        let frame = read_frame(reading).await;
        match frame {
            Ok(Some(body)) => match Message::from_bytes(&body) {
                Ok(msg) => msg,
                Err(error) => {
                    warn!(%error);
                    return None;
                }
            },
            Ok(None) => return None,
            Err(error) => {
                warn!(%error);
                return None;
            }
        }
    };
    Some(message)
}

async fn read_loop(
    reading: &mut OwnedReadHalf,
    id: PeerId,
    events: &mpsc::Sender<Event>,
    handshake_timeout: Duration,
) {
    let first = match timeout(handshake_timeout, read_message(reading)).await {
        Ok(Some(message @ Message::Hello { .. })) => message,
        Ok(Some(_)) => {
            warn!("не приветствие");
            return;
        }
        Ok(None) => {
            warn!("соединение кончилось");
            return;
        }
        Err(_) => {
            warn!("время вышло");
            return;
        }
    };
    let mut next = Some(first);
    while let Some(message) = next {
        if events.send(Event::Received { id, message }).await.is_err() {
            return;
        }
        next = read_message(reading).await;
    }
}

async fn write_loop(mut writing: OwnedWriteHalf, mut inbox: mpsc::Receiver<Message>) {
    while let Some(message) = inbox.recv().await {
        match write_frame(&mut writing, &message.to_bytes()).await {
            Ok(()) => {}
            Err(error) => {
                warn!(%error);
                return;
            }
        }
    }
    let _ = writing.shutdown().await;
}

pub(crate) async fn dial(addr: SocketAddr, reconnect_delay: Duration, mut links: Links) {
    let longest = reconnect_delay.saturating_mul(16);
    let mut delay = reconnect_delay;
    loop {
        let started = Instant::now();
        tokio::select! {
            connected = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)) => {
                if let Ok(Ok(stream)) = connected {
                    let id = links.next_id();
                    serve(stream, id, addr, links.clone()).instrument(info_span!("peer", id, %addr)).await;
                }
            }
            () = stopped(&mut links.stopping) => return,
        }
        if started.elapsed() >= longest {
            delay = reconnect_delay;
        }
        tokio::select! {
            () = sleep(delay) => {}
                () = stopped(&mut links.stopping) => return,
        }
        delay = delay.saturating_mul(2).min(longest);
    }
}
