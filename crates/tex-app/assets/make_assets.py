"""Builds the app icon and the mascot crops from the design handoff.

Usage: python make_assets.py <handoff assets folder>
Writes tex.ico next to this script and the PNGs to ../ui/assets.
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
UI_ASSETS = HERE.parent / "ui" / "assets"


def rounded(image, size, radius_ratio=0.22):
    image = image.resize((size, size), Image.LANCZOS)
    scale = 4
    mask = Image.new("L", (size * scale, size * scale), 0)
    radius = int(size * radius_ratio * scale)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, size * scale - 1, size * scale - 1), radius=radius, fill=255
    )
    image = image.convert("RGBA")
    image.putalpha(mask.resize((size, size), Image.LANCZOS))
    return image


def square(image, y_ratio):
    width, height = image.size
    side = min(width, height)
    left = (width - side) // 2
    top = int((height - side) * y_ratio)
    return image.crop((left, top, left + side, top + side))


def crop_ratio(image, ratio_w, ratio_h, y_ratio):
    width, height = image.size
    crop_height = int(width * ratio_h / ratio_w)
    top = int((height - crop_height) * y_ratio)
    return image.crop((0, top, width, top + crop_height))


def cover(image, width, height, x_ratio, y_ratio):
    """Crops the largest width:height area at the given position, like CSS object-fit: cover."""
    source_width, source_height = image.size
    if source_width * height > source_height * width:
        crop_width, crop_height = source_height * width // height, source_height
    else:
        crop_width, crop_height = source_width, source_width * height // width
    left = int((source_width - crop_width) * x_ratio)
    top = int((source_height - crop_height) * y_ratio)
    crop = image.crop((left, top, left + crop_width, top + crop_height))
    return crop.resize((width, height), Image.LANCZOS)


def cut_out(image, near=40, far=110):
    """Makes the flat background clear, so the art sits on any color. Only what touches the border
    goes; the pixels between the background and the drawing get the color of the drawing beside
    them and a partial alpha."""
    image = image.convert("RGB")
    width, height = image.size
    pixels = image.load()
    background = pixels[0, 0]

    def distance(a, b):
        return sum((x - y) ** 2 for x, y in zip(a, b)) ** 0.5

    def around(x, y, reach):
        for ny in range(max(0, y - reach), min(height, y + reach + 1)):
            for nx in range(max(0, x - reach), min(width, x + reach + 1)):
                yield nx, ny

    clear = set()
    edge = [(x, y) for x in range(width) for y in (0, height - 1)]
    edge += [(x, y) for y in range(height) for x in (0, width - 1)]
    while edge:
        point = edge.pop()
        x, y = point
        if point in clear or not (0 <= x < width and 0 <= y < height):
            continue
        if distance(pixels[point], background) < near:
            clear.add(point)
            edge += [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
    border = {p for q in clear for p in around(*q, 2)} - clear
    result = image.convert("RGBA")
    target = result.load()
    for point in clear:
        target[point] = (*background, 0)
    for point in border:
        solid = [p for p in around(*point, 4) if p not in clear and p not in border]
        if not solid:
            continue
        drawing = min(
            (pixels[p] for p in solid),
            key=lambda c: -distance(c, background),
        )
        reach = max(distance(drawing, background), far)
        alpha = min(1.0, distance(pixels[point], background) / reach)
        if alpha < 0.9:
            target[point] = (*drawing, round(alpha * 255))
    return result


def main(source):
    source = Path(source)
    UI_ASSETS.mkdir(parents=True, exist_ok=True)

    icon = square(Image.open(source / "tex-icon.png").convert("RGB"), 0.5)
    sizes = [16, 20, 24, 32, 40, 48, 64, 256]
    frames = [rounded(icon, size) for size in sizes]
    frames[-1].save(HERE / "tex.ico", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    rounded(icon, 144).save(UI_ASSETS / "app-icon.png")
    rounded(icon, 32).save(UI_ASSETS / "tray.png")

    search = square(Image.open(source / "tex-search.png").convert("RGB"), 0.4)
    search.resize((264, 264), Image.LANCZOS).save(UI_ASSETS / "mascot-search.png")
    clipboard = square(Image.open(source / "tex-clipboard.png").convert("RGB"), 0.3)
    clipboard.resize((264, 264), Image.LANCZOS).save(UI_ASSETS / "mascot-clipboard.png")
    banner = crop_ratio(Image.open(source / "tex-full.png").convert("RGB"), 132, 150, 0.12)
    cut_out(banner.resize((264, 300), Image.LANCZOS)).save(UI_ASSETS / "mascot-banner.png")

    # Onboarding side panel: 240 x 378 logical pixels (body height), at 2x.
    full = Image.open(source / "tex-full.png").convert("RGB")
    cover(full, 480, 756, 0.5, 0.15).save(UI_ASSETS / "mascot-welcome.png")
    found = Image.open(source / "tex-search.png").convert("RGB")
    cover(found, 480, 756, 0.5, 0.35).save(UI_ASSETS / "mascot-done.png")


if __name__ == "__main__":
    main(sys.argv[1])
