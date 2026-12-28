# /// script
# requires-python = ">=3.12"
# dependencies = ["pyte==0.8.2", "fonttools[woff]==4.60.1"]
# ///
"""Record the README demos as animated SVG terminal windows.

Drives the real binary in a PTY with a throwaway HOME, so the player's own
profile is never read or changed. See CONTRIBUTING.md for usage.
"""

import argparse
import fcntl
import os
import pty
import re
import select
import signal
import struct
import tempfile
import termios
import time
import tomllib
from collections.abc import Callable
from concurrent.futures import ProcessPoolExecutor, as_completed
from dataclasses import dataclass
from pathlib import Path

import pyte
import pyte.graphics

from svg import Fonts, Frame, Theme, render_svg

ROOT = Path(__file__).resolve().parents[2]
COLS = 116
FPS = 20

pyte.graphics.FG_BG_256[:16] = [c.lstrip("#") for c in Theme.ANSI]

# Kitty keyboard protocol sequences, which pyte would misread as cursor moves.
KITTY = re.compile(rb"\x1b\[[<>=?][0-9;]*u")
NAMED_KEYS = {
    "Escape": b"\x1b",
    "Enter": b"\r",
    "Tab": b"\t",
    "Delete": b"\x1b[3~",
    "Backspace": b"\x7f",
    "F1": b"\x1bOP",
}


@dataclass(frozen=True)
class Scenario:
    name: str
    description: str
    commands: tuple[str, ...]


def load_scenarios() -> list[Scenario]:
    return [
        Scenario(
            s["name"],
            " ".join(s["description"].split()),
            tuple(s["solution"]["commands"]),
        )
        for path in sorted((ROOT / "scenarios/en").glob("*/*.toml"))
        for s in tomllib.loads(path.read_text())["scenarios"]
    ]


def command_keys(command: str) -> list[bytes]:
    """Translate one scenario solution command to the bytes a terminal sends."""
    if command in NAMED_KEYS:
        return [NAMED_KEYS[command]]
    if command.startswith("Ctrl-") and len(command) == 6:
        return [bytes([ord(command[5]) & 0x1F])]
    if command.startswith("Alt-"):
        first, *rest = command_keys(command[4:])
        return [b"\x1b" + first, *rest]
    is_prompt = command[0] == ":" and len(command) > 1 or command[1:2] == " "
    if is_prompt:
        text = command if command[0] == ":" else command[0] + command[2:]
        return [c.encode() for c in text] + [b"\r"]
    return [c.encode() for c in command]


class Trainer:
    """The trainer running in a PTY, with an optional frame recording."""

    def __init__(self, binary: Path, home: str, rows: int) -> None:
        self.screen = pyte.Screen(COLS, rows)
        self.stream = pyte.ByteStream(self.screen)
        self.frames: list[Frame] = []
        self.started: float | None = None
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            log = os.open(os.path.join(home, "stderr.log"), os.O_CREAT | os.O_WRONLY)
            os.dup2(log, 2)
            env = {"HOME": home, "TERM": "xterm-256color", "COLORTERM": "truecolor"}
            time.sleep(0.2)
            os.execve(binary, [str(binary)], env)
        size = struct.pack("HHHH", rows, COLS, 0, 0)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, size)
        # Answers the terminal queries the trainer sends at startup.
        self.screen.write_process_input = lambda data: os.write(self.fd, data.encode())

    def record(self) -> None:
        self.frames = []
        self.started = time.monotonic()
        self._snapshot()

    def elapsed(self) -> float:
        if self.started is None:
            raise RuntimeError("not recording")
        return round((time.monotonic() - self.started) * FPS) / FPS

    def _snapshot(self) -> None:
        if self.started is None:
            return
        at = self.elapsed()
        frame = Frame.capture(at, self.screen)
        if self.frames and self.frames[-1].at == at:
            self.frames.pop()
        if not self.frames or self.frames[-1].rows != frame.rows:
            self.frames.append(frame)

    def wait(self, seconds: float) -> None:
        deadline = time.monotonic() + seconds
        dirty = False
        while (left := deadline - time.monotonic()) > 0:
            ready, _, _ = select.select([self.fd], [], [], min(left, 0.015))
            if ready:
                data = os.read(self.fd, 65536)
                self.stream.feed(KITTY.sub(b"", data))
                dirty = True
            elif dirty:
                self._snapshot()
                dirty = False
        self._snapshot()

    def lines(self) -> list[str]:
        buffer = self.screen.buffer
        return [
            "".join(buffer[y][x].data for x in range(COLS))
            for y in range(self.screen.lines)
        ]

    def text(self) -> str:
        return "\n".join(self.lines())

    def wait_for(self, needle: str, timeout: float = 10) -> None:
        deadline = time.monotonic() + timeout
        while needle not in self.text():
            if time.monotonic() > deadline:
                raise TimeoutError(f"no {needle!r} on screen:\n{self.text()}")
            self.wait(0.05)

    def keys(self, *commands: str, pause: float = 0.6) -> None:
        for command in commands:
            for key in command_keys(command):
                os.write(self.fd, key)
                self.wait(min(pause, 0.16))
            self.wait(max(pause - 0.16, 0))

    def close(self) -> None:
        # Closed first: an exiting process blocks until its PTY output is read.
        os.kill(self.pid, signal.SIGTERM)
        os.close(self.fd)
        os.waitpid(self.pid, 0)


class Player:
    """Finds and solves scenarios the way a player would, by reading the screen."""

    def __init__(self, app: Trainer, scenarios: list[Scenario]) -> None:
        self.app = app
        self.scenarios = scenarios
        self.numbers: dict[str, int] = {}

    def index_list(self) -> None:
        """Read the number of every scenario by paging through the list."""
        row = re.compile(r"│[> ] *(\d+)\. (?:\S+ +)?(.+?) *(?:✅)? *[│█]")
        last = len(self.scenarios)
        for target in [*range(1, last, 5), last]:
            self.app.keys(*str(target), "G", pause=0.02)
            for line in self.app.lines():
                if found := row.search(line):
                    self.numbers[found[2].strip()] = int(found[1])
        self.app.keys("g", "g", pause=0.05)

    def open_scenario(self, name: str, pause: float = 0.3) -> None:
        self.app.keys(*str(self.numbers[name]), "G", pause=pause)
        self.app.wait(3 * pause)
        self.app.keys("Enter", pause=pause)
        self.app.wait_for("Current State")

    def solve(self, name: str, pause: float = 0.6) -> None:
        scenario = next(s for s in self.scenarios if s.name == name)
        self.app.keys(*scenario.commands, pause=pause)
        self.app.wait_for("Performance")

    def arcade_task(self) -> Scenario | None:
        """The scenario now playing, matched by its description on screen."""
        lines = self.app.lines()
        top = next((y for y, line in enumerate(lines) if "TASK: " in line), None)
        if top is None or "SUCCESS" in self.app.text():
            return None
        body = []
        for line in lines[top:]:
            if "└" in line:
                break
            body.append(line.strip().strip("│").strip())
        shown = " ".join(" ".join(body).split()).removeprefix("TASK: ")
        return next(
            (s for s in self.scenarios if s.description.startswith(shown)), None
        )


def demo_training(app: Trainer, player: Player) -> None:
    app.keys("Enter")
    player.index_list()
    app.keys("m")
    app.record()
    app.wait(1.5)
    app.keys("Enter", pause=1.4)
    app.keys("j", "j", "j", pause=0.35)
    player.open_scenario("Delete current line")
    app.wait(1.8)
    player.solve("Delete current line", pause=1.0)
    app.wait(3)
    app.keys("l", pause=0.8)
    player.open_scenario("Align selections in columns")
    app.wait(1.8)
    player.solve("Align selections in columns", pause=1.0)
    app.wait(3.5)


def demo_scenarios(app: Trainer, player: Player) -> None:
    app.record()
    app.wait(0.2)
    app.keys("Enter", pause=1.5)
    app.keys("f", pause=1.2)
    app.keys("a", pause=0.8)
    app.keys(*"jjjj", pause=0.25)
    app.keys("Enter", pause=0.6)
    app.keys(*"jjj", pause=0.25)
    app.keys("Enter", pause=1.2)
    app.keys("Escape", pause=1.2)
    app.keys("j", "j", pause=0.4)
    app.keys("Enter", pause=1.8)
    player.solve("Copy cursor to next line")
    app.wait(3)


ARCADE_ROUNDS = 5


def demo_arcade(app: Trainer, player: Player) -> None:
    app.keys("j", pause=0.3)
    app.record()
    app.wait(1.0)
    app.keys("Enter", pause=1.2)
    app.keys("Enter")
    previous = None
    for _ in range(ARCADE_ROUNDS):
        deadline = time.monotonic() + 10
        while (task := player.arcade_task()) in (None, previous):
            if time.monotonic() > deadline:
                raise TimeoutError(app.text())
            app.wait(0.05)
        app.wait(1.0)
        app.keys(*task.commands, pause=0.45)
        previous = task
    app.wait(1.0)


WARM_UP = 14


def demo_progress(app: Trainer, player: Player) -> None:
    app.keys("Enter")
    player.index_list()
    step = len(player.numbers) // WARM_UP
    for name in list(player.numbers)[::step][:WARM_UP]:
        player.open_scenario(name, pause=0.03)
        player.solve(name, pause=0.05)
        app.keys("l", pause=0.1)
    app.keys("m")
    app.wait(4)
    app.record()
    app.wait(1.2)
    app.keys("p", pause=3.5)
    app.keys("s", pause=4)
    app.keys("a", pause=3.5)


@dataclass(frozen=True)
class Demo:
    run: Callable[[Trainer, Player], None]
    title: str
    still: float
    rows: int = 30


DEMOS = {
    "training": Demo(demo_training, "helix-trainer: training", 10),
    "scenarios": Demo(demo_scenarios, "helix-trainer: scenario list", 3),
    "arcade": Demo(demo_arcade, "helix-trainer: arcade", 7),
    "progress": Demo(demo_progress, "helix-trainer: progress", 6, rows=40),
}


def record(name: str, binary: Path, regular: Path, bold: Path) -> str:
    demo = DEMOS[name]
    with tempfile.TemporaryDirectory() as home:
        app = Trainer(binary, home, demo.rows)
        try:
            app.wait_for("Select Mode")
            app.wait(1)
            demo.run(app, Player(app, load_scenarios()))
            duration = app.elapsed()
        finally:
            app.close()
    svg = render_svg(app.frames, duration, Fonts(regular, bold), demo.title, demo.still)
    path = ROOT / f"assets/{name}.svg"
    path.write_text(svg)
    return f"{path.relative_to(ROOT)}: {duration:.1f} s, {len(svg) // 1024} KiB"


def main() -> None:
    fonts = Path.home() / "Library/Fonts"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("demos", nargs="*", metavar="demo", help=", ".join(DEMOS))
    parser.add_argument(
        "--binary", type=Path, default=ROOT / "target/release/helix-trainer"
    )
    parser.add_argument("--font", type=Path, default=fonts / "FiraCode-Regular.ttf")
    parser.add_argument("--bold", type=Path, default=fonts / "FiraCode-SemiBold.ttf")
    args = parser.parse_args()
    names = args.demos or list(DEMOS)
    if unknown := set(names) - DEMOS.keys():
        parser.error(f"unknown demo: {', '.join(sorted(unknown))}")
    with ProcessPoolExecutor() as pool:
        jobs = [
            pool.submit(record, n, args.binary, args.font, args.bold) for n in names
        ]
        for job in as_completed(jobs):
            print(job.result(), flush=True)


if __name__ == "__main__":
    main()
