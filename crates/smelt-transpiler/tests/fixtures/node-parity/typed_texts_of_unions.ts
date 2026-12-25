type Step = string | number | symbol;
type Path = Step | readonly Step[];

function spelled(path: Path | null | undefined): string {
  return String(path);
}

function keyOf(path: Path | null | undefined): string {
  if (Array.isArray(path)) {
    return "a list of " + path.length;
  }
  if (Object.is(path?.valueOf(), -0)) {
    return "negative zero";
  }
  return String(path);
}

const absent: null = null;
const paths: (Path | null | undefined)[] = [
  "name", "", 7, -0, NaN, 1e21, Symbol("tag"), ["a", 1, -0, "b"], [], [["x"].join()], absent, undefined,
];
for (const path of paths) {
  console.log(JSON.stringify(spelled(path)), JSON.stringify(keyOf(path)));
}

type Mixed = boolean | bigint | (string | boolean | bigint)[] | number[];
const mixed: Mixed[] = [true, 12n, ["s", false, 3n], [1.5, 1e-7, -0]];
for (const value of mixed) {
  console.log(String(value), `${value}`, "<" + value + ">");
}

const cells: (string | number | boolean)[] = ["q", 0, true, -0, 1e21];
console.log(cells.join("|"), String(cells), `${cells}`);
const rows: (string | number)[][] = [["a", 1], [], ["b"]];
console.log(rows.join(";"), String(rows));
const gaps: (string | number | null | undefined)[] = ["a", null, undefined, 2];
console.log(gaps.join("-"), String(gaps));

type Entry<T> = { at: number | null; value: T };
function remember<T>(cache: Record<string, Entry<T>>, make: (key: string) => T): (key: string) => T {
  return (key) => {
    const found = cache[key];
    if (found) {
      return found.value;
    }
    const value = make(key);
    cache[key] = { at: null, value };
    return value;
  };
}
let calls = 0;
const sized = remember({}, (key) => { calls += 1; return key.length; });
console.log(sized("four"), sized("four"), sized("sixsix"), calls);
const counted = new Proxy({ hits: 1 } as Record<string, number>, { get: (held, name) => (held[String(name)] ?? 0) + 1 });
console.log(counted.hits, counted.other);
