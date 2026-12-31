// SPDX-License-Identifier: MIT
//! A ticket's title key (`Fs/Ticket.py`).

/// Extract `(rights_id, encrypted title key)` from a ticket.
pub fn parse_ticket(tik: &[u8]) -> Option<([u8; 16], [u8; 16])> {
    let sig_type = u32::from_le_bytes(tik.get(0..4)?.try_into().ok()?);
    let sig_size = match sig_type {
        0x010000 | 0x010003 => 0x200, // RSA-4096
        0x010001 | 0x010004 => 0x100, // RSA-2048
        0x010002 | 0x010005 => 0x3C,  // ECDSA
        _ => return None,
    };
    let data = 4 + sig_size + (0x40 - (sig_size + 4) % 0x40);
    let key = tik.get(data + 0x40..data + 0x50)?.try_into().ok()?;
    let rights_id = tik.get(data + 0x160..data + 0x170)?.try_into().ok()?;
    Some((rights_id, key))
}
