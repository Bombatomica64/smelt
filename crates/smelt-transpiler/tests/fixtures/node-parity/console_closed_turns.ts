// `PLAN` is a list of turns of the event loop, each a list of writes:
// `l`/`w` to standard output with `console.log`/`write`, `e`/`f` to standard
// error with `console.error`/`write`.
const plan = (process.env.PLAN ?? "").split("|");

function write(kind: string): void {
  if (kind === "l") console.log("log");
  if (kind === "w") process.stdout.write("write\n");
  if (kind === "e") console.error("error");
  if (kind === "f") process.stderr.write("error write\n");
}

async function main(): Promise<void> {
  for (const turn of plan) {
    for (const kind of turn.split(",")) write(kind);
    await new Promise<void>((resolve) => setTimeout(() => resolve(), 5));
  }
}

main();
