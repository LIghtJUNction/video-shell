"""Interactive prompt or fail-fast batch mode. One JSON result per command."""

import argparse
import json
import sys

from .session import Session


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("script", nargs="?", type=argparse.FileType("r", encoding="utf-8"),
                        default=sys.stdin)
    parser.add_argument("--size", default="1280x720", metavar="WIDTHxHEIGHT")
    parser.add_argument("--fps", type=int, default=30)
    parser.add_argument("--ram-mib", type=int, default=256)
    parser.add_argument("--temp-dir")
    parser.add_argument("--history", type=int, default=12)
    parser.add_argument("--timeout", type=float, default=120, help="seconds per external filter")
    parser.add_argument("--crf", type=int, default=17)
    parser.add_argument("--keep-going", action="store_true", help="continue on command errors")
    args = vars(parser.parse_args())
    source = args.pop("script")
    interactive = source.isatty()
    keep = args.pop("keep_going") or interactive
    try:
        args["size"] = tuple(map(int, args["size"].lower().split("x")))
        session = Session(**args)
    except (ValueError, OverflowError) as error:
        parser.error(str(error))
    status = 0
    with session:
        line = 0
        while True:
            if interactive:
                print("vsh> ", end="", file=sys.stderr, flush=True)
            raw = source.readline()
            if not raw or raw.strip() in {"exit", "quit"}:
                break
            line += 1
            try:
                result = session.run(raw)
                if result:
                    print(json.dumps(dict(ok=True, line=line, **result)), flush=True)
            except Exception as error:
                print(json.dumps(dict(ok=False, line=line, error=type(error).__name__,
                                      message=str(error))), flush=True)
                status = 1
                if not keep:
                    break
    return status
