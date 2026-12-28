"""Render recorded terminal frames as one self-contained animated SVG.

Each terminal row is a film strip of its distinct contents, shifted in steps by
a CSS animation, so an unchanged row costs nothing however long the demo is.
"""

import base64
import io
import re
import unicodedata
from collections.abc import Iterator
from dataclasses import dataclass
from html import escape
from itertools import groupby
from pathlib import Path

import pyte
from fontTools import subset
from fontTools.ttLib import TTFont


class Theme:
    BG = "#1a1b26"
    FG = "#c0caf5"
    BAR = "#24283b"
    BORDER = "#3b4261"
    TITLE = "#a9b1d6"
    BUTTONS = ("#ff5f57", "#febc2e", "#28c840")
    ANSI = (
        "#1a1b26", "#f7768e", "#9ece6a", "#e0af68",
        "#7aa2f7", "#bb9af7", "#7dcfff", "#a9b1d6",
        "#565f89", "#f7768e", "#9ece6a", "#e0af68",
        "#7aa2f7", "#bb9af7", "#7dcfff", "#c0caf5",
    )  # fmt: skip


CELL_W, CELL_H, FONT_SIZE = 8.4, 18, 14
BASELINE = 13.2
PAD, BAR_H = 14, 34

# Edges a box-drawing character reaches from the cell centre.
BOX = {
    "─": "lr", "│": "ud", "┌": "rd", "┐": "ld", "└": "ru", "┘": "lu",
    "├": "udr", "┤": "udl", "┬": "lrd", "┴": "lru", "┼": "lrud",
}  # fmt: skip
# Filled part of the cell: x, y, width, height.
BLOCKS = {
    "█": (0, 0, 1, 1), "▀": (0, 0, 1, 0.5), "▄": (0, 0.5, 1, 0.5),
    "▌": (0, 0, 0.5, 1), "▐": (0.5, 0, 0.5, 1),
    **{c: (0, 0, (7 - i) / 8, 1) for i, c in enumerate("▉▊▋▌▍▎▏")},
}  # fmt: skip
HEART = "l-3.4 -3.6a2 2 0 0 1 3.4 -2.2a2 2 0 0 1 3.4 2.2z"
# Symbols few monospace fonts have, drawn from the cell centre: path, filled.
SYMBOLS = {
    "♥": (f"m0 3{HEART}", True),
    "♡": (f"m0 3{HEART}", False),
    "⏺": ("m-3.2 0a3.2 3.2 0 1 0 6.4 0a3.2 3.2 0 1 0 -6.4 0z", True),
}


@dataclass(frozen=True)
class Style:
    fg: str
    bg: str | None
    bold: bool
    underline: bool


type Cell = tuple[str, Style]
type Row = tuple[Cell, ...]


def _style(char: pyte.screens.Char) -> Style:
    fg = Theme.FG if char.fg == "default" else f"#{char.fg}"
    bg = None if char.bg == "default" else f"#{char.bg}"
    if char.reverse:
        fg, bg = bg or Theme.BG, fg
    return Style(fg, bg, char.bold, char.underscore)


@dataclass(frozen=True)
class Frame:
    at: float
    rows: tuple[Row, ...]

    @staticmethod
    def capture(at: float, screen: pyte.Screen) -> "Frame":
        return Frame(
            at,
            tuple(
                tuple(
                    (screen.buffer[y][x].data, _style(screen.buffer[y][x]))
                    for x in range(screen.columns)
                )
                for y in range(screen.lines)
            ),
        )


def _num(value: float) -> str:
    return f"{value:.2f}".rstrip("0").rstrip(".")


def _is_emoji(char: str) -> bool:
    return unicodedata.east_asian_width(char[0]) == "W" or "\ufe0f" in char


class Fonts:
    """Subsets of the monospace font holding only the characters in use."""

    def __init__(self, regular: Path, bold: Path) -> None:
        self.paths = {False: regular, True: bold}
        self.cmap = TTFont(regular).getBestCmap().keys()
        self.used: dict[bool, set[str]] = {False: set(), True: set()}

    def css(self) -> str:
        return "".join(
            self._face(weight, chars) for weight, chars in self.used.items() if chars
        )

    def _face(self, bold: bool, chars: set[str]) -> str:
        options = subset.Options(
            flavor="woff2", layout_features=[], hinting=False, notdef_outline=True
        )
        font = subset.load_font(str(self.paths[bold]), options)
        subsetter = subset.Subsetter(options)
        subsetter.populate(text="".join(sorted(chars)))
        subsetter.subset(font)
        out = io.BytesIO()
        subset.save_font(font, out, options)
        data = base64.b64encode(out.getvalue()).decode()
        weight = 700 if bold else 400
        return (
            f"@font-face{{font-family:demo;font-weight:{weight};"
            f"src:url(data:font/woff2;base64,{data}) format('woff2')}}"
        )


class RowRenderer:
    def __init__(self, fonts: Fonts) -> None:
        self.fonts = fonts
        self.colors: dict[str, str] = {}

    def _color(self, color: str) -> str:
        return self.colors.setdefault(color, f"c{len(self.colors)}")

    def render(self, row: Row) -> str:
        return "".join([*self._backgrounds(row), *self._shapes(row), *self._texts(row)])

    def _backgrounds(self, row: Row) -> Iterator[str]:
        x = 0
        for bg, group in groupby(row, key=lambda cell: cell[1].bg):
            width = len(list(group))
            if bg and bg != Theme.BG:
                yield self._rect(x, 0, width, 1, bg)
            x += width

    def _rect(self, x: float, y: float, w: float, h: float, color: str) -> str:
        return (
            f'<rect class="{self._color(color)}" x="{_num(x * CELL_W)}" '
            f'y="{_num(y * CELL_H)}" width="{_num(w * CELL_W)}" '
            f'height="{_num(h * CELL_H)}" shape-rendering="crispEdges"/>'
        )

    def _shapes(self, row: Row) -> Iterator[str]:
        lines: dict[str, list[str]] = {}
        x = 0
        for (char, fg), group in groupby(row, key=lambda cell: (cell[0], cell[1].fg)):
            width = len(list(group))
            if char in BLOCKS:
                bx, by, bw, bh = BLOCKS[char]
                if bw == 1:
                    yield self._rect(x, by, width, bh, fg)
                else:
                    for i in range(width):
                        yield self._rect(x + i + bx, by, bw, bh, fg)
            elif char == "─":
                path = f"M{_num(x * CELL_W)} {CELL_H / 2:g}h{_num(width * CELL_W)}"
                lines.setdefault(fg, []).append(path)
            elif char in BOX:
                for i in range(width):
                    lines.setdefault(fg, []).append(self._box(x + i, BOX[char]))
            elif char in SYMBOLS:
                path, filled = SYMBOLS[char]
                fill = f' style="fill:{fg}"' if filled else ""
                for i in range(width):
                    centre = f"M{_num((x + i + 0.5) * CELL_W)} {CELL_H / 2:g}"
                    yield f'<path class="l" stroke="{fg}"{fill} d="{centre}{path}"/>'
            x += width
        for fg, paths in lines.items():
            yield f'<path class="l" stroke="{fg}" d="{"".join(paths)}"/>'

    @staticmethod
    def _box(col: int, edges: str) -> str:
        cx, cy = _num((col + 0.5) * CELL_W), f"{CELL_H / 2:g}"
        ends = {
            "l": f"H{_num(col * CELL_W)}",
            "r": f"H{_num((col + 1) * CELL_W)}",
            "u": "V0",
            "d": f"V{CELL_H}",
        }
        return "".join(f"M{cx} {cy}{ends[edge]}" for edge in edges)

    def _texts(self, row: Row) -> Iterator[str]:
        def key(item: tuple[int, Cell]) -> tuple[str, Style]:
            char, style = item[1]
            if char == "" or char in BLOCKS or char in BOX or char in SYMBOLS:
                return "skip", style
            if _is_emoji(char) or ord(char[0]) not in self.fonts.cmap:
                return f"symbol{item[0]}", style
            return "text", Style(style.fg, None, style.bold, style.underline)

        for (kind, style), group in groupby(enumerate(row), key=key):
            cells = list(group)
            text = "".join(char for _, (char, _) in cells)
            if kind == "skip" or not text.strip():
                continue
            if kind == "text":
                for match in re.finditer(r"\S+(?: \S+)*", text):
                    yield self._text(cells[match.start()][0], match[0], style)
            else:
                if not _is_emoji(text):
                    raise ValueError(f"no glyph for {text!r}: add it to SYMBOLS")
                wide = 2
                x = _num((cells[0][0] + wide / 2) * CELL_W)
                yield (
                    f'<text class="s {self._color(style.fg)}" x="{x}" '
                    f'y="{BASELINE}">{escape(text)}</text>'
                )

    def _text(self, col: int, text: str, style: Style) -> str:
        self.fonts.used[style.bold].update(text)
        classes = self._color(style.fg) + (" b" if style.bold else "")
        classes += " u" if style.underline else ""
        return (
            f'<text class="{classes}" x="{_num(col * CELL_W)}" y="{BASELINE}" '
            f'textLength="{_num(len(text) * CELL_W)}">{escape(text, quote=False)}</text>'
        )


def render_svg(
    frames: list[Frame], total: float, fonts: Fonts, title: str, still: float
) -> str:
    """Render `frames` as a terminal window looping every `total` seconds.

    `still` is the moment shown to viewers who prefer reduced motion.
    """
    cols, rows = len(frames[0].rows[0]), len(frames[0].rows)
    screen_w, screen_h = cols * CELL_W, rows * CELL_H
    width, height = screen_w + 2 * PAD, screen_h + BAR_H + 2 * PAD
    renderer = RowRenderer(fonts)
    strips: list[str] = []
    timelines: dict[str, str] = {}

    for y in range(rows):
        variants: dict[Row, int] = {}
        steps: list[str] = []
        shown: int | None = None
        for frame in frames:
            index = variants.setdefault(frame.rows[y], len(variants))
            if index != shown:
                percent = f"{100 * frame.at / total:.3f}".rstrip("0").rstrip(".")
                offset = f"{-index * screen_w:g}px" if index else "0"
                steps.append(f"{percent}%{{transform:translateX({offset})}}")
                shown = index
        body = "".join(
            f'<g transform="translate({index * screen_w:g})">{content}</g>'
            if index
            else content
            for row, index in variants.items()
            if (content := renderer.render(row))
        )
        if not body:
            continue
        if len(steps) > 1:
            name = timelines.setdefault("".join(steps), f"t{len(timelines)}")
            body = f'<g class="{name}">{body}</g>'
        strips.append(f'<g transform="translate(0 {y * CELL_H})">{body}</g>')

    animations = "".join(
        f"@keyframes {name}{{{steps}}}.{name}{{animation:{name} {total:g}s step-end infinite}}"
        for steps, name in timelines.items()
    )
    names = ",".join(f".{name}" for name in timelines.values())
    colors = "".join(f".{n}{{fill:{c}}}" for c, n in renderer.colors.items())
    css = (
        f"{fonts.css()}"
        f"text{{font-family:demo,ui-monospace,Menlo,Consolas,monospace;"
        f"font-size:{FONT_SIZE}px;font-variant-ligatures:none}}"
        ".b{font-weight:700}.u{text-decoration:underline}"
        ".l{fill:none;stroke-width:1}"
        ".s{font-family:'Apple Color Emoji','Segoe UI Emoji','Noto Color Emoji',"
        "sans-serif;font-size:13px;text-anchor:middle}"
        f"{colors}{animations}"
        f"@media(prefers-reduced-motion:reduce){{{names}"
        f"{{animation-play-state:paused;animation-delay:-{still:g}s}}}}"
    )
    buttons = "".join(
        f'<circle cx="{20 + 20 * i}" cy="{BAR_H / 2:g}" r="6" fill="{color}"/>'
        for i, color in enumerate(Theme.BUTTONS)
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:g} {height:g}" '
        f'width="{width:g}" height="{height:g}" role="img" xml:space="preserve">'
        f"<title>{escape(title)}</title><style>{css}</style>"
        f'<rect x=".5" y=".5" width="{width - 1:g}" height="{height - 1:g}" rx="10" '
        f'fill="{Theme.BG}" stroke="{Theme.BORDER}"/>'
        f'<path d="M1 {BAR_H}V10.5A9.5 9.5 0 0 1 10.5 1H{width - 10.5:g}'
        f'A9.5 9.5 0 0 1 {width - 1:g} 10.5V{BAR_H}Z" fill="{Theme.BAR}"/>'
        f'{buttons}<text x="{width / 2:g}" y="{BAR_H / 2 + 4.5:g}" fill="{Theme.TITLE}" '
        f'style="font-family:system-ui,sans-serif;font-size:13px" '
        f'text-anchor="middle">{escape(title)}</text>'
        f'<svg x="{PAD}" y="{BAR_H + PAD}" width="{screen_w:g}" height="{screen_h}" '
        f'overflow="hidden">{"".join(strips)}</svg></svg>\n'
    )
