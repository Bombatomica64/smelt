import subprocess
from pathlib import Path


def run(arg: Path) -> None:
    subprocess.run(["python3", "-c", "print('inherited')"], check=True)
    text = subprocess.run(
        ["python3", "-c", "import sys; print(sys.argv[1])", arg],
        capture_output=True, text=True, check=True,
    ).stdout
    print(text.strip())
    print(subprocess.run(
        ["python3", "-c", "import sys; sys.stderr.write('message'); sys.exit(7)"],
        capture_output=True, text=True,
    ).stderr)


run(Path("a b/$USER"))
