# Regenerates the image fixtures of tests/image.rs: three photo-like JPEGs
# (smooth gradients, soft shapes, edges and fine texture, as a camera gives,
# saved at quality 90 with 4:2:0 chroma as sites usually serve them) and one
# RGBA PNG with transparency. Deterministic (seeded); needs Pillow and numpy.
# Usage: python3 tests/fixtures/images/gen.py
import os
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

here = os.path.dirname(os.path.abspath(__file__))


def grain(rng, w, h, amount, blur):
    """Film-like grain: noise softened so it reads as texture, not static."""
    n = rng.normal(0, 1, (h, w)).astype(np.float32)
    img = Image.fromarray(np.clip(n * 40 + 128, 0, 255).astype(np.uint8), "L")
    img = img.filter(ImageFilter.GaussianBlur(blur))
    return (np.asarray(img, np.float32) - 128) * amount / 40


def finish(rgb, rng, amount=6, blur=0.8):
    a = np.asarray(rgb, np.float32)
    h, w = a.shape[:2]
    g = grain(rng, w, h, amount, blur)
    a = a + g[:, :, None]
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGB")


def landscape(rng):
    w, h = 1600, 1067
    y = np.linspace(0, 1, h)[:, None]
    x = np.linspace(0, 1, w)[None, :]
    sky = np.stack([90 + 120 * y + 0 * x, 140 + 80 * y + 0 * x, 220 - 40 * y + 0 * x], -1)
    img = Image.fromarray(np.clip(sky, 0, 255).astype(np.uint8), "RGB")
    d = ImageDraw.Draw(img)
    d.ellipse((1150, 120, 1310, 280), fill=(255, 236, 190))
    for i, (base, col) in enumerate([(560, (70, 110, 80)), (680, (50, 95, 55)), (820, (35, 75, 40))]):
        xs = np.arange(0, w + 20, 20)
        ys = base + 60 * np.sin(xs / (180 + 60 * i) + i) + 25 * np.sin(xs / 47 + 2 * i)
        d.polygon([(0, h)] + list(zip(xs.tolist(), ys.tolist())) + [(w, h)], fill=col)
    for _ in range(140):
        cx, cy = rng.integers(0, w), rng.integers(760, h)
        r = int(rng.integers(8, 30))
        c = tuple(int(v) for v in rng.integers([20, 50, 20], [60, 110, 50]))
        d.ellipse((cx - r, cy - 2 * r, cx + r, cy + r), fill=c)
    img = img.filter(ImageFilter.GaussianBlur(1.2))
    return finish(img, rng, 5, 0.7)


def city(rng):
    w, h = 1200, 1600
    y = np.linspace(0, 1, h)[:, None]
    x = np.linspace(0, 1, w)[None, :]
    sky = np.stack([250 - 90 * y + 0 * x, 170 - 60 * y + 0 * x, 120 + 40 * y + 0 * x], -1)
    img = Image.fromarray(np.clip(sky, 0, 255).astype(np.uint8), "RGB")
    d = ImageDraw.Draw(img)
    x0 = 0
    while x0 < w:
        bw = int(rng.integers(90, 220))
        top = int(rng.integers(300, 1100))
        shade = int(rng.integers(40, 110))
        d.rectangle((x0, top, x0 + bw, h), fill=(shade, shade + 5, shade + 15))
        for wy in range(top + 20, h - 20, 38):
            for wx in range(x0 + 12, x0 + bw - 20, 28):
                if rng.random() < 0.45:
                    lit = int(rng.integers(170, 250))
                    d.rectangle((wx, wy, wx + 14, wy + 20), fill=(lit, lit - 30, 120))
        x0 += bw + int(rng.integers(0, 12))
    img = img.filter(ImageFilter.GaussianBlur(0.9))
    return finish(img, rng, 5, 0.7)


def macro(rng):
    w, h = 1280, 960
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    a = np.zeros((h, w, 3), np.float32) + [30, 60, 40]
    for _ in range(24):
        cx, cy = rng.uniform(0, w), rng.uniform(0, h)
        s = rng.uniform(60, 260)
        col = rng.uniform([40, 40, 20], [255, 220, 160])
        blob = np.exp(-((xx - cx) ** 2 + (yy - cy) ** 2) / (2 * s * s))
        a = a * (1 - blob[:, :, None] * 0.8) + col * blob[:, :, None] * 0.8
    # A sharp-edged petal ring in focus.
    img = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGB")
    d = ImageDraw.Draw(img)
    for k in range(12):
        t = k * np.pi / 6
        px, py = 640 + 170 * np.cos(t), 480 + 170 * np.sin(t)
        d.ellipse((px - 70, py - 40, px + 70, py + 40), fill=(235, 90 + 8 * k, 140))
    d.ellipse((580, 420, 700, 540), fill=(250, 210, 60))
    img = img.filter(ImageFilter.GaussianBlur(1.0))
    return finish(img, rng, 7, 0.9)


def logo(rng):
    w, h = 640, 320
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((20, 40, 300, 280), radius=60, fill=(30, 120, 200, 255))
    d.ellipse((260, 60, 480, 280), fill=(240, 160, 30, 200))
    d.polygon([(470, 280), (620, 280), (545, 60)], fill=(60, 180, 90, 255))
    shadow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).ellipse((40, 270, 600, 310), fill=(0, 0, 0, 90))
    shadow = shadow.filter(ImageFilter.GaussianBlur(8))
    return Image.alpha_composite(shadow, img)


rng = np.random.default_rng(924)
for name, make in [("landscape", landscape), ("city", city), ("macro", macro)]:
    make(rng).save(os.path.join(here, f"{name}.jpg"), quality=90, subsampling=2, optimize=True)
logo(rng).save(os.path.join(here, "logo.png"), optimize=True)
