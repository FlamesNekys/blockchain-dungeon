use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::Signer;
use game::PlayerId;

use crate::{Decode, DecodeError, Encode, Reader, Transaction};

pub struct SecretKey(ed25519_dalek::SigningKey);

impl SecretKey {
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> SecretKey {
        SecretKey(ed25519_dalek::SigningKey::from_bytes(&seed))
    }

    #[must_use]
    pub fn training(player: PlayerId) -> SecretKey {
        let mut seed = [0; 32];
        seed[..4].copy_from_slice(&player.0.to_le_bytes());
        SecretKey::from_seed(seed)
    }

    #[must_use]
    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key().to_bytes())
    }

    #[must_use]
    pub fn sign(&self, transaction: Transaction) -> SignedTransaction {
        let signature = self.0.sign(&transaction.to_bytes());
        SignedTransaction {
            transaction,
            signature: Signature(signature.to_bytes()),
        }
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedTransaction {
    pub transaction: Transaction,
    pub signature: Signature,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignatureError {
    #[error("неизвестный игрок: {0}")]
    UnknownSigner(PlayerId),
    #[error("неверный ключ: {0}")]
    BadKey(PlayerId),
    #[error("неверная подпись: {0}")]
    BadSignature(PlayerId),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyRing {
    keys: BTreeMap<PlayerId, PublicKey>,
}

impl KeyRing {
    #[must_use]
    pub fn new() -> KeyRing {
        KeyRing {
            keys: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn training() -> KeyRing {
        let mut keys = KeyRing::new();
        keys.insert(PlayerId(1), SecretKey::training(PlayerId(1)).public());
        keys.insert(PlayerId(2), SecretKey::training(PlayerId(2)).public());
        keys
    }

    pub fn insert(&mut self, player: PlayerId, key: PublicKey) -> Option<PublicKey> {
        self.keys.insert(player, key)
    }

    #[must_use]
    pub fn get(&self, player: PlayerId) -> Option<PublicKey> {
        self.keys.get(&player).copied()
    }

    /// # Errors
    ///
    /// - [`SignatureError::UnknownSigner`], если в связке нет ключа отправителя;
    /// - [`SignatureError::BadKey`], если байты ключа не являются точкой кривой;
    /// - [`SignatureError::BadSignature`], если подпись не сходится с транзакцией.
    pub fn verify(&self, signed: &SignedTransaction) -> Result<(), SignatureError> {
        let player = signed.transaction.sender;
        let key = self
            .get(player)
            .ok_or(SignatureError::UnknownSigner(player))?;
        let key = ed25519_dalek::VerifyingKey::from_bytes(key.as_bytes())
            .map_err(|_| SignatureError::BadKey(player))?;
        let signature = ed25519_dalek::Signature::from_bytes(signed.signature.as_bytes());
        key.verify_strict(&signed.transaction.to_bytes(), &signature)
            .map_err(|_| SignatureError::BadSignature(player))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PublicKey([u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature([u8; 64]);

impl PublicKey {
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> PublicKey {
        PublicKey(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Signature {
    #[must_use]
    pub fn from_bytes(bytes: [u8; 64]) -> Signature {
        Signature(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({self})")
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl<'a> Decode<'a> for Signature {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let bytes = reader.read_array()?;
        Ok(Self(bytes))
    }
}

impl<'a> Decode<'a> for SignedTransaction {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let transaction = Transaction::decode(reader)?;
        let signature = Signature::decode(reader)?;
        Ok(Self {
            transaction,
            signature,
        })
    }
}

impl<'a> Decode<'a> for PublicKey {
    fn decode(reader: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let bytes = reader.read_array()?;
        Ok(Self(bytes))
    }
}

impl Encode for PublicKey {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out);
    }
}

impl Encode for Signature {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out);
    }
}

impl Encode for SignedTransaction {
    fn encode(&self, out: &mut Vec<u8>) {
        self.transaction.encode(out);
        self.signature.encode(out);
    }
}
