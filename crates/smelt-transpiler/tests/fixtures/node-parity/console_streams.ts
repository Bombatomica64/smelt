class Point {
  constructor(public x: number, public y: number) {}
}

console.log("log", 1);
console.info("info", 2.5, true);
console.debug("debug", [1, 2, 3]);
console.warn("warn", { a: 1 });
console.error("error", new Point(1, 2));
console.error();
console.log();
console.error(new Map([["k", 1]]), null, undefined);

const answered = process.stdout.write("no newline");
process.stdout.write("|");
process.stderr.write("partial ");
process.stderr.write("line\n");
console.log(answered);

const name = "smelt";
if (process.stdout.write(`hello ${name}\n`)) {
  console.log("written");
}
process.stdout.write("");
process.stdout.write("è 😀\n");
for (let i = 0; i < 3; i++) process.stdout.write(i + " ");
process.stdout.write("the end has no newline");
