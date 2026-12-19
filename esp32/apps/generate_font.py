"""Convert a local TTF/OTF font to an ESP32-OS HATIFNT2 bitmap font."""

import argparse
import struct
from pathlib import Path

from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont


def generate(source: Path, target: Path, size: int) -> None:
    font = ImageFont.truetype(str(source), size)
    with TTFont(source) as ttf:
        available = ttf.getBestCmap()
    wanted = set(range(0x20, 0x250)) | set(range(0x400, 0x530)) | set(range(0x2000, 0x2070)) | {0x20AC}
    codes = sorted(wanted & available.keys())
    if not all(code in codes for code in (32, 63, 65, 97)):
        raise ValueError("font must contain space, ?, A, and a")
    ascent, descent = font.getmetrics()
    records = bytearray()
    bitmaps = bytearray()
    for code in codes:
        character = chr(code)
        left, top, right, bottom = font.getbbox(character, anchor="ls")
        width, height = right - left, bottom - top
        advance = round(font.getlength(character))
        if not (0 <= width <= 255 and 0 <= height <= 255 and 0 <= advance <= 65535):
            raise ValueError(f"invalid glyph metrics for U+{code:04X}")
        image = Image.new("L", (width, height))
        if width and height:
            ImageDraw.Draw(image).text((-left, -top), character, font=font, fill=255, anchor="ls")
        pixels = image.tobytes()
        for i in range(0, len(pixels), 2):
            hi = (pixels[i] * 15 + 127) // 255
            lo = (pixels[i + 1] * 15 + 127) // 255 if i + 1 < len(pixels) else 0
            bitmaps.append(hi << 4 | lo)
        offset = len(bitmaps) - (len(pixels) + 1) // 2
        records.extend(struct.pack("<IIHBBhhI", code, offset, advance, width, height, left, ascent + top, 0))
    data = struct.pack("<8sHHI", b"HATIFNT2", size, ascent + descent, len(codes)) + records + bitmaps
    if len(data) > 1024 * 1024 or ascent + descent > 256:
        raise ValueError("font exceeds ESP32-OS limits")
    target.write_bytes(data)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--size", type=int, required=True, choices=range(1, 257))
    args = parser.parse_args()
    generate(args.source, args.output, args.size)


if __name__ == "__main__":
    main()
