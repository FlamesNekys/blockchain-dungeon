use node::{FrameError, MAX_FRAME, read_frame, write_frame};
use std::time::Duration;

use tokio::io::{AsyncWriteExt, duplex};
use tokio::time::timeout;

#[tokio::test]
async fn frame_survives_the_round_trip() {
    let (mut near, mut far) = duplex(64);
    write_frame(&mut near, b"hello")
        .await
        .expect("кадр записывается");
    assert_eq!(read_frame(&mut far).await, Ok(Some(b"hello".to_vec())));
}

#[tokio::test]
async fn frame_starts_with_its_length() {
    let (mut near, mut far) = duplex(64);
    write_frame(&mut near, b"abc")
        .await
        .expect("кадр записывается");
    drop(near);
    let mut raw = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut far, &mut raw)
        .await
        .expect("чтение удаётся");
    assert_eq!(raw, [3, 0, 0, 0, b'a', b'b', b'c']);
}

#[tokio::test]
async fn frames_are_read_one_by_one() {
    let (mut near, mut far) = duplex(64);
    write_frame(&mut near, b"first")
        .await
        .expect("кадр записывается");
    write_frame(&mut near, b"")
        .await
        .expect("пустой кадр записывается");
    write_frame(&mut near, b"third")
        .await
        .expect("кадр записывается");
    drop(near);
    assert_eq!(read_frame(&mut far).await, Ok(Some(b"first".to_vec())));
    assert_eq!(read_frame(&mut far).await, Ok(Some(Vec::new())));
    assert_eq!(read_frame(&mut far).await, Ok(Some(b"third".to_vec())));
    assert_eq!(
        read_frame(&mut far).await,
        Ok(None),
        "закрытие на границе кадров это не ошибка"
    );
}

#[tokio::test]
async fn frame_larger_than_the_pipe_is_read_in_parts() {
    // Труба вмещает всего 16 байтов, поэтому запись и чтение идут вперемежку.
    let (mut near, mut far) = duplex(16);
    let body: Vec<u8> = (0..=255).cycle().take(1000).collect();
    let expected = body.clone();
    let writing = tokio::spawn(async move { write_frame(&mut near, &body).await });
    assert_eq!(read_frame(&mut far).await, Ok(Some(expected)));
    assert_eq!(writing.await.expect("задача завершается"), Ok(()));
}

#[tokio::test]
async fn declared_length_above_the_limit_is_refused() {
    let (mut near, mut far) = duplex(64);
    // Заявлено четыре миллиарда байтов; тело не передаётся вовсе.
    near.write_all(&[0xff, 0xff, 0xff, 0xff])
        .await
        .expect("запись удаётся");
    // Правильная реализация отвечает сразу; неправильная стала бы ждать четыре миллиарда байтов.
    let answer = timeout(Duration::from_secs(5), read_frame(&mut far))
        .await
        .expect("длина должна проверяться до чтения тела");
    assert_eq!(
        answer,
        Err(FrameError::TooLarge {
            len: 0xffff_ffff_usize
        })
    );
}

#[tokio::test]
async fn frame_of_exactly_the_limit_is_allowed() {
    let (mut near, mut far) = duplex(MAX_FRAME + 4);
    let body = vec![7; MAX_FRAME];
    write_frame(&mut near, &body)
        .await
        .expect("кадр предельной длины записывается");
    assert_eq!(read_frame(&mut far).await, Ok(Some(body)));
}

#[tokio::test]
async fn too_long_body_is_not_written() {
    let (mut near, _far) = duplex(64);
    let body = vec![0; MAX_FRAME + 1];
    assert_eq!(
        write_frame(&mut near, &body).await,
        Err(FrameError::TooLarge { len: MAX_FRAME + 1 })
    );
}

#[tokio::test]
async fn connection_cut_inside_a_frame_is_an_error() {
    let (mut near, mut far) = duplex(64);
    near.write_all(&[5, 0, 0, 0, b'a', b'b'])
        .await
        .expect("запись удаётся");
    drop(near);
    assert_eq!(read_frame(&mut far).await, Err(FrameError::Truncated));

    let (mut near, mut far) = duplex(64);
    near.write_all(&[5, 0]).await.expect("запись удаётся");
    drop(near);
    assert_eq!(read_frame(&mut far).await, Err(FrameError::Truncated));
}
