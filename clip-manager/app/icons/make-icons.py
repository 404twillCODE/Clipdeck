"""Draw every Clipdeck icon from one design: two angled corners around a play mark.

Run `python make-icons.py` after changing the design. Needs Pillow and Microsoft Edge.
`--mac` draws only the Mac icons (icon.icns and icon.png) with Edge or Google Chrome,
leaving the Windows files as they are. Without `--mac` they are drawn along with the rest.
"""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
SITE = HERE.parents[2] / "website" / "assets"
INK = "#0B0C0F"
ORANGE, PURPLE, WHITE = "#FF5A1F", "#7C3AED", "#F4F5F7"
# The tile, with its top right and bottom left corners cut.
TILE = "M0 0H82L100 18V100H18L0 82Z"


def mark(stroke):
    return f"""<path d="M14 52V14H52" fill="none" stroke="{ORANGE}" stroke-width="{stroke}"/>
  <path d="M86 48V86H48" fill="none" stroke="{PURPLE}" stroke-width="{stroke}"/>
  <path d="M36 30L72 50L36 70Z" fill="{WHITE}"/>"""


def svg(stroke, zoom):
    # `zoom` fills more of the tile, for sizes where every pixel counts.
    place = f"translate(50 50) scale({zoom}) translate(-50 -50)"
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
  <path d="{TILE}" fill="{INK}"/>
  <g transform="{place}">
  {mark(stroke)}
  </g>
</svg>
"""


FULL = svg(10, 0.82)
SMALL = svg(12, 0.92)


def edge():
    for base in ("ProgramFiles(x86)", "ProgramFiles"):
        path = Path(os.environ.get(base, "")) / "Microsoft/Edge/Application/msedge.exe"
        if path.is_file():
            return path
    for path in (
        Path("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
    ):
        if path.is_file():
            return path
    raise SystemExit("Microsoft Edge was not found")


def render(source, work, name):
    page, shot = work / f"{name}.html", work / f"{name}.png"
    page.write_text(
        "<style>html,body{margin:0;background:transparent}svg{display:block;width:1024px;height:1024px}</style>"
        + source,
        encoding="utf-8",
    )
    subprocess.run(
        [
            str(edge()),
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            f"--user-data-dir={work / 'profile'}",
            "--default-background-color=00000000",
            "--window-size=1024,1024",
            f"--screenshot={shot}",
            page.as_uri(),
        ],
        check=True,
        capture_output=True,
        timeout=90,
    )
    with Image.open(shot) as image:
        return image.convert("RGBA")


def shrink(image, size):
    return image.resize((size, size), Image.LANCZOS)


def mac():
    """The Dock icon: the same tile on Apple's icon grid, 824 of 1024 pixels with room around it."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        work = Path(folder)
        full = render(FULL, work, "full")
        small = render(SMALL, work, "small")
        canvas = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
        canvas.alpha_composite(shrink(full, 824), (100, 100))
        compact = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
        compact.alpha_composite(shrink(small, 896), (64, 64))
        canvas.resize((512, 512), Image.LANCZOS).save(HERE / "icon.png")
        if sys.platform != "darwin":
            # No `iconutil` here: Pillow writes the same file.
            sizes = [compact.resize((n, n), Image.LANCZOS) for n in (16, 32)]
            sizes += [canvas.resize((n, n), Image.LANCZOS) for n in (64, 128, 256, 512)]
            canvas.save(HERE / "icon.icns", append_images=sizes)
            return
        iconset = work / "icon.iconset"
        iconset.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                pixels = size * scale
                art = compact if pixels <= 32 else canvas
                suffix = "" if scale == 1 else "@2x"
                art.resize((pixels, pixels), Image.LANCZOS).save(iconset / f"icon_{size}x{size}{suffix}.png")
        subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(HERE / "icon.icns")], check=True)


def main():
    if "--mac" in sys.argv:
        mac()
        return
    mac()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        work = Path(folder)
        full = render(FULL, work, "full")
        small = render(SMALL, work, "small")

    (HERE / "logo.svg").write_text(FULL, encoding="utf-8", newline="\n")
    (SITE / "logo.svg").write_text(FULL, encoding="utf-8", newline="\n")

    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [shrink(small if s <= 48 else full, s) for s in sizes]
    frames[-1].save(
        HERE / "icon.ico",
        sizes=[(s, s) for s in sizes],
        append_images=frames[:-1],
    )

    shrink(small, 32).save(HERE / "drag.png")

    # The tile carries its own background, so light and dark taskbars share it.
    for state, dot in (("ready", None), ("paused", "#F2B441"), ("error", "#FF3B4E")):
        art = small.copy()
        if dot:
            draw = ImageDraw.Draw(art)
            draw.ellipse((560, 560, 1016, 1016), fill=INK)
            draw.ellipse((620, 620, 956, 956), fill=dot)
        for theme in ("dark", "light"):
            shrink(art, 32).save(HERE / f"tray-{theme}-{state}.png")

    # Installer artwork.
    for name, size, side, place in (
        ("header.bmp", (150, 57), 49, (97, 4)),
        ("sidebar.bmp", (164, 314), 128, (18, 93)),
    ):
        page = Image.new("RGBA", size, INK)
        art = shrink(full, side)
        page.alpha_composite(art, place)
        page.convert("RGB").save(HERE / name)


if __name__ == "__main__":
    main()
