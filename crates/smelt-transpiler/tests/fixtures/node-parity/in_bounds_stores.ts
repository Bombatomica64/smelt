// Stores into a list, at an element, at the end and past it, and reads after
// them. Every function prints the whole list, so a store that lands elsewhere
// or a gap that is not filled shows.
function show(xs: number[]): string {
  let out = `${xs.length}|`;
  for (let i = 0; i < xs.length; i++) out += `${xs[i]},`;
  return out;
}

function fill(xs: number[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = i * 10;
  return show(xs);
}

function reverse(xs: number[]): string {
  for (let i = 0, j = xs.length - 1; i < j; i++, j--) {
    const kept = xs[i];
    xs[i] = xs[j];
    xs[j] = kept;
  }
  return show(xs);
}

// The value is an element of the same list.
function shift(xs: number[]): string {
  for (let i = 0; i + 1 < xs.length; i++) xs[i] = xs[i + 1];
  return show(xs);
}

// `i` is the length, so each store appends.
function append(xs: number[]): string {
  for (let i = xs.length; i < 6; i++) xs[i] = i;
  return show(xs);
}

function appendAtLength(xs: number[]): string {
  xs[xs.length] = 7;
  xs[xs.length] = 8;
  return show(xs);
}

// One round more than the list has elements.
function inclusive(xs: number[]): string {
  const n = xs.length;
  for (let i = 0; i <= n; i++) xs[i] = i;
  return show(xs);
}

// Past the end: the gap is there and holds nothing.
function gap(xs: number[]): string {
  xs[xs.length + 2] = 5;
  return `${xs.length}:${xs[xs.length - 1]}:${xs[0]}`;
}

// The store makes `xs` longer than `ys`, so the guard no longer bounds the loop.
function grown(xs: number[], ys: number[]): string {
  let out = "";
  if (xs.length <= ys.length) {
    xs[ys.length + 1] = 1;
    for (let i = 0; i < xs.length; i++) out += `${ys[i]},`;
  }
  return out;
}

// The same behind a store that stays in the list.
function kept(xs: number[], ys: number[]): string {
  let out = "";
  if (xs.length > 0 && xs.length <= ys.length) {
    xs[0] = 9;
    for (let i = 0; i < xs.length; i++) out += `${ys[i]},`;
  }
  return out;
}

// Another name of the list grows it.
function grownByAlias(xs: number[], ys: number[]): string {
  const same = xs;
  let out = "";
  if (xs.length <= ys.length) {
    same[ys.length] = 1;
    for (let i = 0; i < xs.length; i++) out += `${ys[i]},`;
  }
  return out;
}

// The value shortens the list, so the slot is gone when the store happens.
function valueCuts(xs: number[]): string {
  const cut = (): number => {
    xs.pop();
    return 1;
  };
  for (let i = 0; i < xs.length; i++) xs[i] = cut();
  return show(xs);
}

function valuePops(xs: number[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = xs.pop() ?? 0;
  return show(xs);
}

// The list is as long as before after the store, and read again.
function runningSum(xs: number[]): string {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    sum += xs[i];
    xs[i] = sum;
    sum += xs[i];
  }
  return `${sum}/${show(xs)}`;
}

function texts(xs: string[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = `${xs[i]}!`;
  return xs.join(",");
}

function grid(rows: number[][]): string {
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    for (let j = 0; j < row.length; j++) row[j] = i + j;
    rows[i] = [i, ...row];
  }
  return rows.map((row) => show(row)).join(" ");
}

// `Array(n)` has the length `n`, and no element yet.
function columns(rows: number[][], width: number[]): string {
  const out = new Array<number[]>(width.length);
  for (let j = 0; j < width.length; j++) {
    const column = new Array<number>(rows.length);
    for (let i = 0; i < rows.length; i++) column[i] = rows[i][j];
    out[j] = column;
  }
  return out.map((column) => show(column)).join(" ");
}

function madeAndPast(xs: number[]): string {
  const out = new Array<number>(xs.length);
  for (let i = 0; i <= xs.length; i++) out[i] = i;
  return show(out);
}

function madeAndCut(xs: number[]): string {
  const out = new Array<number>(xs.length);
  out.pop();
  for (let i = 0; i < xs.length; i++) out[i] = i;
  return show(out);
}

function madeTooSmall(length: number): string {
  try {
    const out = new Array<number>(length);
    out[0] = 1;
    return show(out);
  } catch (error) {
    return (error as Error).name;
  }
}

// `Array.from` takes a negative length as 0.
function madeFromNegative(xs: number[]): string {
  const out: number[] = Array.from({ length: xs.length - 3 }, () => 0);
  for (let i = 0; i < xs.length; i++) out[i] = i;
  return show(out);
}

console.log(fill([1, 2, 3]), fill([]));
console.log(reverse([1, 2, 3, 4]), reverse([1, 2, 3]), reverse([1]), reverse([]));
console.log(shift([1, 2, 3]), shift([]));
console.log(append([9, 9, 9]), append([]));
console.log(appendAtLength([1]), appendAtLength([]));
console.log(inclusive([5, 5]), inclusive([]));
console.log(gap([1]), gap([]));
console.log(grown([1], [2, 3]), kept([1], [2, 3]), kept([1, 1], [2, 3]), kept([], [2]));
console.log(grownByAlias([1], [2, 3]), grownByAlias([], []));
console.log(valueCuts([1, 2, 3, 4]), valueCuts([1]));
console.log(valuePops([1, 2, 3, 4]), valuePops([1]));
console.log(runningSum([1, 2, 3]));
console.log(texts(["a", "b"]));
console.log(grid([[1, 2], [3]]));
console.log(columns([[1, 2], [3, 4], [5, 6]], [0, 0]), columns([], []));
console.log(madeAndPast([1, 2]), madeAndCut([1, 2]), madeFromNegative([1]));
console.log(madeTooSmall(2 - 3), madeTooSmall(0.5), madeTooSmall(0));
