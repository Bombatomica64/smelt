async function fails(): Promise<number> {
  throw "refused";
}

function run(print: (text: string) => void, text: string): void {
  print(text);
}

async function main(): Promise<void> {
  await fails().catch(console.error);
  [10, 20].forEach((n) => console.info(n));
  ["a", "b"].forEach(console.log);
  run(console.warn, "through a parameter");
  const report = console.error;
  report("through a variable", 3);
  const levels = { out: console.log, err: console.error };
  levels.out("field out");
  levels.err("field err");

  const { stdout, stderr } = process;
  stdout.write("from a binding\n");
  stderr.write("also from a binding\n");
  const out = process.stdout;
  console.log(out.write("aliased\n"));
  process.stdout.write(new Uint8Array([104, 105, 10]));
  process.stdout.write("6869210a", "hex");
  process.stdout.write("then ", () => console.log("callback"));
  process.stdout.write("the callback runs later\n");
  try {
    process.stdout.write(5 as any);
  } catch (error) {
    console.log((error as Error).name, (error as Error).message);
  }
}

main();
