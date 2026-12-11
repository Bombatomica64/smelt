// A typed array is a JavaScript reference value: `===`, `Object.is`, and
// Map/Set/WeakMap keys compare WHICH array, never its contents. Every alias of
// one array (a copy of the handle, a value read back from a container, a value
// that went through `unknown`/`any`/a generic and came back typed) is that
// array; every copy (`slice`, spread, `map`, `concat`) and every fresh literal
// is a different one, even with equal elements.

type Row = { id: number; tags: string[] };

function same<T>(a: T, b: T): boolean {
  return a === b;
}

function passThrough<T>(value: T): T {
  return value;
}

function chunk(values: number[], size: number): number[][] {
  const out: number[][] = [];
  for (let i = 0; i < values.length; i += size) {
    out.push(values.slice(i, i + size));
  }
  return out;
}

function eraseUnknown(values: number[]): unknown {
  return values;
}

function eraseAny(values: string[]): any {
  return values;
}

// Fresh literals and copies are distinct; aliases are the same array.
const xs: number[] = [1, 2, 3];
const alias = xs;
const sliced = xs.slice();
const spread = [...xs];
const mapped = xs.map((x) => x);
console.log(
  xs === alias,
  xs !== alias,
  xs === sliced,
  xs === spread,
  xs === mapped,
  ([] as number[]) === ([] as number[]),
  Object.is(xs, alias),
  Object.is(xs, sliced),
  same(xs, alias),
  same(xs, sliced),
);

// Chunks with equal contents are still distinct arrays.
const chunks = chunk([1, 1, 1, 1], 2);
console.log(chunks.length, chunks[0] === chunks[1], chunks[0] === chunks[0], JSON.stringify(chunks));

// Map and Set key a list by identity: an alias finds the entry, an equal copy
// does not, and two equal-content keys are two entries.
const byList = new Map<number[], string>();
byList.set(xs, "xs");
byList.set(sliced, "sliced");
console.log(byList.size, byList.get(alias), byList.get(sliced), byList.get([1, 2, 3]), byList.has(spread));
const seen = new Set<number[]>();
seen.add(xs);
seen.add(alias);
seen.add(chunks[0]);
seen.add(chunks[1]);
console.log(seen.size, seen.has(xs), seen.has(mapped), seen.has(chunks[1]));
const weak = new WeakMap<number[], number>();
weak.set(xs, 7);
console.log(weak.get(alias), weak.has(sliced));

// A list read back out of a container is the stored array.
const rows: Row[] = [{ id: 1, tags: ["a"] }];
const tags = rows[0].tags;
const grid: number[][] = [xs, sliced];
const stored = new Map<string, number[]>([["k", xs]]);
console.log(rows[0].tags === tags, grid[0] === xs, grid[1] === xs, stored.get("k") === xs);

// Round trips through `unknown`, `any` and a generic come back as the same
// array, and a write through the round-tripped handle is visible.
const back = eraseUnknown(xs) as number[];
const words: string[] = ["p", "q"];
const anyBack: string[] = eraseAny(words);
const viaGeneric = passThrough(xs);
const erasedKey: unknown = xs;
back.push(4);
anyBack.push("r");
console.log(
  back === xs,
  anyBack === words,
  viaGeneric === xs,
  erasedKey === alias,
  xs.length,
  words.join(""),
  byList.get(back),
  seen.has(back),
);

// A list that crossed an erased boundary still keys the typed Map.
const fromAny: any[] = [xs, words];
console.log(byList.get(fromAny[0] as number[]), fromAny[0] === xs, fromAny[1] === words, fromAny[0] === sliced);

// An array born erased and read at a typed list type is still that array:
// two typed reads of it are one array, and either compares equal to the
// erased value it came from.
const parsed: unknown = JSON.parse("[5, 6]");
const typedParsed = parsed as number[];
const parsedAgain = parsed as number[];
const parsedKeys = new Map<number[], string>([[typedParsed, "parsed"]]);
console.log(typedParsed === parsedAgain, (typedParsed as unknown) === parsed, parsedKeys.get(parsedAgain), typedParsed.length);
