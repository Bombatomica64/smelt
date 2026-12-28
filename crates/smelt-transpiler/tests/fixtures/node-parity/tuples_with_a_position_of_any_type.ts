// A tuple with a position of any type is the array it is once the program
// counts, changes or compares it.
function pick(...args: [key?: unknown | string, pattern?: unknown]): unknown {
  return args.length === 2 ? args[1] : args[0];
}
function unpacked(...args: [key?: unknown | string, other?: string]): unknown[] {
  const [key, other = "none"] = args;
  return [args.length, key, other.toUpperCase()];
}
function last(...args: [key: unknown | string, other?: string]): unknown[] {
  const taken = args.pop();
  return [args.length, args[0], taken];
}
function counted(...args: [first?: unknown | string, second?: number]): string {
  const total = (args[1] ?? 0) + args.length;
  return `${String(args[0])} ${total}`;
}
function named(...args: [name: string, value?: unknown]): string {
  const [name, value] = args;
  return args.length === 1 ? name.toUpperCase() : `${name}=${String(value)}`;
}
function forwarded(...args: [name: string, value?: unknown]): string {
  return named(...args);
}
class Emitter {
  seen: number[] = [];
  emit(...args: [event: string, detail?: unknown]): this {
    this.seen.push(args.length);
    return this;
  }
}
function changed(pair: [string, unknown]): void {
  pair[1] = pair[0].length;
  pair.push("more");
}
type Entry = [key: string, value: unknown];
const table: Entry[] = [["a", 1], ["b", null]];
function find(entry: Entry): number {
  return table.indexOf(entry);
}

console.log(pick(), pick("a"), pick(1, 2), pick(null), pick("a", undefined));
console.log(unpacked(), unpacked("k"), unpacked(1, "two"), unpacked(undefined), unpacked(null, undefined));
console.log(last("k"), last("k", "o"), last(1, undefined), last(undefined));
console.log(counted(), counted("a"), counted({}, 4), counted(undefined), counted(1, undefined));
console.log(named("n"), named("n", undefined), named("n", null), named("n", [1, 2]));
console.log(forwarded("n"), forwarded("n", undefined), forwarded("n", 3));
console.log(new Emitter().emit("a").emit("b", undefined).emit("c", 1).seen);
const pair: [string, unknown] = ["four", true];
changed(pair);
console.log(pair, pair.length);
const second = table[1];
console.log(second === undefined ? -1 : find(second), find(["a", 1]));
for (const [key, value] of table) console.log(key.padStart(3), value);
