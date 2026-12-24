// Lists the frame owns are emitted as `Vec<T>`; every other list keeps the
// shared `SmeltList<T>`. Each function pins one way a list can or cannot be
// observed outside its own name.

// Two accumulators handed off by a tuple.
function partitionEven(xs: number[]): [number[], number[]] {
  const yes: number[] = [];
  const no: number[] = [];
  for (let i = 0; i < xs.length; i++) {
    const x = xs[i];
    if (x % 2 === 0) {
      yes.push(x);
    } else {
      no.push(x);
    }
  }
  return [yes, no];
}

// An accumulator handed off into another list, then rebound to a new one.
function chunkBy(xs: number[], size: number): number[][] {
  const out: number[][] = [];
  let cur: number[] = [];
  for (const x of xs) {
    cur.push(x);
    if (cur.length === size) {
      out.push(cur);
      cur = [];
    }
  }
  if (cur.length > 0) {
    out.push(cur);
  }
  return out;
}

// Never leaves the frame.
function sumSquares(n: number): number {
  const sq: number[] = [];
  for (let i = 0; i < n; i++) {
    sq.push(i * i);
  }
  let s = 0;
  for (let i = 0; i < sq.length; i++) {
    s += sq[i];
  }
  return s;
}

// A second live name: a push through either is seen through the other.
function twoNames(): number {
  const a: number[] = [1];
  let b = a;
  if (a.length > 1) b = [0];
  b.push(2);
  a.push(3);
  return a.length * 10 + b.length;
}

// Captured by a closure that pushes.
function captured(): number {
  const a: number[] = [];
  const add = (x: number): void => {
    a.push(x);
  };
  add(1);
  add(2);
  return a.length;
}

// Identity: the same array, and a copy that is not.
function identity(): string {
  const a: number[] = [1, 2];
  const b = a;
  const c = [...a];
  return `${a === b} ${a === c}`;
}

// Stored into a container, then pushed: the container sees the push.
function storedThenMutated(): number {
  const a: number[] = [];
  const holder = [a];
  a.push(5);
  return holder[0].length;
}

// Lent to a callee that pushes through it.
function pushInto(xs: number[], v: number): void {
  xs.push(v);
}

function lentToMutator(): number {
  const a: number[] = [];
  pushInto(a, 3);
  pushInto(a, 4);
  return a.length;
}

// A callee that keeps a handle on the list it returns: the caller's push must
// reach the kept handle.
const registry: number[][] = [];

function makeTracked(): number[] {
  const xs: number[] = [1];
  registry.push(xs);
  return xs;
}

function useTracked(): number {
  const t = makeTracked();
  t.push(2);
  return registry[registry.length - 1].length;
}

// A callee that returns a list nothing else holds.
function makeFresh(n: number): number[] {
  const xs: number[] = [];
  for (let i = 0; i < n; i++) {
    xs.push(i);
  }
  return xs;
}

function useFresh(): number {
  const f = makeFresh(3);
  f.push(10);
  let s = 0;
  for (let i = 0; i < f.length; i++) {
    s += f[i];
  }
  return s;
}

// A fresh copy owned by the frame; the source is untouched.
function sliced(xs: number[]): string {
  const head = xs.slice(0, 2);
  head.push(100);
  return `${head.length} ${xs.length}`;
}

// A returned list the caller keeps pushing into.
function grownByCaller(): number {
  const [evens, odds] = partitionEven([1, 2, 3, 4]);
  evens.push(6);
  return evens.length * 10 + odds.length;
}

// Handed off on one path, pushed on the other.
function maybeEarly(flag: boolean): number[] {
  const a: number[] = [1];
  if (flag) {
    return a;
  }
  a.push(2);
  return a;
}

// Pre-sized and written by index, each row handed off into its slot.
function rowsByIndex(n: number): number[][] {
  const out: number[][] = Array(n);
  for (let i = 0; i < n; i++) {
    const row: number[] = [i, i * 2];
    out[i] = row;
  }
  return out;
}

// A write past the end grows the list.
function grownByWrite(): number {
  const g: number[] = [];
  g[2] = 5;
  g[0] = 1;
  return g.length * 10 + g[2];
}

console.log(partitionEven([1, 2, 3, 4, 5]));
console.log(chunkBy([1, 2, 3, 4, 5, 6, 7], 3));
console.log(sumSquares(10));
console.log(twoNames());
console.log(captured());
console.log(identity());
console.log(storedThenMutated());
console.log(lentToMutator());
console.log(useTracked());
console.log(useTracked());
console.log(useFresh());
console.log(sliced([1, 2, 3]));
console.log(grownByCaller());
console.log(maybeEarly(true), maybeEarly(false));
console.log(rowsByIndex(3));
console.log(grownByWrite());
