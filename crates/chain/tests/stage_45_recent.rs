use chain::{Hash, Recent};

fn sample(number: u32) -> Hash {
    Hash::of(&number.to_le_bytes())
}

#[test]
fn new_memory_is_empty() {
    let recent: Recent<4> = Recent::new();
    assert!(recent.is_empty());
    assert_eq!(recent.len(), 0);
    assert!(!recent.contains(&sample(1)));
}

#[test]
fn insert_reports_whether_the_hash_is_new() {
    let mut recent: Recent<4> = Recent::new();
    assert!(recent.insert(sample(1)));
    assert!(!recent.insert(sample(1)));
    assert!(recent.contains(&sample(1)));
    assert_eq!(recent.len(), 1);
}

#[test]
fn full_memory_forgets_the_oldest_hash() {
    let mut recent: Recent<3> = Recent::new();
    for number in 1..=3 {
        assert!(recent.insert(sample(number)));
    }
    assert!(recent.insert(sample(4)));
    assert_eq!(recent.len(), 3);
    assert!(!recent.contains(&sample(1)));
    assert!(recent.contains(&sample(2)));
    assert!(recent.contains(&sample(3)));
    assert!(recent.contains(&sample(4)));
}

#[test]
fn forgotten_hash_counts_as_new_again() {
    let mut recent: Recent<2> = Recent::new();
    recent.insert(sample(1));
    recent.insert(sample(2));
    recent.insert(sample(3));
    assert!(recent.insert(sample(1)));
    assert!(!recent.contains(&sample(2)));
    assert!(recent.contains(&sample(3)));
    assert!(recent.contains(&sample(1)));
}

#[test]
fn repeated_insert_does_not_refresh_the_age() {
    let mut recent: Recent<2> = Recent::new();
    recent.insert(sample(1));
    recent.insert(sample(2));
    assert!(!recent.insert(sample(1)));
    recent.insert(sample(3));
    assert!(!recent.contains(&sample(1)));
    assert!(recent.contains(&sample(2)));
}

#[test]
fn memory_never_grows_past_its_limit() {
    let mut recent: Recent<8> = Recent::new();
    for number in 0..100 {
        recent.insert(sample(number));
        assert!(recent.len() <= 8);
    }
    assert_eq!(recent.len(), 8);
    for number in 92..100 {
        assert!(recent.contains(&sample(number)));
    }
}

#[test]
fn zero_sized_memory_remembers_nothing() {
    let mut recent: Recent<0> = Recent::new();
    assert!(!recent.insert(sample(1)));
    assert!(!recent.contains(&sample(1)));
    assert!(recent.is_empty());
}
