use chain::{DecodeError, Reader};

#[test]
fn numbers_are_read_low_byte_first() {
    let bytes = [7, 1, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
    let mut reader = Reader::new(&bytes);
    assert_eq!(reader.remaining(), 17);
    assert_eq!(reader.read_u8(), Ok(7));
    assert_eq!(reader.read_u32(), Ok(1));
    assert_eq!(reader.read_u64(), Ok(258));
    assert_eq!(reader.read_i32(), Ok(-1));
    assert_eq!(reader.remaining(), 0);
    assert_eq!(reader.finish(), Ok(()));
}

#[test]
fn bytes_are_slices_of_the_buffer() {
    let bytes = vec![1_u8, 2, 3, 4, 5];
    let mut reader = Reader::new(&bytes);
    let head = reader.read_bytes(2).expect("байтов хватает");
    let tail = reader.read_bytes(3).expect("байтов хватает");
    assert_eq!(head, [1, 2]);
    assert_eq!(tail, [3, 4, 5]);
    assert!(std::ptr::eq(head.as_ptr(), bytes.as_ptr()));
}

#[test]
fn slices_outlive_the_reader() {
    let bytes = vec![1_u8, 0, 0, 0, b'x'];
    let text = {
        let mut reader = Reader::new(&bytes);
        reader.read_str().expect("строка правильная")
    };
    // Курсора уже нет, а срез жив: он одолжен у буфера, а не у курсора.
    assert_eq!(text, "x");
}

#[test]
fn array_of_any_length_is_read() {
    let bytes = [1, 2, 3, 4, 5, 6];
    let mut reader = Reader::new(&bytes);
    let pair: [u8; 2] = reader.read_array().expect("байтов хватает");
    let four: [u8; 4] = reader.read_array().expect("байтов хватает");
    assert_eq!(pair, [1, 2]);
    assert_eq!(four, [3, 4, 5, 6]);
}

#[test]
fn text_is_length_and_bytes() {
    let bytes = [2, 0, 0, 0, 0xd1, 0x8f, 0, 0, 0, 0];
    let mut reader = Reader::new(&bytes);
    assert_eq!(reader.read_str(), Ok("я"));
    assert_eq!(reader.read_str(), Ok(""));
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn shortage_is_reported_and_cursor_stays() {
    let bytes = [1, 2, 3];
    let mut reader = Reader::new(&bytes);
    assert_eq!(
        reader.read_u32(),
        Err(DecodeError::UnexpectedEnd {
            needed: 4,
            available: 3
        })
    );
    assert_eq!(
        reader.read_bytes(4),
        Err(DecodeError::UnexpectedEnd {
            needed: 4,
            available: 3
        })
    );
    assert_eq!(reader.remaining(), 3);
    assert_eq!(reader.read_u8(), Ok(1));
    assert_eq!(reader.remaining(), 2);
}

#[test]
fn text_longer_than_rest_is_reported() {
    let bytes = [5, 0, 0, 0, b'a', b'b'];
    let mut reader = Reader::new(&bytes);
    assert_eq!(
        reader.read_str(),
        Err(DecodeError::UnexpectedEnd {
            needed: 5,
            available: 2
        })
    );
}

#[test]
fn broken_text_is_reported() {
    let bytes = [2, 0, 0, 0, 0xff, 0xfe];
    let mut reader = Reader::new(&bytes);
    assert_eq!(reader.read_str(), Err(DecodeError::BadUtf8));
}

#[test]
fn finish_reports_unread_bytes() {
    let bytes = [1, 2, 3];
    let mut reader = Reader::new(&bytes);
    assert_eq!(reader.read_u8(), Ok(1));
    assert_eq!(reader.finish(), Err(DecodeError::TrailingBytes(2)));
}
