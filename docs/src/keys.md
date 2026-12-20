# Keys

oxyROMon ships no console key.
A few operations need one, which [`import-keys`](commands/import-keys.md) stores in oxyROMon's data directory, so a headless server needs no emulator:

| To                                              | You need                                  |
| ----------------------------------------------- | ----------------------------------------- |
| Compress a Wii ISO to RVZ or ORE, or export it to WBFS | The Wii common key                 |
| Export a Wii U disc or title to WUA or NUS      | The disc's key and the Wii U common key   |
| Export a Wii U title missing an H3 file         | The Wii U common key                      |
| Compress an NSP holding NCAs to NSZ             | Your Switch's `prod.keys` or `title.keys` |
| Name the NSPs, NSZs and XCIs of a DAT you create | Your Switch's `prod.keys` or `title.keys` |
| Compress a PS3 ISO to ORE without an IRD        | Its Redump `.dkey`                        |
| Compress a PS Vita card's files to ORE decrypted | The PS Vita keys below                   |
| Export a PS Vita card to NoNpDrm                 | `vita_bind_key`, below                   |

Every key file `import-keys` writes is readable by its owner only, and importing again after new dumps only adds or updates keys.

## Wii and Wii U

Wii and Wii U keys come from files in the format of Cemu's `keys.txt`: one 32-digit hex key per line, with anything after `#` or `;` ignored.
Disc keys and the Wii U common key can share a file.

A console's OTP dump, `otp.bin`, can be imported too: its Wii U and vWii common keys are taken from it, the vWii key serving the vWii titles a disc's update partition can carry.
The Wii common key comes from a Wii U's or a Wii's `otp.bin`, from BootMii's `keys.bin`, or from a line of its own in a keys file.

The keys are all merged into `wiiu_keys.txt`, as every key is tried, each key kept once.

## Switch

Switch keys come from `prod.keys` and `title.keys`, as Lockpick_RCM dumps them.
They are merged by name into `switch_keys.txt`, a newer value replacing an older one.
A `prod.keys` is checked first, as compressing will read it: one whose keys are not the real ones is refused, and nothing is written.

When only `title.keys` were imported, or nothing, `~/.switch/prod.keys`, where nsz keeps them, is read.
Importing, checking and decompressing NSZs never need keys.
`create-dats` reads them to name Switch games after the titles their NSPs, NSZs and XCIs hold.

[Switch OREs](switch.md#formats) can carry the console-wide header key and title keys. Keep them private.

## 3DS

3DS keys come from Azahar's `aes_keys.txt`, known by its key slots' names (`slot0x2CKeyX`) and its generator constant.
They are merged by name into `3ds_keys.txt`, in the same format, a newer value replacing an older one.
A key slot's key, `common0` to `common5` or the generator constant that is not 16 bytes is refused, and nothing is written.
They decrypt [3DS eShop titles](3ds.md#eshop-titles) and [encrypted cards](3ds.md#ore) as they convert to ORE.

Titles released after 2015 may encrypt their content with a seed, which they download with the game.
Your console's `seeddb.bin`, which GodMode9 builds from its seed database, holds one seed for each such title.
`seeddb.bin` is recognised by its layout, and its seeds are merged by title ID into `3ds_keys.txt` as `seed_<title ID>` lines.

A title's CDN folder rarely holds its ticket, which [exporting it to CIA](3ds.md#exporting-to-cia) needs.
Your console's tickets give their title keys instead: GodMode9 builds an `encTitleKeys.bin` from the console's `1:/dbs/ticket.db`, and the XS certificate tickets are signed with sits in the `certs.db` beside it.
Import both: `encTitleKeys.bin` is known by its layout, its keys merged by title into `3ds_title_keys.txt`, a newer one replacing an older one, and `certs.db` by the certificate, checked by its SHA-256.
A `decTitleKeys.bin`, the same layout decrypted, is refused.

## PlayStation 3

PS3 disc keys come from Redump's `.dkey` files, known by their extension, into `ps3_keys.txt`, one key per line, each kept once.
A disc's IRD gives its key already; a `.dkey` is for an ISO with none, and each key is tried against the disc, so a file's name does not matter.
See [PlayStation 3](ps3.md#disc-keys).

## PS Vita

PS Vita keys come from a text file of `name = hex` lines, under the names oxyROMon gives them, after those Vita3K and psvpfstools use:

| Name                 | Bytes | What it is                                              |
| -------------------- | ----: | ------------------------------------------------------- |
| `vita_bind_key`      |    16 | binds a game card's license to the card (`BIND_KEY`)    |
| `vita_contract_key0` |    16 | F00D's key for a title's game data (`contract_key0`)    |
| `vita_pfs_hmac_key0` |    20 | the PFS's tweak key (`hmac_key0`)                       |
| `vita_pfs_hmac_key1` |    20 | the PFS's ICV key (`hmac_key1`)                         |
| `vita_pfs_iv0`       |    16 | the PFS's ICV IV (`iv0`)                                |

They are merged by name into `vita_keys.txt`, in the same format, a newer value replacing an older one, and a key of the wrong size is refused, nothing written.
With all five, a game card's files go in its [ORE](vita.md#ore) decrypted; `vita_bind_key` alone [exports it to NoNpDrm](vita.md#exporting-to-nonpdrm).
