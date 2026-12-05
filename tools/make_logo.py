from PIL import Image, ImageDraw, ImageFilter
import os

S = 2048  # supersampled canvas
FINAL = 512
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "assets")
os.makedirs(OUT, exist_ok=True)


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def linear_gradient(size, stops, horizontal=False):
    """stops: [(t, (r,g,b)), ...] sorted by t."""
    w, h = size
    img = Image.new("RGB", size)
    pix = img.load()
    n = w if horizontal else h
    for i in range(n):
        t = i / max(1, n - 1)
        c = stops[0][1]
        for j in range(len(stops) - 1):
            t0, c0 = stops[j]
            t1, c1 = stops[j + 1]
            if t0 <= t <= t1:
                u = (t - t0) / max(1e-6, t1 - t0)
                c = lerp(c0, c1, u)
                break
        else:
            c = stops[-1][1]
        if horizontal:
            for y in range(h):
                pix[i, y] = c
        else:
            for x in range(w):
                pix[x, i] = c
    return img


# --- background rounded square ---
bg = linear_gradient(
    (S, S),
    [(0.0, (30, 30, 46)), (0.55, (17, 17, 27)), (1.0, (8, 8, 13))],
)
mask = Image.new("L", (S, S), 0)
d = ImageDraw.Draw(mask)
d.rounded_rectangle([56, 56, S - 56, S - 56], radius=360, fill=255)
icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
icon.paste(bg, (0, 0), mask)

d = ImageDraw.Draw(icon)

# subtle top highlight
d.rounded_rectangle(
    [56, 56, S - 56, S - 56],
    radius=360,
    outline=(70, 78, 100, 120),
    width=10,
)

# --- prompt chevron mask ---
chev = [(620, 600), (1075, 1024), (620, 1448)]
prompt_mask = Image.new("L", (S, S), 0)
pd = ImageDraw.Draw(prompt_mask)
pd.line(chev, fill=255, width=190, joint="curve")
for p in chev:
    pd.ellipse([p[0] - 95, p[1] - 95, p[0] + 95, p[1] + 95], fill=255)
# underscore
d_bar = [1160, 1370, 1580, 1370]
pd.line(d_bar, fill=255, width=190)
for x in (1160, 1580):
    pd.ellipse([x - 95, 1370 - 95, x + 95, 1370 + 95], fill=255)

# gradient for prompt
pgrad = linear_gradient(
    (S, S),
    [(0.0, (166, 227, 161)), (0.55, (137, 180, 250)), (1.0, (203, 166, 247))],
    horizontal=True,
)
prompt = Image.new("RGBA", (S, S), (0, 0, 0, 0))
prompt.paste(pgrad, (0, 0), prompt_mask)

# glow
glow_mask = prompt_mask.filter(ImageFilter.GaussianBlur(70))
glow_color = Image.new("RGBA", (S, S), (137, 180, 250, 0))
glow_alpha = glow_mask.point(lambda v: int(v * 0.55))
glow_color.putalpha(glow_alpha)
icon.alpha_composite(glow_color)
icon.alpha_composite(prompt)

# --- lumen spark (top-right) ---
star = [(1510, 380), (1556, 486), (1662, 532), (1556, 578), (1510, 684), (1464, 578), (1358, 532), (1464, 486)]
star_mask = Image.new("L", (S, S), 0)
sd = ImageDraw.Draw(star_mask)
sd.polygon(star, fill=255)
spark_glow = star_mask.filter(ImageFilter.GaussianBlur(55))
spark_color = Image.new("RGBA", (S, S), (249, 226, 175, 0))
spark_color.putalpha(spark_glow.point(lambda v: int(v * 0.8)))
icon.alpha_composite(spark_color)
spark = Image.new("RGBA", (S, S), (0, 0, 0, 0))
spark.paste(Image.new("RGBA", (S, S), (249, 226, 175, 255)), (0, 0), star_mask)
icon.alpha_composite(spark)

# downscale
icon = icon.resize((FINAL, FINAL), Image.LANCZOS)
icon.save(os.path.join(OUT, "logo.png"))

ico_sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
icon.save(os.path.join(OUT, "logo.ico"), sizes=ico_sizes)

# monochrome-ish small mark for README dark backgrounds is the same PNG
print("wrote", os.path.join(OUT, "logo.png"), os.path.join(OUT, "logo.ico"))

