#!/usr/bin/env python3
"""Small developer command wrapper for Elaris and upstream Ladybird."""

import argparse
from pathlib import Path
import subprocess
import sys

from elaris_cli import adopt_rune, clean, cpp, desktop, doctor, engine, linux, macos_sign, patches, pin, project, shots, ui
from elaris_cli import help as cli_help


if sys.version_info < (3, 9):
    raise SystemExit("elaris: Python 3.9 or newer is required")

def run_bench(args: argparse.Namespace) -> None:
    script = Path(__file__).resolve().parent.parent / "scripts/perf/native_bench.py"
    command = [sys.executable, str(script), *args.workloads, "--count", str(args.count),
               "--runs", str(args.runs), "--idle-seconds", str(args.idle_seconds),
               "--output", str(args.output)]
    if args.refresh_hz is not None:
        command.extend(["--refresh-hz", str(args.refresh_hz)])
    raise SystemExit(subprocess.run(command).returncode)


def parser() -> argparse.ArgumentParser:
    cli = cli_help.Parser(prog="./elaris", add_help=False)
    cli.add_argument("-h", "--help", action="store_true", help=argparse.SUPPRESS)
    cli.add_argument("--no-color", action="store_true", help="Print plain text without colour")
    cli.add_argument(
        "-v",
        "--verbose",
        action="store_true",
        help="Stream build output and, with run, application logs",
    )
    commands = cli.add_subparsers(dest="command", metavar="<command>", title="commands")
    bench = commands.add_parser("bench", help="Measure native UI performance")
    bench.add_argument("workloads", nargs="*")
    bench.add_argument("--count", type=int, default=10)
    bench.add_argument("--runs", type=int, default=3)
    bench.add_argument("--idle-seconds", type=float, default=60)
    bench.add_argument("--output", type=Path, default=Path("target/native-bench"))
    bench.add_argument("--refresh-hz", type=float, help="display refresh rate used for captures")
    bench.set_defaults(handler=run_bench)
    project.register_commands(commands)
    cpp.register_commands(commands)
    engine.register_commands(commands)
    patches.register_commands(commands)
    linux.register_commands(commands)
    macos_sign.register_commands(commands)
    desktop.register_commands(commands)
    pin.register_commands(commands)
    adopt_rune.register_commands(commands)
    clean.register_commands(commands)
    doctor.register_commands(commands)
    shots.register_commands(commands)
    return cli


def main() -> None:
    cli = parser()
    args = cli.parse_args()
    if args.help or not args.command:
        ui.configure(no_color=args.no_color, verbose=False)
        sys.stdout.write(cli_help.overview(cli))
        raise SystemExit(0)
    ui.configure(no_color=args.no_color, verbose=args.verbose)
    try:
        if args.command != "check" or not (args.list or args.only):
            clean.maybe_auto_clean(args.command)
        args.handler(args)
    except KeyboardInterrupt:
        ui.muted("Interrupted", stream=sys.stderr)
        raise SystemExit(130) from None
    except SystemExit as error:
        # Command failures pass a message; print it in the same style as every other error.
        if isinstance(error.code, str):
            ui.error(error.code.removeprefix("elaris: "))
            raise SystemExit(1) from None
        raise


if __name__ == "__main__":
    main()
