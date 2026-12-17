//! The device's own certificate authority: a CA made once and kept, a leaf made for the address the
//! link has now, and the X.509 DER both need. There is no clock and no openssl on the part: validity is
//! fixed and ECDSA nonces are deterministic (RFC 6979), so a stored scalar always describes the same CA.

use alloc::vec::Vec;

use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer;
use p256::pkcs8::EncodePrivateKey;
use sha2::{Digest, Sha256};

use crate::drivers::credentials::{CA_KEY_BYTES, CertNames};

/// The name the page is served under; the leaf always lists it.
pub const HOST: &[u8] = b"vanling.local";
/// The setup access point and the loopback are always trusted, so setup and a local check
/// work before DHCP hands out an address.
pub const SETUP_ADDRESS: [u8; 4] = [192, 168, 4, 1];
pub const LOOPBACK: [u8; 4] = [127, 0, 0, 1];

const CA_COMMON_NAME: &[u8] = b"vanling device CA";
const NOT_BEFORE: &[u8] = b"260101000000Z";
const NOT_AFTER: &[u8] = b"360101000000Z";

const OID_ECDSA_SHA256: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
const OID_EC_PUBLIC_KEY: &[u8] = &[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_PRIME256V1: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const OID_COMMON_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];
const OID_BASIC_CONSTRAINTS: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x13];
const OID_KEY_USAGE: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x0f];
const OID_EXTENDED_KEY_USAGE: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x25];
const OID_SUBJECT_ALT_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x11];
const OID_SERVER_AUTH: &[u8] = &[0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];

/// A CA and the extra names its leaf should carry.
pub struct Ca {
    key: SigningKey,
    der: Vec<u8>,
    fingerprint: [u8; 32],
    names: CertNames,
}

impl Ca {
    /// Rebuild the CA from the scalar the credential record kept.
    pub fn from_scalar(scalar: &[u8; CA_KEY_BYTES], names: CertNames) -> Option<Self> {
        let key = SigningKey::from_slice(scalar).ok()?;
        Self::from_key(key, names)
    }

    /// Make a CA and hand back the scalar to persist. `fill` is the caller's entropy source.
    pub fn generate(fill: impl FnMut(&mut [u8]), names: CertNames) -> Option<(Self, [u8; 32])> {
        let key = keypair(fill)?;
        let scalar = scalar_of(&key);
        Self::from_key(key, names).map(|ca| (ca, scalar))
    }

    fn from_key(key: SigningKey, names: CertNames) -> Option<Self> {
        let public = key.verifying_key().to_sec1_point(false);
        let name = common_name(CA_COMMON_NAME);
        let extensions = seq(&[
            extension(OID_BASIC_CONSTRAINTS, true, &tlv(0x30, &tlv(0x01, &[0xff]))),
            extension(OID_KEY_USAGE, true, &bit_string(1, &[0x06])),
        ]);
        let tbs = tbs(
            &name,
            &name,
            public.as_bytes(),
            &serial_of(public.as_bytes()),
            &extensions,
        );
        let der = certificate(&key, tbs);
        let mut fingerprint = [0u8; 32];
        fingerprint.copy_from_slice(&Sha256::digest(&der));
        Some(Self {
            key,
            der,
            fingerprint,
            names,
        })
    }

    /// The DER a browser installs as its anchor.
    pub fn der(&self) -> &[u8] {
        &self.der
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    pub fn names(&self) -> &CertNames {
        &self.names
    }

    /// A leaf for the current address, as its DER and PKCS#8 key. `fill` is the entropy
    /// source for the leaf key, which is never persisted.
    pub fn leaf(
        &self,
        address: Option<[u8; 4]>,
        fill: impl FnMut(&mut [u8]),
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let key = keypair(fill)?;
        let secret: p256::SecretKey = (&key).into();
        let pkcs8 = secret.to_pkcs8_der().ok()?;
        let public = key.verifying_key().to_sec1_point(false);
        let extensions = seq(&[
            extension(OID_BASIC_CONSTRAINTS, true, &tlv(0x30, &[])),
            extension(OID_KEY_USAGE, true, &bit_string(7, &[0x80])),
            extension(OID_EXTENDED_KEY_USAGE, false, &tlv(0x30, OID_SERVER_AUTH)),
            extension(
                OID_SUBJECT_ALT_NAME,
                false,
                &alt_names(address, &self.names),
            ),
        ]);
        let tbs = tbs(
            &common_name(CA_COMMON_NAME),
            &common_name(HOST),
            public.as_bytes(),
            &serial_of(public.as_bytes()),
            &extensions,
        );
        Some((certificate(&self.key, tbs), pkcs8.as_bytes().to_vec()))
    }
}

fn keypair(mut fill: impl FnMut(&mut [u8])) -> Option<SigningKey> {
    // A random 32-byte string is a valid scalar with overwhelming probability; a zero or an
    // out-of-range draw is retried rather than reduced.
    for _ in 0..4 {
        let mut bytes = [0u8; 32];
        fill(&mut bytes);
        if let Ok(key) = SigningKey::from_slice(&bytes) {
            return Some(key);
        }
    }
    None
}

fn scalar_of(key: &SigningKey) -> [u8; CA_KEY_BYTES] {
    let bytes = key.to_bytes();
    let mut scalar = [0u8; CA_KEY_BYTES];
    scalar.copy_from_slice(&bytes);
    scalar
}

fn serial_of(public: &[u8]) -> [u8; 8] {
    let digest = Sha256::digest(public);
    let mut serial = [0u8; 8];
    serial.copy_from_slice(&digest[..8]);
    serial[0] = (serial[0] & 0x7f) | 0x01;
    serial
}

fn tbs(issuer: &[u8], subject: &[u8], public: &[u8], serial: &[u8], extensions: &[u8]) -> Vec<u8> {
    let algorithm = seq(&[OID_ECDSA_SHA256.to_vec()]);
    let validity = seq(&[tlv(0x17, NOT_BEFORE), tlv(0x17, NOT_AFTER)]);
    let spki = seq(&[
        seq(&[OID_EC_PUBLIC_KEY.to_vec(), OID_PRIME256V1.to_vec()]),
        bit_string(0, public),
    ]);
    seq(&[
        tlv(0xa0, &tlv(0x02, &[2])),
        integer(serial),
        algorithm,
        issuer.to_vec(),
        validity,
        subject.to_vec(),
        spki,
        tlv(0xa3, extensions),
    ])
}

fn certificate(key: &SigningKey, tbs: Vec<u8>) -> Vec<u8> {
    let signature: p256::ecdsa::Signature = key.sign(&tbs);
    let (r, s) = signature.split_bytes();
    let value = seq(&[integer(&r), integer(&s)]);
    seq(&[
        tbs,
        seq(&[OID_ECDSA_SHA256.to_vec()]),
        bit_string(0, &value),
    ])
}

fn common_name(name: &[u8]) -> Vec<u8> {
    let attribute = seq(&[OID_COMMON_NAME.to_vec(), tlv(0x0c, name)]);
    seq(&[tlv(0x31, &attribute)])
}

fn extension(oid: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    if critical {
        seq(&[oid.to_vec(), tlv(0x01, &[0xff]), tlv(0x04, value)])
    } else {
        seq(&[oid.to_vec(), tlv(0x04, value)])
    }
}

fn alt_names(address: Option<[u8; 4]>, names: &CertNames) -> Vec<u8> {
    let mut entries = alloc::vec![tlv(0x82, HOST)];
    let mut addresses = [SETUP_ADDRESS, LOOPBACK, [0; 4]];
    let mut count = 2;
    if let Some(address) = address
        && address != SETUP_ADDRESS
        && address != LOOPBACK
    {
        addresses[2] = address;
        count = 3;
    }
    for address in &addresses[..count] {
        entries.push(tlv(0x87, address));
    }
    for name in names.iter() {
        entries.push(tlv(0x82, name));
    }
    seq(&entries)
}

fn integer(bytes: &[u8]) -> Vec<u8> {
    let mut body = bytes;
    while body.len() > 1 && body[0] == 0 {
        body = &body[1..];
    }
    let mut value = Vec::with_capacity(body.len() + 1);
    if body[0] & 0x80 != 0 {
        value.push(0);
    }
    value.extend_from_slice(body);
    tlv(0x02, &value)
}

fn bit_string(unused: u8, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(unused);
    body.extend_from_slice(bytes);
    tlv(0x03, &body)
}

/// One DER value with its length prefix. `body` is the already-encoded contents.
fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.push(tag);
    if body.len() < 0x80 {
        out.push(body.len() as u8);
    } else {
        let bytes = (body.len() as u32).to_be_bytes();
        let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(3);
        out.push(0x80 | (4 - first) as u8);
        out.extend_from_slice(&bytes[first..]);
    }
    out.extend_from_slice(body);
    out
}

/// A SEQUENCE whose members are already encoded.
fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::with_capacity(parts.iter().map(|part| part.len()).sum());
    for part in parts {
        body.extend_from_slice(part);
    }
    tlv(0x30, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier;

    fn seeded() -> impl FnMut(&mut [u8]) {
        let mut counter = 0u8;
        move |out: &mut [u8]| {
            for byte in out {
                counter = counter.wrapping_add(7).wrapping_mul(3);
                *byte = counter;
            }
        }
    }

    /// Split a DER value into its contents and the bytes that follow.
    fn split(der: &[u8]) -> (&[u8], &[u8]) {
        let (length, rest) = length_of(&der[1..]);
        (&rest[..length], &rest[length..])
    }

    fn length_of(der: &[u8]) -> (usize, &[u8]) {
        if der[0] < 0x80 {
            (usize::from(der[0]), &der[1..])
        } else {
            let count = usize::from(der[0] & 0x7f);
            let mut length = 0usize;
            for byte in &der[1..=count] {
                length = (length << 8) | usize::from(*byte);
            }
            (length, &der[1 + count..])
        }
    }

    /// The last field of a certificate is the signature BIT STRING over the first.
    fn verify(anchor: &Ca, leaf: &[u8]) {
        assert_eq!(leaf[0], 0x30, "a certificate is a SEQUENCE");
        let (body, _) = split(leaf);
        let (tbs, rest) = split(body);
        let (algorithm, rest) = split(rest);
        assert!(algorithm.ends_with(OID_ECDSA_SHA256), "SHA-256 with ECDSA");
        let (signature, _) = split(rest);
        assert_eq!(signature[0], 0, "no unused bits");
        let (values, _) = split(&signature[1..]);
        let (r, rest) = split(values);
        let (s, _) = split(rest);
        let mut tbs_with_header = Vec::new();
        tbs_with_header.extend_from_slice(&tlv(0x30, tbs));
        let key = *anchor.key.verifying_key();
        let signature = p256::ecdsa::Signature::from_scalars(pad(r), pad(s)).expect("two scalars");
        key.verify(&tbs_with_header, &signature)
            .expect("the CA signs its leaf");
    }

    fn pad(bytes: &[u8]) -> [u8; 32] {
        let bytes = match bytes.split_first() {
            Some((0, rest)) if rest.len() == 32 => rest,
            _ => bytes,
        };
        let mut out = [0u8; 32];
        out[32 - bytes.len()..].copy_from_slice(bytes);
        out
    }

    #[test]
    fn the_same_scalar_rebuilds_the_same_anchor() {
        let (ca, scalar) = Ca::generate(seeded(), CertNames::EMPTY).expect("a key");
        let again = Ca::from_scalar(&scalar, CertNames::EMPTY).expect("the same key");
        assert_eq!(ca.der(), again.der());
        assert_eq!(ca.fingerprint(), again.fingerprint());
    }

    #[test]
    fn a_leaf_is_signed_by_the_ca_and_lists_the_address() {
        let (ca, _) = Ca::generate(seeded(), CertNames::EMPTY).expect("a key");
        let (leaf, pkcs8) = ca.leaf(Some([192, 168, 1, 136]), seeded()).expect("a leaf");
        verify(&ca, &leaf);
        assert!(!pkcs8.is_empty(), "PKCS#8 key for rustls");
        let mut address = alloc::vec![0x87, 4];
        address.extend_from_slice(&[192, 168, 1, 136]);
        assert!(
            leaf.windows(address.len()).any(|window| window == address),
            "the current address is a SAN"
        );
    }

    /// A leaf whose key is not the one it lists fails every handshake at the certificate check, so
    /// pin the public half the certificate carries to the key rustls signs with.
    #[test]
    fn the_leaf_lists_the_key_it_signs_with() {
        use p256::elliptic_curve::sec1::ToSec1Point;
        use p256::pkcs8::DecodePrivateKey;

        let (ca, _) = Ca::generate(seeded(), CertNames::EMPTY).expect("a key");
        let (leaf, pkcs8) = ca.leaf(None, seeded()).expect("a leaf");
        let (body, _) = split(&leaf);
        let (tbs, _) = split(body);
        let mut rest = tbs;
        // version, serial, signature algorithm, issuer, validity, subject, then the key.
        for _ in 0..6 {
            let (_, after) = split(rest);
            rest = after;
        }
        let (spki, _) = split(rest);
        let (algorithm, bits) = split(spki);
        assert!(algorithm.ends_with(OID_PRIME256V1), "the leaf key is P-256");
        let (bits, _) = split(bits);
        assert_eq!(bits[0], 0, "no unused bits");
        let stored = p256::SecretKey::from_pkcs8_der(&pkcs8).expect("the key rustls loads");
        let listed = stored.public_key().to_sec1_point(false);
        assert_eq!(
            listed.as_bytes(),
            &bits[1..],
            "the certificate lists the key rustls signs with"
        );
    }

    #[test]
    fn a_stored_name_reaches_the_leaf() {
        let mut names = CertNames::empty();
        names.set_from_text("desk.example").expect("a DNS name");
        let (ca, _) = Ca::generate(seeded(), names).expect("a key");
        let (leaf, _) = ca.leaf(None, seeded()).expect("a leaf");
        let needle = b"desk.example";
        assert!(
            leaf.windows(needle.len()).any(|window| window == needle),
            "the extra name is encoded"
        );
    }
}
