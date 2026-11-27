use std::cell::Cell;
use std::rc::Rc;

use chain::RingBuffer;

/// Значение, которое при уничтожении увеличивает общий счётчик.
struct Counted {
    label: u32,
    drops: Rc<Cell<usize>>,
}

impl Counted {
    fn new(label: u32, drops: &Rc<Cell<usize>>) -> Counted {
        Counted {
            label,
            drops: Rc::clone(drops),
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn new_buffer_is_empty() {
    let buffer: RingBuffer<u32, 4> = RingBuffer::new();
    assert_eq!(buffer.len(), 0);
    assert!(buffer.is_empty());
    assert!(!buffer.is_full());
    assert_eq!(buffer.capacity(), 4);
    assert_eq!(buffer.front(), None);
}

#[test]
fn values_come_out_in_the_order_they_went_in() {
    let mut buffer: RingBuffer<String, 3> = RingBuffer::new();
    buffer.push_back(String::from("a")).unwrap();
    buffer.push_back(String::from("b")).unwrap();
    buffer.push_back(String::from("c")).unwrap();
    assert_eq!(buffer.len(), 3);
    assert_eq!(buffer.pop_front().as_deref(), Some("a"));
    assert_eq!(buffer.pop_front().as_deref(), Some("b"));
    assert_eq!(buffer.pop_front().as_deref(), Some("c"));
    assert_eq!(buffer.pop_front(), None);
    assert!(buffer.is_empty());
}

#[test]
fn full_buffer_returns_the_value_back() {
    let mut buffer: RingBuffer<String, 2> = RingBuffer::new();
    buffer.push_back(String::from("a")).unwrap();
    buffer.push_back(String::from("b")).unwrap();
    assert!(buffer.is_full());
    assert_eq!(buffer.push_back(String::from("c")), Err(String::from("c")));
    assert_eq!(buffer.len(), 2);
    assert_eq!(buffer.front().map(String::as_str), Some("a"));
}

#[test]
fn numbering_wraps_around_the_end_of_the_array() {
    let mut buffer: RingBuffer<u32, 3> = RingBuffer::new();
    for round in 0..10 {
        buffer.push_back(round).unwrap();
        buffer.push_back(round + 100).unwrap();
        assert_eq!(buffer.pop_front(), Some(round));
        assert_eq!(buffer.pop_front(), Some(round + 100));
    }
    assert!(buffer.is_empty());
}

#[test]
fn iteration_goes_from_oldest_to_newest_across_the_wrap() {
    let mut buffer: RingBuffer<u32, 4> = RingBuffer::new();
    for value in 0..4 {
        buffer.push_back(value).unwrap();
    }
    assert_eq!(buffer.pop_front(), Some(0));
    assert_eq!(buffer.pop_front(), Some(1));
    buffer.push_back(4).unwrap();
    buffer.push_back(5).unwrap();
    let seen: Vec<u32> = buffer.iter().copied().collect();
    assert_eq!(seen, [2, 3, 4, 5]);
    let mut total = 0;
    for value in &buffer {
        total += value;
    }
    assert_eq!(total, 14);
    assert_eq!(buffer.get(0), Some(&2));
    assert_eq!(buffer.get(3), Some(&5));
    assert_eq!(buffer.get(4), None);
}

#[test]
fn dropping_the_buffer_drops_every_stored_value_once() {
    let drops = Rc::new(Cell::new(0));
    {
        let mut buffer: RingBuffer<Counted, 4> = RingBuffer::new();
        for label in 0..3 {
            assert!(buffer.push_back(Counted::new(label, &drops)).is_ok());
        }
        assert_eq!(drops.get(), 0);
    }
    assert_eq!(drops.get(), 3);
}

#[test]
fn popped_values_are_not_dropped_again_with_the_buffer() {
    let drops = Rc::new(Cell::new(0));
    {
        let mut buffer: RingBuffer<Counted, 3> = RingBuffer::new();
        for label in 0..3 {
            assert!(buffer.push_back(Counted::new(label, &drops)).is_ok());
        }
        let first = buffer.pop_front().expect("в буфере три значения");
        assert_eq!(first.label, 0);
        drop(first);
        assert_eq!(drops.get(), 1);
        assert!(buffer.push_back(Counted::new(3, &drops)).is_ok());
        let second = buffer.pop_front().expect("в буфере три значения");
        assert_eq!(second.label, 1);
        drop(second);
        assert_eq!(drops.get(), 2);
    }
    assert_eq!(drops.get(), 4);
}

#[test]
fn rejected_value_is_dropped_by_the_caller_not_by_the_buffer() {
    let drops = Rc::new(Cell::new(0));
    {
        let mut buffer: RingBuffer<Counted, 1> = RingBuffer::new();
        assert!(buffer.push_back(Counted::new(0, &drops)).is_ok());
        let rejected = buffer.push_back(Counted::new(1, &drops));
        assert!(rejected.is_err());
        drop(rejected);
        assert_eq!(drops.get(), 1);
    }
    assert_eq!(drops.get(), 2);
}

#[test]
fn zero_capacity_buffer_accepts_nothing() {
    let mut buffer: RingBuffer<String, 0> = RingBuffer::new();
    assert!(buffer.is_empty());
    assert!(buffer.is_full());
    assert_eq!(buffer.push_back(String::from("a")), Err(String::from("a")));
    assert_eq!(buffer.pop_front(), None);
    assert_eq!(buffer.iter().count(), 0);
}

#[test]
fn default_buffer_is_empty() {
    let buffer: RingBuffer<u8, 8> = RingBuffer::default();
    assert!(buffer.is_empty());
}
