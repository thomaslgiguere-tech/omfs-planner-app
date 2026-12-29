"""Draw the trial icon (1024 px PNG): a chin seen from the front, with a cut line. Usage: icone.py out.png"""
import struct, sys, zlib
import numpy as np

n = 1024
y, x = (np.mgrid[0:n, 0:n] + 0.5) / n * 2 - 1
soft = lambda d: np.clip(0.5 - d * n / 4, 0, 1)[..., None]  # signed distance -> coverage
q = np.maximum(np.abs(np.stack([x, y])) - 0.58, 0)
plate = soft(np.hypot(*q) - 0.24)
r = np.hypot(x / 0.56, (y + 0.22) / 0.72)
jaw = soft(np.maximum(np.abs(r - 0.82) - 0.2, -(y + 0.3)) * 0.55)
cut = soft(np.maximum(np.abs(y - 0.2 - 0.12 * np.abs(x)) - 0.022, np.abs(x) - 0.66))
c = np.array([30, 38, 50.0]) * (1.25 - 0.25 * (y[..., None] + 1))
c = c * (1 - jaw) + np.array([232, 217, 184]) * jaw
c = c * (1 - cut) + np.array([255, 120, 70]) * cut
img = np.concatenate([np.clip(c, 0, 255), plate * 255], 2).astype(np.uint8)
chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
raw = b"".join(b"\0" + row.tobytes() for row in img)
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))
