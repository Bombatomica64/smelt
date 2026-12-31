// Lists of records that some operation uses whole: each keeps its records together, and the
// build says why the mark does not hold.

// A generic function takes the list.
/** @columns */
interface Row2 { at: number; price: number; kind: string; note: string }
function case2(): void {
  function make(count: number): Row2[] {
    const out: Row2[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row2[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row2[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  function first<T>(all: T[]): T { return all[0]; }
  console.log(first(rows).note, first([1, 2]));
  console.log(price(rows), rows.length, rows[0].note);
}
case2();

// A sort moves the records.
/** @columns */
interface Row3 { at: number; price: number; kind: string; note: string }
function case3(): void {
  function make(count: number): Row3[] {
    const out: Row3[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row3[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row3[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  rows.sort((a, b) => a.price - b.price || b.at - a.at);
  console.log(rows.map((one) => one.note).join());
  console.log(price(rows), rows.length, rows[0].note);
}
case3();

// A record has a name while the list loses it.
/** @columns */
interface Row4 { at: number; price: number; kind: string; note: string }
function case4(): void {
  function make(count: number): Row4[] {
    const out: Row4[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row4[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row4[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  const held = rows[0]; rows.shift(); console.log(held.note, rows[0].note);
  console.log(price(rows), rows.length, rows[0].note);
}
case4();

// Records are compared, and are the keys of a `Map`.
/** @columns */
interface Row5 { at: number; price: number; kind: string; note: string }
function case5(): void {
  function make(count: number): Row5[] {
    const out: Row5[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row5[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row5[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  console.log(rows[0] === rows[0], rows[0] === rows[1]);
  const seen = new Map<Row5, number>(); seen.set(rows[1], 3); console.log(seen.get(rows[1]), seen.get(rows[2]));
  console.log(price(rows), rows.length, rows[0].note);
}
case5();

// Copies of the list hold the same records.
/** @columns */
interface Row6 { at: number; price: number; kind: string; note: string }
function case6(): void {
  function make(count: number): Row6[] {
    const out: Row6[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row6[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row6[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  const more = [...rows, ...rows.filter((one) => one.at > 2), ...rows.slice(1, 3)]; more[0].price = 100;
  console.log(more.length, more[5] === rows[3]); rows.reverse(); console.log(rows.pop()?.note, rows.splice(0, 1).length);
  console.log(price(rows), rows.length, rows[0].note);
}
case6();

// A record outlives its place in the list.
/** @columns */
interface Row7 { at: number; price: number; kind: string; note: string }
function case7(): void {
  function make(count: number): Row7[] {
    const out: Row7[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row7[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  function top(all: Row7[]): number { let best = 0; for (const one of all) best = Math.max(best, one.at); return best; }
  const rows = make(5);
  console.log(price(rows), top(rows));
  const held = rows[4]; rows.length = 2; console.log(held.note, rows.length);
  console.log(price(rows), rows.length, rows[0].note);
}
case7();

// `find` may answer no record.
/** @columns */
interface Row8 { at: number; price: number; kind: string; note: string }
function case8(): void {
  function make(count: number): Row8[] {
    const out: Row8[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row8[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  const rows = make(5);
  console.log(price(rows));
  console.log(rows.find((one) => one.at === 3)?.note, rows.find((one) => one.at === 9)?.note);
  const found = rows.find((one) => one.kind === "k1"); if (found) found.price = 50;
  console.log(price(rows), rows.length, rows[0].note);
}
case8();

// `at` counts from the end, and may answer no record.
/** @columns */
interface Row9 { at: number; price: number; kind: string; note: string }
function case9(): void {
  function make(count: number): Row9[] {
    const out: Row9[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row9[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  const rows = make(5);
  console.log(price(rows));
  console.log(rows.at(-1)?.note, rows.at(-9)?.note, rows.at(1)?.price);
  console.log(price(rows), rows.length, rows[0].note);
}
case9();

// An index that may be past the end.
/** @columns */
interface Row10 { at: number; price: number; kind: string; note: string }
function case10(): void {
  function make(count: number): Row10[] {
    const out: Row10[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row10[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  const rows = make(5);
  console.log(price(rows));
  for (const i of [0, 4, 5]) console.log(rows[i]?.note, rows[i]?.price ?? -1);
  console.log(price(rows), rows.length, rows[0].note);
}
case10();

// `concat` answers a list with the same records.
/** @columns */
interface Row11 { at: number; price: number; kind: string; note: string }
function case11(): void {
  function make(count: number): Row11[] {
    const out: Row11[] = [];
    for (let i = 0; i < count; i++) out.push({ at: i, price: (i * 7) % 5, kind: "k" + (i % 2), note: "n" + i });
    return out;
  }
  function price(all: Row11[]): number { let sum = 0; for (const one of all) sum += one.price; return sum; }
  const rows = make(5);
  console.log(price(rows));
  const both = rows.concat(make(2)); both[0].price = 100;
  console.log(both.length, both[6].note, both[0] === rows[0]);
  console.log(price(rows), rows.length, rows[0].note);
}
case11();
