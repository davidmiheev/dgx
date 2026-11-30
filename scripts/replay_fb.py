"""Reference replay of the C rasterizer dumps in tests/golden/fb.

Reproduces DGraphX's fbTriRast, fbTriARast and fbSegRast (Xfun.c) and
shadePhong and shadeHeight (DX.c) in numpy, and checks the result against
fb/<scene>.ppm and .depth bit for bit. It is the executable reference for the
Rust renderer (Phase 2); the format is in tests/golden/README.md.

    python3 scripts/replay_fb.py tests/golden/fb 3d-1 3d-2 ...

Needs numpy. Variant-1 scenes (~100k commands) take a few seconds each.
"""
import math
import struct
import sys

import numpy as np

REC = struct.Struct("<BBBBI3d3d3d24f")
C_PI = 3.14159265358  # DX.c's PI


def load(prefix):
    data = open(prefix + ".cmds", "rb").read()
    assert data[:8] == b"DGXFB001", data[:8]
    w, h, bg, n = struct.unpack_from("<4I", data, 8)
    off = 24
    light = np.array(struct.unpack_from("<3f", data, off), dtype=np.float32)
    off += 12
    palette = np.array(struct.unpack_from("<2048I", data, off), dtype=np.uint32)
    off += 2048 * 4
    cmds = [REC.unpack_from(data, off + i * REC.size) for i in range(n)]
    assert off + n * REC.size == len(data)
    return w, h, bg, light, palette, cmds


def shade_idx(t, n):
    # (int)((t/2. + .5)*n), t promoted to double, then clamped.
    i = np.trunc((t.astype(np.float64) / 2.0 + 0.5) * n)
    return np.clip(i, 0, n - 1).astype(np.int64)


def phong(at, light, palette):
    f = np.float32
    nx, ny, nz, vx, vy, vz = (at[:, k].astype(f) for k in range(6))
    inv_n = f(1) / np.sqrt(nx * nx + ny * ny + nz * nz + f(1e-30))
    inv_v = f(1) / np.sqrt(vx * vx + vy * vy + vz * vz + f(1e-30))
    nx, ny, nz = nx * inv_n, ny * inv_n, nz * inv_n
    vx, vy, vz = vx * inv_v, vy * inv_v, vz * inv_v
    nv = nx * vx + ny * vy + nz * vz
    flip = nv < 0
    nx, ny, nz = np.where(flip, -nx, nx), np.where(flip, -ny, ny), np.where(flip, -nz, nz)
    nv = np.where(flip, -nv, nv)
    l0, l1, l2 = light
    nl = nx * l0 + ny * l1 + nz * l2
    rv = f(2) * nl * nv - (l0 * vx + l1 * vy + l2 * vz)
    return palette[shade_idx(nl, 64) * 32 + shade_idx(rv, 32)]


def height(at, palette):
    a = at[:, 0].astype(np.float64)
    i = np.trunc((0.5 + np.arctan(1.0 * a) / C_PI) * 64).astype(np.int64)
    return palette[i * 32]


def replay(w, h, bg, light, palette, cmds):
    pix = np.full((h, w), bg, dtype=np.uint32)
    z = np.zeros((h, w), dtype=np.float32)
    for c in cmds:
        typ, shader, na, _, col = c[:5]
        xs, ys, qs = c[5:8], c[8:11], c[11:14]
        at = np.array(c[14:38], dtype=np.float32).reshape(3, 8)
        if typ == 2:
            ax, bx = xs[0], xs[1]
            ay, by = ys[0], ys[1]
            aq, bq = qs[0], qs[1]
            steps = int(max(abs(bx - ax), abs(by - ay)))
            t = np.arange(steps + 1, dtype=np.float64) / steps if steps else np.zeros(1)
            px = (ax + (bx - ax) * t + 0.5).astype(np.int64)  # trunc toward zero
            py = (ay + (by - ay) * t + 0.5).astype(np.int64)
            q = (aq + (bq - aq) * t).astype(np.float32)
            for x, y, qq in zip(px, py, q):  # sequential: later pixels see earlier writes
                if 0 <= x < w and 0 <= y < h and qq > z[y, x]:
                    z[y, x] = qq
                    pix[y, x] = col
            continue
        ax, bx, cx = xs
        ay, by, cy = ys
        aq, bq, cq = qs
        denom = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay)
        if denom == 0:  # degenerate: C skips it; a NaN denom draws nothing below
            continue
        xlo = max(0, int(min(ax, bx, cx))) if math.isfinite(min(ax, bx, cx)) else 0
        xhi = min(w - 1, math.ceil(max(ax, bx, cx))) if math.isfinite(max(ax, bx, cx)) else w - 1
        ylo = max(0, int(min(ay, by, cy))) if math.isfinite(min(ay, by, cy)) else 0
        yhi = min(h - 1, math.ceil(max(ay, by, cy))) if math.isfinite(max(ay, by, cy)) else h - 1
        if xlo > xhi or ylo > yhi:
            continue
        inv = 1.0 / denom
        gy, gx = np.mgrid[ylo:yhi + 1, xlo:xhi + 1]
        px, py = gx + 0.5, gy + 0.5
        w0 = ((bx - px) * (cy - py) - (cx - px) * (by - py)) * inv
        w1 = ((cx - px) * (ay - py) - (ax - px) * (cy - py)) * inv
        w2 = 1.0 - w0 - w1
        inside = (w0 >= 0) & (w1 >= 0) & (w2 >= 0)
        qd = w0 * aq + w1 * bq + w2 * cq
        q = qd.astype(np.float32)
        win = inside & (q > z[ylo:yhi + 1, xlo:xhi + 1])
        if not win.any():
            continue
        yy, xx = gy[win], gx[win]
        if typ == 0:
            colours = np.full(yy.shape, col, dtype=np.uint32)
        else:
            p0 = w0[win] * aq / qd[win]
            p1 = w1[win] * bq / qd[win]
            p2 = w2[win] * cq / qd[win]
            att = (p0[:, None] * at[0].astype(np.float64) + p1[:, None] * at[1].astype(np.float64)
                   + p2[:, None] * at[2].astype(np.float64)).astype(np.float32)
            colours = phong(att, light, palette) if shader == 1 else height(att, palette)
        z[yy, xx] = q[win]
        pix[yy, xx] = colours
    return pix, z


def main():
    fb = sys.argv[1]
    ok = True
    for scene in sys.argv[2:]:
        prefix = f"{fb}/{scene}"
        w, h, bg, light, palette, cmds = load(prefix)
        pix, z = replay(w, h, bg, light, palette, cmds)
        ppm = open(prefix + ".ppm", "rb").read()
        header = f"P6\n{w} {h}\n255\n".encode()
        assert ppm.startswith(header)
        rgb = np.frombuffer(ppm[len(header):], dtype=np.uint8).reshape(h, w, 3).astype(np.uint32)
        want = (rgb[:, :, 0] << 16) | (rgb[:, :, 1] << 8) | rgb[:, :, 2]
        wantz = np.frombuffer(open(prefix + ".depth", "rb").read(), dtype="<f4").reshape(h, w)
        dpix = int((pix != want).sum())
        dz = int((z.view(np.uint32) != wantz.view(np.uint32)).sum())
        kinds = [sum(1 for c in cmds if c[0] == k) for k in (0, 1, 2)]
        print(f"{scene}: {len(cmds)} commands (flat {kinds[0]}, shaded {kinds[1]}, segments {kinds[2]}); "
              f"colour mismatches {dpix}, depth mismatches {dz}")
        ok &= dpix == 0 and dz == 0
    sys.exit(0 if ok else 1)


main()
