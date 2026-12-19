#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure the hash levels above the one ORE regenerates (#524).

Reads headers only, so it runs on a read-only library in place:
    measure.py [--keys ~/.switch/prod.keys] CARD.3ds|CARD.xci ...

For 3DS RomFS, ORE regenerates level 2 (§8.11). For Switch IVFC, it
regenerates the level that hashes the data (§8.13). HierarchicalSha256
has one hash level. Everything above those levels and below the master
hash is "upper": what multi-level regeneration could remove at most.
Per section it prints the upper bytes and, for each upper level, how
many data bytes a cold read of one 32-byte entry must hash.
"""

import argparse
import struct
import sys
from pathlib import Path

MIB = 1 << 20


def u32(b, at):
    return struct.unpack_from("<I", b, at)[0]


def u64(b, at):
    return struct.unpack_from("<Q", b, at)[0]


def read(f, at, n):
    f.seek(at)
    return f.read(n)


def cover(logs):
    """Data bytes under one 32-byte entry of each level, hashing the next
    level's blocks of 2**logs[i + 1] bytes, the last level being data."""
    out = []
    for k in range(len(logs) - 1):
        span = 1 << logs[k + 1]
        for log in logs[k + 2 :]:
            span = span // 32 * (1 << log)
        out.append(span)
    return out


def capped(spans, data):
    """A level's entry never needs more than its whole section's data."""
    return [min(span, data) for span in spans]


def ctr(path):
    sections = []
    with open(path, "rb") as f:
        if read(f, 0x100, 4) != b"NCSD":
            sys.exit(f"{path}: not an NCSD card")
        for p in range(8):
            off, size = struct.unpack_from("<II", read(f, 0x120 + 8 * p, 8))
            if not size:
                continue
            base = off * 0x200
            ncch = read(f, base, 0x200)
            if ncch[0x100:0x104] != b"NCCH":
                continue
            if not ncch[0x18F] & 4:
                print(f"{path.name}: partition {p} is encrypted, skipped")
                continue
            romfs = base + u32(ncch, 0x1B0) * 0x200
            ivfc = read(f, romfs, 0x60)
            if ivfc[:4] != b"IVFC":
                continue
            # levels 1, 2, 3: (size, log2 block)
            levels = [(u64(ivfc, 0x14 + 0x18 * k), u32(ivfc, 0x1C + 0x18 * k)) for k in range(3)]
            data = levels[2][0]
            # level 2 is regenerated; level 1 is upper
            upper = levels[0][0]
            logs = [lv[1] for lv in levels]
            sections.append((f"partition {p} RomFS", data, upper, capped(cover(logs)[:1], data)))
    return sections


def xts_decrypt(key, data, first_sector):
    from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

    out = bytearray()
    for i in range(0, len(data), 0x200):
        tweak = (first_sector + i // 0x200).to_bytes(16, "big")
        d = Cipher(algorithms.AES(key), modes.XTS(tweak)).decryptor()
        out += d.update(data[i : i + 0x200]) + d.finalize()
    return bytes(out)


def hfs0(f, at):
    head = read(f, at, 0x10)
    if head[:4] != b"HFS0":
        sys.exit(f"no HFS0 at {at:#x}")
    n, strtab = u32(head, 4), u32(head, 8)
    table = read(f, at + 0x10, n * 0x40 + strtab)
    data = at + 0x10 + n * 0x40 + strtab
    names = table[n * 0x40 :]
    for i in range(n):
        e = table[i * 0x40 : i * 0x40 + 0x40]
        name = names[u32(e, 0x10) :].split(b"\0")[0].decode()
        yield name, data + u64(e, 0), u64(e, 8)


def nca_sections(f, at, key, label):
    head = xts_decrypt(key, read(f, at, 0xC00), 0)
    if head[0x200:0x204] != b"NCA3":
        print(f"{label}: not NCA3, skipped")
        return []
    sections = []
    for i in range(4):
        start, end = struct.unpack_from("<II", head, 0x240 + 0x10 * i)
        if not end:
            continue
        fs = head[0x400 + 0x200 * i : 0x600 + 0x200 * i]
        hash_type, info = fs[3], fs[8:0x100]
        name = f"{label} section {i}"
        if hash_type == 3 and info[:4] == b"IVFC":
            count = u32(info, 0xC) - 1  # the master hash is the first
            levels = [(u64(info, 0x18 + 0x18 * k), u32(info, 0x20 + 0x18 * k)) for k in range(count)]
            data = levels[-1][0]
            # levels[-2] is regenerated; levels[:-2] are upper
            upper = sum(size for size, _ in levels[:-2])
            logs = [lv[1] for lv in levels]
            sections.append((name + " IVFC", data, upper, capped(cover(logs)[:-1], data)))
        elif hash_type == 2:
            count = u32(info, 0x24)
            sizes = [u64(info, 0x30 + 0x10 * k) for k in range(count)]
            upper = sum(sizes[:-2])
            sections.append((name + f" SHA256x{count - 1}", sizes[-1], upper, []))
        else:
            sections.append((name + f" hash type {hash_type}", 0, 0, []))
    return sections


def switch(path, key):
    sections = []
    with open(path, "rb") as f:
        base = next((b for b in (0, 0x1000) if read(f, b + 0x100, 4) == b"HEAD"), None)
        if base is None:
            sys.exit(f"{path}: not an XCI")
        root = base + u64(read(f, base + 0x130, 8), 0)
        for part, at, _ in hfs0(f, root):
            if part != "secure":
                continue
            for name, nca, _ in hfs0(f, at):
                if name.endswith(".nca"):
                    sections += nca_sections(f, nca, key, name[:12])
    return sections


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--keys", type=Path, default=Path.home() / ".switch/prod.keys")
    p.add_argument("cards", type=Path, nargs="+")
    args = p.parse_args()
    key = None
    total_data = total_upper = 0
    print("card\tsection\tdata MiB\tupper bytes\tupper %\tcold data per upper entry, MiB")
    for card in args.cards:
        if card.suffix == ".xci":
            if key is None:
                lines = args.keys.read_text().splitlines()
                key = bytes.fromhex(next(l.split("=")[1].strip() for l in lines if l.startswith("header_key ")))
            sections = switch(card, key)
        else:
            sections = ctr(card)
        data = sum(s[1] for s in sections)
        upper = sum(s[2] for s in sections)
        total_data += data
        total_upper += upper
        worst = max((c for s in sections for c in s[3]), default=0)
        smallest = min((c for s in sections for c in s[3]), default=0)
        print(
            f"{card.name}\tall {len(sections)}\t{data / MIB:.0f}\t{upper}\t"
            f"{100 * upper / max(data, 1):.4f}\t{smallest / MIB:.2f} to {worst / MIB:.2f}"
        )
    print(f"TOTAL\t\t{total_data / MIB:.0f}\t{total_upper}\t{100 * total_upper / max(total_data, 1):.4f}")


if __name__ == "__main__":
    main()
