// SPDX-License-Identifier: MIT OR Apache-2.0
//! A PS Vita game's file as its PFS encrypts it, put back: the file is
//! stored decrypted, and read back encrypted as the card has it. A file is
//! encrypted in sectors of [`SECTOR`] bytes, the last perhaps shorter, each
//! AES-128-CBC under the title's data key from its own IV: the sector's
//! offset in the file, a 64-bit little-endian integer in the IV's first 8
//! bytes, XORed with the file's tweak mask. A sector's last bytes short of
//! an AES block are XORed with the encryption of the ciphertext block
//! before them, or of the IV in a sector shorter than a block.

use aes::Aes128;
use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};

use crate::crypto::{Key, cbc_decrypt, cbc_encrypt};

/// The bytes each sector of a file is encrypted in.
pub const SECTOR: u64 = 0x8000;

/// Sector `sector`'s IV under `mask`.
fn iv(mask: &[u8; 16], sector: u64) -> [u8; 16] {
    let mut iv = *mask;
    for (byte, offset) in iv.iter_mut().zip((sector * SECTOR).to_le_bytes()) {
        *byte ^= offset;
    }
    iv
}

/// XOR `tail`, shorter than a block, with `block` encrypted under `key`.
fn xor_tail(key: &Key, block: [u8; 16], tail: &mut [u8]) {
    let mut block = Array::from(block);
    Aes128::new(key.into()).encrypt_block(&mut block);
    for (byte, pad) in tail.iter_mut().zip(block.iter()) {
        *byte ^= pad;
    }
}

/// Encrypt `buf` in place: a file's sectors from its sector `first`, the
/// last shorter only at the file's end.
pub fn encrypt(key: &Key, mask: &[u8; 16], first: u64, buf: &mut [u8]) {
    crypt(key, mask, first, buf, true);
}

/// Decrypt `buf` in place, as [`encrypt`] encrypts it.
#[cfg_attr(not(feature = "write"), allow(dead_code))]
pub fn decrypt(key: &Key, mask: &[u8; 16], first: u64, buf: &mut [u8]) {
    crypt(key, mask, first, buf, false);
}

/// Each sector of `buf` encrypted or decrypted: its tail is keyed by the
/// last ciphertext block, so CBC runs before it encrypting, after it
/// decrypting.
fn crypt(key: &Key, mask: &[u8; 16], first: u64, buf: &mut [u8], encrypting: bool) {
    for (i, sector) in buf.chunks_mut(SECTOR as usize).enumerate() {
        let iv = iv(mask, first + i as u64);
        let whole = sector.len() / 16 * 16;
        let (blocks, tail) = sector.split_at_mut(whole);
        if encrypting {
            cbc_encrypt(key, &iv, blocks);
        }
        let before = match whole {
            0 => iv,
            _ => blocks[whole - 16..].try_into().unwrap(),
        };
        xor_tail(key, before, tail);
        if !encrypting {
            cbc_decrypt(key, &iv, blocks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors_round_trip_and_differ_by_their_iv() {
        let (key, mask) = ([7; 16], [9; 16]);
        // whole sectors, then a last one with a partial block, and files
        // shorter than a block, whose tail is keyed by the IV alone
        for len in [2 * SECTOR as usize + 37, SECTOR as usize, 33, 5, 0] {
            let plain: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let mut buf = plain.clone();
            encrypt(&key, &mask, 3, &mut buf);
            assert!(len == 0 || buf != plain);
            decrypt(&key, &mask, 3, &mut buf);
            assert_eq!(buf, plain);
        }
        // a read from a later sector agrees with the whole file's
        let plain = vec![0x5A; 2 * SECTOR as usize];
        let mut whole = plain.clone();
        encrypt(&key, &mask, 0, &mut whole);
        let mut second = plain[SECTOR as usize..].to_vec();
        encrypt(&key, &mask, 1, &mut second);
        assert_eq!(second, whole[SECTOR as usize..]);
        // and a sector's IV is its offset, so equal sectors differ
        assert_ne!(whole[..16], whole[SECTOR as usize..SECTOR as usize + 16]);
    }

    #[test]
    fn a_short_tail_is_keyed_by_the_last_ciphertext_block() {
        let (key, mask) = ([1; 16], [2; 16]);
        let mut buf = vec![0; 20];
        encrypt(&key, &mask, 0, &mut buf);
        let mut block = [0; 16];
        block.copy_from_slice(&buf[..16]);
        let mut pad = [0; 4];
        xor_tail(&key, block, &mut pad);
        assert_eq!(buf[16..], pad);
    }
}
