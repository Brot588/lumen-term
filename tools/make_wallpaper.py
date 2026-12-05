from PIL import Image, ImageFilter
import numpy as np
import os

W, H = 2560, 1440
rng = np.random.default_rng(11)

y, x = np.mgrid[0:H, 0:W].astype(np.float32)
u = x / (W - 1)
v = y / (H - 1)

sky = np.zeros((H, W, 3), np.float32)
sky += np.array([5, 8, 18], np.float32)[None, None, :] * (1 - v[..., None])
sky += np.array([8, 12, 26], np.float32)[None, None, :] * v[..., None]

# soft blue glow
dist = ((u - 0.32) * 1.6) ** 2 + ((v - 0.42) * 1.0) ** 2
sky += np.exp(-dist * 6.0)[..., None] * np.array([14, 26, 54], np.float32)

# aurora curtains
xs = np.linspace(0, 2 * np.pi, W, dtype=np.float32)
ribbons = [
    (0.26, 0.060, 1.10, 0.4, 0.022, 3.2, 0.030, 1.0),
    (0.40, 0.075, 0.85, 2.0, 0.026, 2.5, 0.026, 0.85),
    (0.53, 0.050, 1.55, 4.2, 0.020, 3.8, 0.022, 0.55),
]
colors = [
    (np.array([70, 230, 205], np.float32), np.array([70, 150, 255], np.float32)),
    (np.array([60, 140, 255], np.float32), np.array([150, 100, 255], np.float32)),
    (np.array([150, 100, 255], np.float32), np.array([235, 120, 245], np.float32)),
]
for (base, amp1, f1, ph1, amp2, f2, width, strength), (ca, cb) in zip(ribbons, colors):
    center = (
        base
        + amp1 * np.sin(xs * f1 + ph1)
        + amp2 * np.sin(xs * f2 + ph1 * 1.8)
    ) * H
    sigma = width * H
    band = np.exp(-0.5 * ((y - center[None, :]) / sigma) ** 2)
    # vertical curtain striations
    curtains = 0.72 + 0.28 * np.sin(x[None, :, :] * 0.11 + y[None, :, :] * 0.012 + ph1)
    band = band * curtains[0]
    t = (0.5 + 0.5 * np.sin(xs * 0.65 + ph1))[:, None]
    color = ca[None, :] * (1 - t) + cb[None, :] * t
    sky += band[..., None] * color[None, :, :] * (strength * 0.52)

# stars
for _ in range(650):
    sx = int(rng.integers(0, W))
    sy = int(float(rng.power(1.8)) * H * 0.62)
    b = float(rng.uniform(30, 120))
    sky[max(0, sy - 1):sy + 2, max(0, sx - 1):sx + 2] += b
    sky[sy, sx] += np.array([b * 0.4, b * 0.5, b], np.float32)

# --- mountains ---
horizon = 0.72

def mountain(profile, color, rim):
    mask = y > profile[None, :] * H
    sky[mask] = sky[mask] * 0.10 + np.array(color, np.float32)
    edge = np.abs(y - profile[None, :] * H)
    rim_mask = mask & (edge < 3.0)
    sky[rim_mask] = sky[rim_mask] * 0.35 + np.array(rim, np.float32) * 0.35

p1 = 0.60 + 0.045 * np.sin(xs * 0.9) + 0.020 * np.sin(xs * 2.7 + 1.2)
mountain(p1, (6, 9, 18), (30, 70, 90))

p2 = 0.665 + 0.035 * np.sin(xs * 1.7 + 2.4) + 0.014 * np.sin(xs * 4.1)
mountain(p2, (4, 6, 12), (20, 55, 75))

# --- lake reflection ---
horizon_px = int(horizon * H)
water = np.zeros_like(sky)
for row in range(horizon_px, H):
    depth = row - horizon_px
    sy = max(0, horizon_px - int(depth * 0.80))
    dx = int(7 * np.sin(depth * 0.11) + 3 * np.sin(depth * 0.037))
    src = sky[sy, np.clip(np.arange(W) + dx, 0, W - 1)]
    water[row] = src * 0.30
water += np.array([2, 4, 9], np.float32)
# horizontal ripple highlights
ripple = 0.16 * np.exp(-0.5 * ((v - 0.80) / 0.12) ** 2)
ripple *= 0.6 + 0.4 * np.sin(y * 0.12 + np.sin(x * 0.01) * 2.0)
sky[horizon_px:] = water[horizon_px:] + ripple[horizon_px:][..., None] * np.array([16, 32, 48], np.float32)

# foreground silhouette at the very bottom
fg = 0.90 + 0.018 * np.sin(xs * 2.2 + 0.6)
mask = y > fg[None, :] * H
sky[mask] = np.array([2, 3, 7], np.float32)

# vignette + grain
r2 = ((u - 0.5) * 1.15) ** 2 + ((v - 0.5) * 1.0) ** 2
sky *= np.clip(1.0 - 0.55 * r2, 0.42, 1.0)[..., None]
sky += rng.normal(0, 1.6, (H, W, 1)).astype(np.float32)
sky = np.clip(sky * 0.88, 0, 255).astype(np.uint8)

out = Image.fromarray(sky)
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
path = os.path.join(root, "assets", "wallpaper.jpg")
out.save(path, quality=92, optimize=True)
print("wrote", path, os.path.getsize(path))



