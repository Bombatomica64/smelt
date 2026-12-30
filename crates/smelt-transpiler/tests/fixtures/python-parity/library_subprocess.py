"""Programs run by `subprocess`: their output, their streams and their failures."""

import os
import subprocess
import sys
from pathlib import Path


def git_like(*words: str, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["printf", "%s|", *words], check=True, capture_output=True, text=True, cwd=cwd
    )


def show_texts() -> None:
    done = subprocess.run(["echo", "hello"], capture_output=True, text=True)
    print(done.returncode, repr(done.stdout), repr(done.stderr), done.args)
    print(done)
    print(done.stdout.strip().upper(), done.stdout.splitlines())
    print(git_like("a", "b c").stdout, git_like("x", cwd=Path("/tmp")).stdout)
    upper = subprocess.run(
        ["tr", "a-z", "A-Z"],
        input="some text\n",
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    )
    print(repr(upper.stdout))
    lines = subprocess.run(
        ["printf", "a\\r\\nb\\rc"], capture_output=True, encoding="utf-8"
    )
    print(repr(lines.stdout))
    print(repr(subprocess.check_output(["echo", "x"], text=True)))


def show_bytes() -> None:
    done = subprocess.run(["printf", "\\377\\001"], capture_output=True)
    print(done.stdout, len(done.stdout), done)
    print(subprocess.check_output(["cat"], input=b"raw\n"))


def show_streams() -> None:
    both = subprocess.run(
        "echo one; echo two >&2; echo three",
        shell=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    print(both.stdout.split())
    quiet = subprocess.run(
        ["sh", "-c", "echo lost; echo kept >&2"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    print(quiet.stderr.strip(), quiet.returncode)
    with open("library_subprocess_out.txt", "w") as out:
        subprocess.run(["echo", "to a file"], stdout=out, check=True)
    print(repr(Path("library_subprocess_out.txt").read_text()))
    with open("library_subprocess_out.txt") as source:
        print(
            subprocess.run(
                ["wc", "-w"], stdin=source, capture_output=True, text=True
            ).stdout.strip()
        )
    os.remove("library_subprocess_out.txt")


def show_environment() -> None:
    os.environ["SMELT_CHILD"] = "from the parent"
    print(subprocess.check_output("echo $SMELT_CHILD", shell=True, text=True).strip())
    environment = {**os.environ, "SMELT_CHILD": "given"}
    print(
        subprocess.run(
            ["sh", "-c", "echo $SMELT_CHILD"],
            env=environment,
            capture_output=True,
            text=True,
        ).stdout.strip()
    )
    print(
        subprocess.run(["pwd"], cwd="/", capture_output=True, text=True).stdout.strip()
    )


def show_failures() -> None:
    print(subprocess.run(["false"]).returncode, subprocess.call(["sh", "-c", "exit 7"]))
    print(subprocess.run(["sh", "-c", "kill -9 $$"]).returncode)
    try:
        subprocess.run(
            ["sh", "-c", "echo out; echo bad >&2; exit 3"],
            check=True,
            capture_output=True,
            text=True,
        )
    except subprocess.CalledProcessError as error:
        print(error)
        print(repr(error), error.returncode, error.cmd)
        print(repr(error.stdout), repr(error.stderr), repr(error.output))
    try:
        subprocess.check_call("kill -15 $$", shell=True)
    except subprocess.CalledProcessError as error:
        print(error)
    try:
        subprocess.run(["false"]).check_returncode()
    except subprocess.CalledProcessError as error:
        print(error, error.stdout)
    try:
        subprocess.run(["no-such-program-here", "x"])
    except FileNotFoundError as error:
        print(error)
    try:
        subprocess.run(["true"], cwd="/no/such/folder")
    except FileNotFoundError as error:
        print(error)
    try:
        subprocess.run(["sleep", "5"], timeout=0.05)
    except subprocess.TimeoutExpired as error:
        print(error, error.timeout, error.cmd, error.stdout)
    try:
        subprocess.run(
            ["sh", "-c", "echo early; sleep 5"],
            timeout=1,
            capture_output=True,
            text=True,
        )
    except subprocess.TimeoutExpired as error:
        print(error, error.stdout, error.stderr)
    try:
        subprocess.run(
            ["cat", Path("/no/such/file")], check=True, stderr=subprocess.DEVNULL
        )
    except subprocess.CalledProcessError as error:
        print(error)


show_texts()
show_bytes()
show_streams()
show_environment()
show_failures()
sys.stdout.flush()
