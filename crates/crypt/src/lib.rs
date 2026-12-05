//! Mumble CryptState: OCB2-AES128 with the 4-byte UDP header used on the
//! voice channel. Ported from `CryptStateOCB2` in mumble-voip/mumble
//! (BSD-3-Clause). The doubling / S2 / S3 helpers are byte-oriented so the
//! result is identical on 32-bit armhf and 64-bit hosts.

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use cipher::generic_array::GenericArray;

const BLOCK: usize = 16;
const HEADER: usize = 4;

#[derive(Debug, Clone)]
pub struct CryptState {
    key: [u8; BLOCK],
    encrypt_iv: [u8; BLOCK],
    decrypt_iv: [u8; BLOCK],
    decrypt_history: [u8; 256],
    pub good: u32,
    pub late: u32,
    pub lost: u32,
    pub resync: u32,
}

impl CryptState {
    pub fn new(key: [u8; BLOCK], encrypt_iv: [u8; BLOCK], decrypt_iv: [u8; BLOCK]) -> Self {
        Self {
            key,
            encrypt_iv,
            decrypt_iv,
            decrypt_history: [0; 256],
            good: 0,
            late: 0,
            lost: 0,
            resync: 0,
        }
    }

    /// Client side of CryptSetup: encrypt with the client nonce, decrypt with
    /// the server nonce.
    pub fn from_setup(key: &[u8], client_nonce: &[u8], server_nonce: &[u8]) -> Option<Self> {
        if key.len() != BLOCK || client_nonce.len() != BLOCK || server_nonce.len() != BLOCK {
            return None;
        }
        let mut k = [0u8; BLOCK];
        let mut eiv = [0u8; BLOCK];
        let mut div = [0u8; BLOCK];
        k.copy_from_slice(key);
        eiv.copy_from_slice(client_nonce);
        div.copy_from_slice(server_nonce);
        Some(Self::new(k, eiv, div))
    }

    /// Current client nonce used for encrypting UDP packets.
    ///
    /// Murmur requests this value with an empty CryptSetup message when the
    /// server needs to resynchronize its decrypt state.
    pub fn client_nonce(&self) -> [u8; BLOCK] {
        self.encrypt_iv
    }

    /// Replace the server nonce used to decrypt UDP packets.
    ///
    /// This mirrors Mumble's CryptStateOCB2::setDecryptIV path used when the
    /// server sends a nonce-only CryptSetup response.
    pub fn set_server_nonce(&mut self, server_nonce: &[u8]) -> bool {
        if server_nonce.len() != BLOCK {
            return false;
        }
        self.decrypt_iv.copy_from_slice(server_nonce);
        self.resync = self.resync.saturating_add(1);
        true
    }

    pub fn encrypt(&mut self, plain: &[u8]) -> Option<Vec<u8>> {
        increment_iv(&mut self.encrypt_iv);
        let mut tag = [0u8; BLOCK];
        let mut encrypted = vec![0u8; HEADER + plain.len()];
        if !ocb_encrypt(&self.key, plain, &mut encrypted[HEADER..], &self.encrypt_iv, &mut tag, true)
        {
            return None;
        }
        encrypted[0] = self.encrypt_iv[0];
        encrypted[1] = tag[0];
        encrypted[2] = tag[1];
        encrypted[3] = tag[2];
        Some(encrypted)
    }

    pub fn decrypt(&mut self, source: &[u8]) -> Option<Vec<u8>> {
        if source.len() < HEADER {
            return None;
        }
        let plain_len = source.len() - HEADER;
        let ivbyte = source[0];
        let saveiv = self.decrypt_iv;
        let mut restore = false;
        let mut lost: i32 = 0;
        let mut late: i32 = 0;

        if ((self.decrypt_iv[0].wrapping_add(1)) & 0xff) == ivbyte {
            if ivbyte > self.decrypt_iv[0] {
                self.decrypt_iv[0] = ivbyte;
            } else if ivbyte < self.decrypt_iv[0] {
                self.decrypt_iv[0] = ivbyte;
                increment_iv_from(1, &mut self.decrypt_iv);
            } else {
                return None;
            }
        } else {
            let mut diff = ivbyte as i32 - self.decrypt_iv[0] as i32;
            if diff > 128 {
                diff -= 256;
            } else if diff < -128 {
                diff += 256;
            }

            if ivbyte < self.decrypt_iv[0] && (-30..0).contains(&diff) {
                late = 1;
                lost = -1;
                self.decrypt_iv[0] = ivbyte;
                restore = true;
            } else if ivbyte > self.decrypt_iv[0] && (-30..0).contains(&diff) {
                late = 1;
                lost = -1;
                self.decrypt_iv[0] = ivbyte;
                decrement_iv_from(1, &mut self.decrypt_iv);
                restore = true;
            } else if ivbyte > self.decrypt_iv[0] && diff > 0 {
                lost = ivbyte as i32 - self.decrypt_iv[0] as i32 - 1;
                self.decrypt_iv[0] = ivbyte;
            } else if ivbyte < self.decrypt_iv[0] && diff > 0 {
                lost = 256 - self.decrypt_iv[0] as i32 + ivbyte as i32 - 1;
                self.decrypt_iv[0] = ivbyte;
                increment_iv_from(1, &mut self.decrypt_iv);
            } else {
                return None;
            }

            if self.decrypt_history[self.decrypt_iv[0] as usize] == self.decrypt_iv[1] {
                self.decrypt_iv = saveiv;
                return None;
            }
        }

        let mut tag = [0u8; BLOCK];
        let mut dst = vec![0u8; plain_len];
        let ok = ocb_decrypt(
            &self.key,
            &source[HEADER..],
            &mut dst,
            &self.decrypt_iv,
            &mut tag,
        );
        if !ok || tag[0] != source[1] || tag[1] != source[2] || tag[2] != source[3] {
            self.decrypt_iv = saveiv;
            return None;
        }
        self.decrypt_history[self.decrypt_iv[0] as usize] = self.decrypt_iv[1];
        if restore {
            self.decrypt_iv = saveiv;
        }

        self.good = self.good.saturating_add(1);
        if late > 0 {
            self.late = self.late.saturating_add(late as u32);
        } else if (self.late as i32) > late.abs() {
            self.late -= late.unsigned_abs();
        }
        if lost > 0 {
            self.lost = self.lost.saturating_add(lost as u32);
        } else if (self.lost as i32) > lost.abs() {
            self.lost -= lost.unsigned_abs();
        }
        Some(dst)
    }
}

fn increment_iv(iv: &mut [u8; BLOCK]) {
    increment_iv_from(0, iv);
}

fn increment_iv_from(start: usize, iv: &mut [u8; BLOCK]) {
    for byte in iv.iter_mut().skip(start) {
        *byte = byte.wrapping_add(1);
        if *byte != 0 {
            break;
        }
    }
}

fn decrement_iv_from(start: usize, iv: &mut [u8; BLOCK]) {
    for byte in iv.iter_mut().skip(start) {
        let prev = *byte;
        *byte = byte.wrapping_sub(1);
        if prev != 0 {
            break;
        }
    }
}

fn aes_encrypt(key: &[u8; BLOCK], src: &[u8]) -> [u8; BLOCK] {
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let mut block = GenericArray::clone_from_slice(src);
    cipher.encrypt_block(&mut block);
    let mut out = [0u8; BLOCK];
    out.copy_from_slice(&block);
    out
}

fn aes_decrypt(key: &[u8; BLOCK], src: &[u8]) -> [u8; BLOCK] {
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let mut block = GenericArray::clone_from_slice(src);
    cipher.decrypt_block(&mut block);
    let mut out = [0u8; BLOCK];
    out.copy_from_slice(&block);
    out
}

fn xor_block(a: &[u8; BLOCK], b: &[u8; BLOCK]) -> [u8; BLOCK] {
    let mut out = [0u8; BLOCK];
    for i in 0..BLOCK {
        out[i] = a[i] ^ b[i];
    }
    out
}

/// GF(2^128) doubling used by OCB2 (`S2` in the official source).
fn s2(block: &mut [u8; BLOCK]) {
    let carry = block[0] >> 7;
    for i in 0..BLOCK - 1 {
        block[i] = (block[i] << 1) | (block[i + 1] >> 7);
    }
    block[BLOCK - 1] = (block[BLOCK - 1] << 1) ^ (carry.wrapping_mul(0x87));
}

fn s3(block: &mut [u8; BLOCK]) {
    let mut doubled = *block;
    s2(&mut doubled);
    *block = xor_block(block, &doubled);
}

fn ocb_encrypt(
    key: &[u8; BLOCK],
    mut plain: &[u8],
    mut encrypted: &mut [u8],
    nonce: &[u8; BLOCK],
    tag: &mut [u8; BLOCK],
    modify_plain_on_xex: bool,
) -> bool {
    let mut success = true;
    let mut delta = aes_encrypt(key, nonce);
    let mut checksum = [0u8; BLOCK];

    while plain.len() > BLOCK {
        let mut flip = false;
        if plain.len() - BLOCK <= BLOCK {
            let sum = plain[..BLOCK - 1].iter().fold(0u8, |a, b| a | b);
            if sum == 0 {
                if modify_plain_on_xex {
                    flip = true;
                } else {
                    success = false;
                }
            }
        }
        s2(&mut delta);
        let mut tmp = [0u8; BLOCK];
        tmp.copy_from_slice(&plain[..BLOCK]);
        tmp = xor_block(&delta, &tmp);
        if flip {
            tmp[0] ^= 1;
        }
        tmp = aes_encrypt(key, &tmp);
        let out = xor_block(&delta, &tmp);
        encrypted[..BLOCK].copy_from_slice(&out);

        let mut plain_block = [0u8; BLOCK];
        plain_block.copy_from_slice(&plain[..BLOCK]);
        checksum = xor_block(&checksum, &plain_block);
        if flip {
            checksum[0] ^= 1;
        }

        plain = &plain[BLOCK..];
        encrypted = &mut encrypted[BLOCK..];
    }

    s2(&mut delta);
    let mut tmp = [0u8; BLOCK];
    let bitlen = (plain.len() * 8) as u32;
    tmp[12..].copy_from_slice(&bitlen.to_be_bytes());
    tmp = xor_block(&tmp, &delta);
    let pad = aes_encrypt(key, &tmp);

    let mut last = [0u8; BLOCK];
    last[..plain.len()].copy_from_slice(plain);
    last[plain.len()..].copy_from_slice(&pad[plain.len()..]);
    checksum = xor_block(&checksum, &last);
    let xored = xor_block(&pad, &last);
    encrypted[..plain.len()].copy_from_slice(&xored[..plain.len()]);

    s3(&mut delta);
    let tag_in = xor_block(&delta, &checksum);
    *tag = aes_encrypt(key, &tag_in);
    success
}

fn ocb_decrypt(
    key: &[u8; BLOCK],
    mut encrypted: &[u8],
    mut plain: &mut [u8],
    nonce: &[u8; BLOCK],
    tag: &mut [u8; BLOCK],
) -> bool {
    let mut success = true;
    let mut delta = aes_encrypt(key, nonce);
    let mut checksum = [0u8; BLOCK];

    while encrypted.len() > BLOCK {
        s2(&mut delta);
        let mut tmp = [0u8; BLOCK];
        tmp.copy_from_slice(&encrypted[..BLOCK]);
        tmp = xor_block(&delta, &tmp);
        tmp = aes_decrypt(key, &tmp);
        let out = xor_block(&delta, &tmp);
        plain[..BLOCK].copy_from_slice(&out);
        checksum = xor_block(&checksum, &out);
        encrypted = &encrypted[BLOCK..];
        plain = &mut plain[BLOCK..];
    }

    s2(&mut delta);
    let mut tmp = [0u8; BLOCK];
    let bitlen = (encrypted.len() * 8) as u32;
    tmp[12..].copy_from_slice(&bitlen.to_be_bytes());
    tmp = xor_block(&tmp, &delta);
    let pad = aes_encrypt(key, &tmp);

    let mut last = [0u8; BLOCK];
    last[..encrypted.len()].copy_from_slice(encrypted);
    last = xor_block(&last, &pad);
    checksum = xor_block(&checksum, &last);
    plain[..encrypted.len()].copy_from_slice(&last[..encrypted.len()]);

    if last[..BLOCK - 1] == delta[..BLOCK - 1] {
        success = false;
    }

    s3(&mut delta);
    let tag_in = xor_block(&delta, &checksum);
    *tag = aes_encrypt(key, &tag_in);
    success
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (CryptState, CryptState) {
        let key = [0x11u8; 16];
        let client = [0x22u8; 16];
        let server = [0x33u8; 16];
        let a = CryptState::from_setup(&key, &client, &server).unwrap();
        // Peer: encrypt with our decrypt IV, decrypt with our encrypt IV.
        let b = CryptState::new(key, server, client);
        (a, b)
    }

    #[test]
    fn roundtrip_short_and_long() {
        let (mut a, mut b) = pair();
        for payload in [
            b"".as_slice(),
            b"x".as_slice(),
            b"hello mumble".as_slice(),
            &[7u8; 16][..],
            &[9u8; 17][..],
            &[3u8; 48][..],
            &[1u8; 63][..],
        ] {
            let ct = a.encrypt(payload).expect("encrypt");
            assert_eq!(ct.len(), payload.len() + 4);
            let pt = b.decrypt(&ct).expect("decrypt");
            assert_eq!(pt, payload);
        }
    }

    #[test]
    fn rejects_bit_flip() {
        let (mut a, mut b) = pair();
        let mut ct = a.encrypt(b"voice-frame").unwrap();
        ct[7] ^= 0x01;
        assert!(b.decrypt(&ct).is_none());
    }

    #[test]
    fn rejects_replay() {
        let (mut a, mut b) = pair();
        let ct = a.encrypt(b"once").unwrap();
        assert!(b.decrypt(&ct).is_some());
        assert!(b.decrypt(&ct).is_none());
    }

    #[test]
    fn late_packet_still_decrypts() {
        let (mut a, mut b) = pair();
        let first = a.encrypt(b"one").unwrap();
        let second = a.encrypt(b"two").unwrap();
        assert_eq!(b.decrypt(&second).unwrap(), b"two");
        assert_eq!(b.decrypt(&first).unwrap(), b"one");
    }

    #[test]
    fn setup_rejects_wrong_lengths() {
        assert!(CryptState::from_setup(&[1; 15], &[2; 16], &[3; 16]).is_none());
        assert!(CryptState::from_setup(&[1; 16], &[2; 15], &[3; 16]).is_none());
    }

    #[test]
    fn nonce_resync_exposes_client_nonce_and_updates_server_nonce() {
        let key = [0x11u8; 16];
        let client = [0x22u8; 16];
        let server = [0x33u8; 16];
        let mut state = CryptState::from_setup(&key, &client, &server).unwrap();
        assert_eq!(state.client_nonce(), client);
        assert!(state.set_server_nonce(&[0x44u8; 16]));
        assert_eq!(state.resync, 1);
        assert!(!state.set_server_nonce(&[0x55u8; 15]));
        assert_eq!(state.resync, 1);
    }
}
