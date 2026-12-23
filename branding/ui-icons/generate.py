"""Render UI glyphs and the application logo from their vector sources.

Usage: python branding/ui-icons/generate.py [path-to-chrome]
Needs Pillow and Chrome. Glyphs are white 32 px RGBA rasters (2x of the 16 px
drawing size) and are tinted by the GUI. Logo files come from rdlm-icon.svg.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
BRANDING = HERE.parent
CHROME = sys.argv[1] if len(sys.argv) > 1 else r"C:\Program Files\Google\Chrome\Application\chrome.exe"

# 16-unit filled paths, even-odd winding. A leading "~" marks a stroked glyph.
GLYPHS = {
    "all": "M2 3h2v2H2zM6 3h8v2H6zM2 7h2v2H2zM6 7h8v2H6zM2 11h2v2H2zM6 11h8v2H6z",
    "down": "M7 1h2v6h3l-4 4-4-4h3zM2 12h12v2H2z",
    "pause": "M4 3h3v10H4zM9 3h3v10H9z",
    "play": "M4 2.5v11l9-5.5z",
    "clock": "M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1zM7.2 4h1.6v3.7l2.6 1.5-.8 1.4-3.4-2z",
    "check": "M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1zM7 11.3 3.7 8l1.2-1.2L7 8.9l4.1-4.1L12.3 6z",
    "warn": "M8 1.5 15 14H1zM7.2 6v4h1.6V6zM7.2 11v1.6h1.6V11z",
    "torrent": "M2 2h4v6a2 2 0 0 0 4 0V2h4v6A6 6 0 0 1 2 8zM2 4.5h4v1H2zM10 4.5h4v1h-4z",
    "retry": "M8 3a5.5 5.5 0 1 0 5.5 5.5h-2A3.5 3.5 0 1 1 8 5v2l3.5-3L8 1z",
    "open": "M2 3h5v1.5H3.5v8h8V9H13v5H2zM9 2h5v5h-1.5V4.6L8 9.1 6.9 8l4.5-4.5H9z",
    "find": "M7 1a6 6 0 1 0 3.5 10.9l2.8 2.8 1.4-1.4-2.8-2.8A6 6 0 0 0 7 1zM7 3a4 4 0 1 1 0 8 4 4 0 0 1 0-8z",
    "sort": "M4 2h1.6v8.5H8L4.8 14 1.6 10.5H4zM9 3h6v1.6H9zM10 6.5h4v1.6h-4zM11 10h2v1.6h-2z",
    "plus": "M7 2h2v5h5v2H9v5H7V9H2V7h5z",
    "close": "M3.5 2 8 6.5 12.5 2 14 3.5 9.5 8l4.5 4.5-1.5 1.5L8 9.5 3.5 14 2 12.5 6.5 8 2 3.5z",
    "folder": "M1 3h5l1.5 2H15v8.5H1z",
    "trash": "M6 1h4v1.5h4V4H2V2.5h4zM3 5.5h10L12.2 15H3.8z",
    "copy": "M2 1h8v2H4v8H2zM5 4h9v11H5z",
    "browser": "~M1.8 8a6.2 6.2 0 1 0 12.4 0a6.2 6.2 0 1 0-12.4 0M5.2 8a2.8 6.2 0 1 0 5.6 0a2.8 6.2 0 1 0-5.6 0M2 8h12",
    "settings": "M1 4h7.2a2 2 0 0 1 3.6 0H15v1.5h-3.2a2 2 0 0 1-3.6 0H1zM1 10.5h3.2a2 2 0 0 1 3.6 0H15V12H7.8a2 2 0 0 1-3.6 0H1z",
    "moon": "M13.5 10A6 6 0 0 1 6 2.5 6 6 0 1 0 13.5 10z",
    "sun": "M8 5a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM7.2 1h1.6v2.5H7.2zM7.2 12.5h1.6V15H7.2zM1 7.2h2.5v1.6H1zM12.5 7.2H15v1.6h-2.5zM3.6 2.5l1.7 1.7-1.1 1.1-1.7-1.7zM11.8 10.7l1.7 1.7-1.1 1.1-1.7-1.7zM12.4 2.5l1.1 1.1-1.7 1.7-1.1-1.1zM4.2 10.7l1.1 1.1-1.7 1.7-1.1-1.1z",
    "archive": "M1.5 2h13v3.5h-13zM2.5 6.5h11V14h-11zM6 8v1.5h4V8z",
    "video": "M1.5 3h13v10h-13zM6.5 5.5v5l4-2.5z",
    "audio": "M6 2.5 14 1v9.5a2.3 2.3 0 1 1-1.6-2.2V4.3L7.6 5.2v7.3A2.3 2.3 0 1 1 6 10.3z",
    "disc": "M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1zM8 5.8a2.2 2.2 0 1 1 0 4.4 2.2 2.2 0 0 1 0-4.4z",
    "document": "M3 1h6l4 4v10H3zM5 8v1.5h6V8zM5 11v1.5h6V11z",
    "image": "M1.5 2.5h13v11h-13zM3.2 11.8h9.6L9.5 7l-2.3 3-1.5-1.7zM5 4.3a1.3 1.3 0 1 0 0 2.6 1.3 1.3 0 0 0 0-2.6z",
    "program": "M1.5 2.5h13v11h-13zM3 6v6h10V6z",
    "file": "M3 1h6l4 4v10H3z",
}


def render(svg: str, width: int, height: int) -> Image.Image:
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, "page.html"), Path(folder, "shot.png")
        page.write_text(f"<!doctype html><style>body{{margin:0}}svg{{display:block}}</style>{svg}", "utf-8")
        subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
                        "--default-background-color=00000000", f"--user-data-dir={folder}/profile",
                        f"--window-size={width},{height}", f"--screenshot={shot}", page.as_uri()],
                       check=True, capture_output=True, timeout=60)
        with Image.open(shot) as image:
            return image.convert("RGBA").crop((0, 0, width, height))


def glyphs() -> None:
    # Render at 8x and shrink, which keeps small curves smooth.
    cell, columns = 256, 6
    rows = -(-len(GLYPHS) // columns)
    body = "".join(
        f'<svg x="{i % columns * cell}" y="{i // columns * cell}" width="{cell}" height="{cell}" viewBox="0 0 16 16">'
        + (f'<path fill="none" stroke="#fff" stroke-width="1.5" d="{path[1:]}"/>' if path[0] == "~"
           else f'<path fill="#fff" fill-rule="evenodd" d="{path}"/>') + "</svg>"
        for i, path in enumerate(GLYPHS.values()))
    width, height = columns * cell, rows * cell
    sheet = render(f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">{body}</svg>', width, height)
    for i, name in enumerate(GLYPHS):
        x, y = i % columns * cell, i // columns * cell
        alpha = sheet.crop((x, y, x + cell, y + cell)).getchannel("A").resize((32, 32), Image.Resampling.BOX)
        glyph = Image.new("RGBA", (32, 32), "white")
        glyph.putalpha(alpha)
        (HERE / f"{name}-32.rgba").write_bytes(glyph.tobytes())


def logo() -> None:
    svg = (BRANDING / "rdlm-icon.svg").read_text("utf-8").replace("<svg ", '<svg width="1024" height="1024" ', 1)
    large = render(svg, 1024, 1024)
    sized = {size: large.resize((size, size), Image.Resampling.BOX if size == 256 else Image.Resampling.LANCZOS)
             for size in (16, 24, 32, 48, 64, 128, 256)}
    sized[256].save(BRANDING / "rdlm-icon.png")
    (BRANDING / "rdlm-icon-64.rgba").write_bytes(sized[64].tobytes())
    sized[256].save(BRANDING / "rdlm.ico", sizes=[(size, size) for size in sized],
                    append_images=[image for size, image in sized.items() if size != 256])
    for size in (16, 32, 48, 128):
        sized[size].save(BRANDING.parent / f"browser-extension/icons/icon-{size}.png")


glyphs()
logo()
