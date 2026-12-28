"""Read a file name and an optional label."""

import argparse


def run(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", help="input file")
    parser.add_argument("--short-name", help="name to display")
    options = parser.parse_args(argv)
    print(options.source)
    if options.short_name:
        print(options.short_name.upper())
    else:
        print("unnamed")


run(["-", "--short-name", "example"])
run(["my file"])
