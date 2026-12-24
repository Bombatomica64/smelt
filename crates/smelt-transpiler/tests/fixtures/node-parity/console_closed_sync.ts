// `PLAN` is a list of writes, all in the program's only turn.
const plan = (process.env.PLAN ?? "").split(",");
for (const kind of plan) {
  for (let i = 0; i < 100; i++) {
    if (kind === "l") console.log("log", i);
    if (kind === "w") process.stdout.write("write\n");
    if (kind === "e") console.error("error", i);
    if (kind === "f") process.stderr.write("error write\n");
  }
}
console.log("end");
