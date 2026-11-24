use chain::{
    Decode, DecodeError, Encode, KeyRing, PublicKey, SecretKey, Signature, SignatureError,
    SignedTransaction, Transaction,
};
use game::{Action, Direction, PlayerId};

const ANNA: PlayerId = PlayerId(1);
const BORIS: PlayerId = PlayerId(2);

fn step(sender: PlayerId, nonce: u64) -> Transaction {
    Transaction {
        sender,
        nonce,
        action: Action::Move(Direction::East),
    }
}

#[test]
fn same_seed_gives_same_key_pair() {
    let first = SecretKey::from_seed([7; 32]);
    let second = SecretKey::from_seed([7; 32]);
    let other = SecretKey::from_seed([8; 32]);
    assert_eq!(first.public(), second.public());
    assert_ne!(first.public(), other.public());
}

#[test]
fn training_keys_are_known_in_advance() {
    assert_eq!(
        SecretKey::training(ANNA).public().to_string(),
        "cecc1507dc1ddd7295951c290888f095adb9044d1b73d696e6df065d683bd4fc"
    );
    let ring = KeyRing::training();
    assert_eq!(ring.get(ANNA), Some(SecretKey::training(ANNA).public()));
    assert_eq!(ring.get(BORIS), Some(SecretKey::training(BORIS).public()));
    assert_eq!(ring.get(PlayerId(3)), None);
}

#[test]
fn secret_key_is_not_printed() {
    let printed = format!("{:?}", SecretKey::from_seed([7; 32]));
    assert_eq!(printed, "SecretKey(..)");
}

#[test]
fn honest_signature_is_accepted() {
    let signed = SecretKey::training(ANNA).sign(step(ANNA, 0));
    assert_eq!(signed.transaction, step(ANNA, 0));
    assert_eq!(KeyRing::training().verify(&signed), Ok(()));
}

#[test]
fn signing_is_repeatable() {
    let key = SecretKey::training(ANNA);
    assert_eq!(key.sign(step(ANNA, 0)), key.sign(step(ANNA, 0)));
    assert_ne!(
        key.sign(step(ANNA, 0)).signature,
        key.sign(step(ANNA, 1)).signature
    );
}

#[test]
fn changed_transaction_is_refused() {
    let mut signed = SecretKey::training(ANNA).sign(step(ANNA, 0));
    signed.transaction.nonce = 1;
    assert_eq!(
        KeyRing::training().verify(&signed),
        Err(SignatureError::BadSignature(ANNA))
    );
}

#[test]
fn changed_signature_is_refused() {
    let signed = SecretKey::training(ANNA).sign(step(ANNA, 0));
    let mut bytes = *signed.signature.as_bytes();
    bytes[10] ^= 1;
    let forged = SignedTransaction {
        transaction: signed.transaction,
        signature: Signature::from_bytes(bytes),
    };
    assert_eq!(
        KeyRing::training().verify(&forged),
        Err(SignatureError::BadSignature(ANNA))
    );
}

#[test]
fn nobody_can_move_for_another_player() {
    // Борис подписывает своим ключом ход, в котором отправителем назван Анна.
    let forged = SecretKey::training(BORIS).sign(step(ANNA, 0));
    assert_eq!(
        KeyRing::training().verify(&forged),
        Err(SignatureError::BadSignature(ANNA))
    );
}

#[test]
fn player_without_a_key_is_refused() {
    let stranger = PlayerId(9);
    let signed = SecretKey::training(stranger).sign(step(stranger, 0));
    assert_eq!(
        KeyRing::training().verify(&signed),
        Err(SignatureError::UnknownSigner(stranger))
    );
}

#[test]
fn new_key_replaces_the_old_one() {
    let mut ring = KeyRing::new();
    let old = SecretKey::from_seed([1; 32]);
    let new = SecretKey::from_seed([2; 32]);
    assert_eq!(ring.insert(ANNA, old.public()), None);
    assert_eq!(ring.insert(ANNA, new.public()), Some(old.public()));
    assert_eq!(
        ring.verify(&old.sign(step(ANNA, 0))),
        Err(SignatureError::BadSignature(ANNA))
    );
    assert_eq!(ring.verify(&new.sign(step(ANNA, 0))), Ok(()));
}

#[test]
fn signed_transaction_survives_the_round_trip() {
    let signed = SecretKey::training(BORIS).sign(step(BORIS, 4));
    let bytes = signed.to_bytes();
    assert_eq!(bytes.len(), signed.transaction.to_bytes().len() + 64);
    assert_eq!(SignedTransaction::from_bytes(&bytes), Ok(signed.clone()));
    let key = SecretKey::training(BORIS).public();
    assert_eq!(key.to_bytes(), key.as_bytes());
    assert_eq!(<PublicKey as Decode>::from_bytes(&key.to_bytes()), Ok(key));
    assert!(matches!(
        SignedTransaction::from_bytes(&bytes[..bytes.len() - 1]),
        Err(DecodeError::UnexpectedEnd { .. })
    ));
}
