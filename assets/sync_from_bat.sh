#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

BAT_DIR="${1:-../../bat}"

if [[ -d "$BAT_DIR" ]]; then
  git -C "$BAT_DIR" pull --ff-only --recurse-submodules=no
else
  git clone --depth 1 --no-recurse-submodules https://github.com/sharkdp/bat "$BAT_DIR"
fi

python3 - "$BAT_DIR/assets" . <<'PY'
import os
import struct
import sys
import zlib

src_dir, dst_dir = sys.argv[1], sys.argv[2]

# bat stores syntaxes.bin as uncompressed bincode(SyntaxSet); silicon expects zlib-compressed.
with open(os.path.join(src_dir, "syntaxes.bin"), "rb") as f:
    syntaxes_raw = f.read()
with open(os.path.join(dst_dir, "syntaxes.bin"), "wb") as f:
    f.write(zlib.compress(syntaxes_raw, level=9))

# bat stores themes.bin as bincode(BTreeMap<String, Vec<u8>>) where each value is zlib(bincode(Theme));
# silicon expects zlib(bincode(ThemeSet { themes: BTreeMap<String, Theme> })).
with open(os.path.join(src_dir, "themes.bin"), "rb") as f:
    data = f.read()

off = 0
count = struct.unpack_from("<Q", data, off)[0]
off += 8
out = bytearray(struct.pack("<Q", count))
for _ in range(count):
    klen = struct.unpack_from("<Q", data, off)[0]
    off += 8
    key = data[off : off + klen]
    off += klen
    vlen = struct.unpack_from("<Q", data, off)[0]
    off += 8
    val = data[off : off + vlen]
    off += vlen
    out += struct.pack("<Q", klen) + key + zlib.decompress(val)

if off != len(data):
    raise RuntimeError(f"unexpected trailing bytes in themes.bin: {off} != {len(data)}")

with open(os.path.join(dst_dir, "themes.bin"), "wb") as f:
    f.write(zlib.compress(bytes(out), level=9))
PY

echo "Finished."
