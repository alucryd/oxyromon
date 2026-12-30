# benchmark

Measures read and write speeds in the ROM and temporary directories, and ranks the checksum algorithms.

It writes one test file, `.oxyromon`, in each directory and deletes it.

```sh
oxyromon benchmark
```

CRC is usually fastest, then SHA1, then MD5, though it depends on your hardware.

```text
{{#include help/benchmark.txt}}
```
