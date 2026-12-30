"""What the program writes in `os.environ` is what the standard library reads."""

import argparse
import os
import shutil
import subprocess
import tempfile


def command_in(folder: str) -> str:
    """Write a program that can run, and answer its path."""
    path = os.path.join(folder, "smelt-greets")
    with open(path, "w") as file:
        file.write("#!/bin/sh\necho hello\n")
    os.chmod(path, 0o755)
    return path


def named(found: str | None, expected: str) -> str:
    """Tell whether a search found the file, without its folder."""
    return "missing" if found is None else str(found == expected)


def help_lines(columns: str) -> int:
    """Count the lines of a help text for a screen this wide."""
    os.environ["COLUMNS"] = columns
    parser = argparse.ArgumentParser(prog="tool")
    words = " ".join(["word"] * 24)
    parser.add_argument("--first-option", help=words)
    return len(parser.format_help().splitlines())


def main() -> None:
    with tempfile.TemporaryDirectory(dir=".") as made:
        folder = os.path.abspath(made)
        greets = command_in(folder)

        print("which", named(shutil.which("smelt-greets"), greets))
        searched = os.environ["PATH"]
        os.environ["PATH"] = folder + ":/usr/bin:/bin"
        print("which", named(shutil.which("smelt-greets"), greets))
        run = subprocess.run(["smelt-greets"], capture_output=True, text=True)
        print("run", run.returncode, run.stdout.strip())
        os.environ["PATH"] = ""
        print("which", named(shutil.which("smelt-greets"), greets))
        del os.environ["PATH"]
        print("which", named(shutil.which("smelt-greets"), greets))
        print("which", shutil.which("sh") is not None)
        os.environ["PATH"] = searched

        for columns in ["200", "60", "30", "0", "wide"]:
            print("help", columns, help_lines(columns))

        # An empty name is skipped, and so is a folder that is not there.
        os.environ["TMPDIR"] = ""
        os.environ["TEMP"] = os.path.join(folder, "missing")
        os.environ["TMP"] = folder
        print("temporary", tempfile.gettempdir() == folder)
        # The first answer is kept.
        os.environ["TMPDIR"] = "/"
        print("temporary", tempfile.gettempdir() == folder)
        with tempfile.TemporaryDirectory() as inner:
            print("inside", os.path.dirname(inner) == folder)


if __name__ == "__main__":
    main()
