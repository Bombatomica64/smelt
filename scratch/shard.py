import pathlib, shutil, sys
src, out, i, n = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
out.mkdir(parents=True)
for k, p in enumerate(sorted(src.glob("*.ts"))):
    if k % n == i:
        shutil.copy(p, out)
