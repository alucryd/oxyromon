// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reconstruct a Switch NCA header. Each data unit is a whole sector,
//! so XTS never needs ciphertext stealing.

use aes::Aes128;
use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};

pub const HEADER: usize = 0xc00;

pub fn encrypt(header: &mut [u8; HEADER], key: &[u8; 32]) {
    let [data, tweak] = key.as_chunks::<16>().0 else {
        unreachable!()
    };
    let data = Aes128::new(data.into());
    let tweak = Aes128::new(tweak.into());
    for (number, sector) in header.as_chunks_mut::<512>().0.iter_mut().enumerate() {
        let mut seed = Array::from((number as u128).to_be_bytes());
        tweak.encrypt_block(&mut seed);
        // The sector number is big-endian, the field element little-endian.
        let mut t = u128::from_le_bytes(seed.into());
        for block in sector.as_chunks_mut::<16>().0 {
            let mut x = Array::from((u128::from_le_bytes(*block) ^ t).to_le_bytes());
            data.encrypt_block(&mut x);
            *block = (u128::from_le_bytes(x.into()) ^ t).to_le_bytes();
            t = (t << 1) ^ (0x87 * (t >> 127));
        }
    }
}
