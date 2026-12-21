#!/usr/bin/env python3
"""Generate the placeholder 9AIHub app icon (rounded violet square with a "9").

Writes src-tauri/icons/app-icon.png (1024x1024) and src-tauri/icons/tray.png (64x64, template-friendly).
Then run `pnpm tauri icon src-tauri/icons/app-icon.png` to produce every platform size
(this is what `pnpm icons` does).
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

FONT_CANDIDATES = [
    "/usr/share/fonts/opentype/inter/Inter-Bold.otf",
    "/usr/share/fonts/truetype/inter/Inter-Bold.ttf",
    "/System/Library/Fonts/SFNS.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "C:/Windows/Fonts/segoeuib.ttf",
]


def font(size: int):
    for p in FONT_CANDIDATES:
        if Path(p).exists():
            return ImageFont.truetype(p, size)
    return ImageFont.load_default(size=size)


def gradient(size: int, top=(157, 143, 248), bottom=(91, 69, 224)) -> Image.Image:
    g = Image.new("RGB", (size, size))
    px = g.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * (size - 1))
            px[x, y] = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
    return g


def app_icon(size: int = 1024) -> Image.Image:
    ss = 2  # supersample for smooth edges
    S = size * ss
    pad = int(S * 0.06)  # macOS-style safe area
    radius = int((S - 2 * pad) * 0.225)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([pad, pad, S - pad, S - pad], radius=radius, fill=255)
    bg = gradient(S // 4).resize((S, S), Image.BICUBIC)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    img.paste(bg, (0, 0), mask)
    d = ImageDraw.Draw(img)
    # subtle inner highlight
    d.rounded_rectangle([pad, pad, S - pad, S - pad], radius=radius, outline=(255, 255, 255, 46), width=max(2, S // 256))
    f = font(int(S * 0.62))
    d.text((S / 2, S / 2 + S * 0.01), "9", font=f, fill=(255, 255, 255, 255), anchor="mm")
    return img.resize((size, size), Image.LANCZOS)


def tray_icon(size: int = 64) -> Image.Image:
    ss = 4
    S = size * ss
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([S * 0.06, S * 0.06, S * 0.94, S * 0.94], radius=int(S * 0.22), fill=(124, 108, 242, 255))
    d.text((S / 2, S / 2 + S * 0.01), "9", font=font(int(S * 0.7)), fill=(255, 255, 255, 255), anchor="mm")
    return img.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    app_icon().save(OUT / "app-icon.png")
    tray_icon().save(OUT / "tray.png")
    print(f"wrote {OUT / 'app-icon.png'} and {OUT / 'tray.png'}")
