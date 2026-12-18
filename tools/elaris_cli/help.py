"""Help output for the Elaris developer CLI: a grouped command overview and coloured option help."""

from __future__ import annotations

import argparse
import re
from typing import Optional

from . import ui

# Command groups in display order. A command missing here still shows, under "Other".
GROUPS = (
    ("Get started", ("setup", "doctor", "run", "hot")),
    ("Build and verify", ("build", "check", "format", "shots", "bench")),
    ("Ladybird engine", ("engine", "pin", "patches", "cpp-configure", "cpp-format", "cpp-tidy")),
    ("Linux (in a container)", ("linux-build", "linux-test", "linux-ui", "desktop")),
    ("Release and upstream", ("bundle", "sign-macos", "adopt-rune")),
    ("Housekeeping", ("clean",)),
)

EXAMPLES = (
    ("./elaris doctor", "Check this machine for what development needs"),
    ("./elaris setup --ui --run", "Set up and open the interface, no Ladybird needed"),
    ("./elaris setup --run", "Set up, build and launch the full browser"),
    ("./elaris run example.com", "Build if needed, then open a page"),
    ("./elaris check", "Format, lint and test before you commit"),
)

_SECTION = re.compile(r"^([A-Za-z][A-Za-z ]*):$")
_OPTION_ROW = re.compile(r"^(\s{2,4})(-[^\s,]+(?:[ ,]+-?[^\s,]+)*?)(\s{2,}|$)")
_USAGE = re.compile(r"^usage:")


def _colourise(text: str) -> str:
    """Add colour to argparse's plain help: section titles, option names and the usage label."""
    lines = []
    for line in text.split("\n"):
        if _USAGE.match(line):
            line = ui.paint("Usage:", "heading") + line[len("usage:"):]
        elif _SECTION.match(line):
            line = ui.paint(line[:-1].capitalize() + ":", "heading")
        else:
            row = _OPTION_ROW.match(line)
            if row:
                line = row.group(1) + ui.paint(row.group(2), "accent") + line[row.end(2):]
        lines.append(line)
    return "\n".join(lines)


class HelpFormatter(argparse.RawDescriptionHelpFormatter):
    def format_help(self) -> str:
        return _colourise(super().format_help())


class Parser(argparse.ArgumentParser):
    """An argument parser with coloured help. Subparsers created from it inherit this."""

    def __init__(self, *args, **kwargs) -> None:
        kwargs.setdefault("formatter_class", HelpFormatter)
        super().__init__(*args, **kwargs)

    def error(self, message: str):  # noqa: D401 - argparse hook
        self.print_usage(self._stderr())
        message = re.sub(r" \(choose from .*\)$", "", message)
        ui.error(message)
        ui.muted(f"Run './elaris --help' to list the commands" if "invalid choice" in message
                 else f"Run '{self.prog} --help' for options", stream=self._stderr())
        raise SystemExit(2)

    @staticmethod
    def _stderr():
        import sys
        return sys.stderr


def _command_summaries(parser: argparse.ArgumentParser) -> dict:
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            return {choice.dest: (choice.help or "") for choice in action._choices_actions}
    return {}


def overview(parser: argparse.ArgumentParser, *, program: Optional[str] = None) -> str:
    """The top-level help: commands in groups, then global options and examples."""
    summaries = _command_summaries(parser)
    seen = set()
    rows = []
    for title, names in GROUPS:
        group = [(name, summaries[name]) for name in names if name in summaries]
        seen.update(name for name, _ in group)
        if group:
            rows.append((title, group))
    other = [(name, text) for name, text in summaries.items() if name not in seen]
    if other:
        rows.append(("Other", other))

    width = max(len(name) for _, group in rows for name, _ in group)
    out = [
        ui.paint("Elaris developer commands", "heading"),
        "",
        f"{ui.paint('Usage:', 'heading')} {program or parser.prog} [--no-color] [-v] <command> [options]",
    ]
    for title, group in rows:
        out += ["", ui.paint(title, "heading")]
        for name, text in group:
            out.append(f"  {ui.paint(name.ljust(width), 'accent')}  {text}")
    out += ["", ui.paint("Global options", "heading")]
    for flag, text in (
        ("-h, --help", "Show help; after a command, that command's options"),
        ("-v, --verbose", "Stream build output and application logs"),
        ("--no-color", "Plain text, no colour (NO_COLOR=1 does the same)"),
    ):
        out.append(f"  {ui.paint(flag.ljust(width), 'accent')}  {text}")
    out += ["", ui.paint("Examples", "heading")]
    column = max(len(command) for command, _ in EXAMPLES)
    for command, text in EXAMPLES:
        out.append(f"  {ui.paint(command.ljust(column), 'accent')}  {ui.paint(text, 'muted')}")
    out += [
        "",
        ui.paint(f"Run '{program or parser.prog} <command> --help' for a command's options. "
                 "Build logs are kept in build/logs/.", "muted"),
    ]
    return "\n".join(out) + "\n"
