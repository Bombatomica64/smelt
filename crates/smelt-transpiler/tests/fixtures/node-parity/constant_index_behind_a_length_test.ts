// A constant index behind a test of the list's length, and what undoes the test.
function first(xs: number[]): string {
  if (xs.length > 0) return `${xs[0]}`;
  return "none";
}

function early(xs: string[]): string {
  if (!xs.length) return "none";
  return xs[0];
}

function pair(xs: number[]): string {
  if (xs.length !== 2) return "other";
  return `${xs[0]}:${xs[1]}`;
}

function second(xs: number[]): string {
  if (xs.length === 0 || xs.length === 1) return "short";
  return `${xs[1]}`;
}

// Both tests are needed, so the flag of `&&` has to be followed.
function wanted(xs: number[], on: boolean): string {
  if (on && xs.length >= 3) return `${xs[2]}`;
  return "off";
}

// One past what the test says.
function past(xs: number[]): string {
  if (xs.length > 1) return `${xs[2]}`;
  return "short";
}

// `||` lets the read through with an empty list.
function either(xs: number[], on: boolean): string {
  if (on || xs.length > 0) return `${xs[0]}`;
  return "off";
}

// The list is cut between the test and the read.
function cut(xs: number[]): string {
  if (xs.length > 0) {
    xs.pop();
    return `${xs[0]}`;
  }
  return "none";
}

// Another name of the list cuts it.
function cutThroughAlias(xs: number[]): string {
  const ys = xs;
  if (xs.length === 1) {
    ys.length = 0;
    return `${xs[0]}`;
  }
  return "other";
}

// A closure cuts it.
function cutInCallback(xs: number[], act: () => void): string {
  if (xs.length > 0) {
    act();
    return `${xs[0]}`;
  }
  return "none";
}

// The element is taken, then its slot is written.
function swap(xs: number[]): string {
  if (xs.length < 2) return xs.join();
  const kept = xs[0];
  xs[0] = xs[1];
  xs[1] = kept;
  return xs.join();
}

// `is_empty()` in its forms, on each type that has it, and on one that does not.
function empties(list: number[], text: string, set: Set<string>, map: Map<string, number>): string {
  return [
    list.length === 0,
    list.length < 1,
    0 < list.length,
    text.length === 0,
    text.length > 0,
    set.size === 0,
    set.size !== 0,
    map.size === 0,
    map.size > 0,
    list.length <= 1,
  ].join();
}

const samples: number[][] = [[], [7], [7, 8], [7, 8, 9]];
for (const xs of samples) {
  console.log(first(xs), early(xs.map(String)), pair(xs), second(xs), past(xs));
  console.log(wanted(xs, true), wanted(xs, false), either(xs, true), either(xs, false));
  console.log(cut([...xs]), cutThroughAlias([...xs]), swap([...xs]));
  const ys = [...xs];
  console.log(cutInCallback(ys, () => ys.splice(0, 2)));
}
console.log(empties([], "", new Set(), new Map()));
console.log(empties([1], "é", new Set(["a"]), new Map([["a", 1]])));
console.log(empties([1, 2], "ab", new Set(["a", "b"]), new Map()));
