// Each function learns something about a name, changes it in one way, and uses it again.
// What was learnt must not outlive the change.

function log(label: string, value: unknown): void {
  console.log(label, value);
}

// The length of a list, after the list got shorter. What is read past the end is no number.
function shorterByItself(n: number): number {
  const xs: number[] = [];
  for (let i = 0; i < n; i++) xs.push(i + 1);
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) xs.length = 1;
    sum += xs[i];
  }
  return sum;
}
log("shortened in the loop", shorterByItself(3));

function shorterByAPop(xs: number[], i: number): number {
  if (i >= 0 && i < xs.length) {
    const gone = xs.pop();
    return xs[i] + (gone ?? 0);
  }
  return 0;
}
log("pop", shorterByAPop([1, 2], 1) + shorterByAPop([1, 2], 0));

function shrink(xs: number[]): void {
  xs.pop();
}
function shorterByACall(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) shrink(xs);
    sum += xs[i];
  }
  return sum;
}
log("a callee pops", shorterByACall([1, 2]));

function shorterByAnotherName(xs: number[], ys: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) ys.pop();
    sum += xs[i];
  }
  return sum;
}
const both = [1, 2];
log("another name pops", shorterByAnotherName(both, both));

function shorterByAStore(rows: number[][], i: number): number {
  const row = rows[0];
  if (i >= 0 && i < row.length) {
    rows[0].length = 0;
    return row[i];
  }
  return 0;
}
log("a store through another list", shorterByAStore([[1, 2]], 1));

function shorterByAClosure(): number {
  const xs = [1, 2];
  const drop = (): void => {
    xs.length = 0;
  };
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) drop();
    sum += xs[i];
  }
  return sum;
}
log("a closure empties", shorterByAClosure());

function anotherList(xs: number[], ys: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) xs = ys;
    sum += xs[i];
  }
  return sum;
}
log("the name gets another list", anotherList([1, 2], [7]));

function emptyList(): number[] {
  return [];
}
function answeredList(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) xs = emptyList();
    sum += xs[i];
  }
  return sum;
}
log("the name gets an answer", answeredList([1, 2]));

function indexMoved(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    i = i * 2 + 1;
    sum += xs[i];
  }
  return sum;
}
log("the index moves on", indexMoved([1, 2, 3]));

function indexDoubled(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    i = i * 2;
    sum += xs[i];
  }
  return sum;
}
log("the index is doubled", indexDoubled([1, 2, 3, 4]));

function indexAnswered(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) i = emptyList().length + xs.length * 2;
    sum += xs[i];
  }
  return sum;
}
log("the index gets an answer", indexAnswered([1, 2, 3]));

function storedPastTheEnd(xs: number[], i: number): string {
  if (i >= 0 && i < xs.length) {
    xs.length = i;
    xs[i + 1] = 7;
    return `${xs.length}`;
  }
  return "";
}
log("a store past the new end", storedPastTheEnd([1, 2, 3], 1));

async function shorterInAnAwait(xs: number[]): Promise<number> {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) await Promise.resolve();
    sum += xs[i];
  }
  return sum;
}

function* shorterAtAYield(xs: number[]): Generator<number> {
  for (let i = 0; i < xs.length; i++) {
    yield i;
    yield xs[i] ?? 100;
  }
}
const walked = [1, 2];
for (const step of shorterAtAYield(walked)) {
  walked.length = 0;
  log("emptied at a yield", step);
}

// A value that is there, after it is taken away.
function absentAgain(text: string | undefined): string {
  let kept = text;
  if (kept === undefined) return "none";
  const first = kept.length;
  kept = first > 2 ? undefined : kept;
  return `${first} ${kept === undefined ? "gone" : kept.length}`;
}
log("assigned undefined", absentAgain("abc") + absentAgain("a"));

function absentByAClosure(text: string | undefined): string {
  let kept = text;
  const clear = (): void => {
    kept = undefined;
  };
  if (kept === undefined) return "none";
  const first = kept.length;
  clear();
  return `${first} ${kept === undefined ? "gone" : "there"}`;
}
log("a closure clears", absentByAClosure("abc"));

function absentAfterAll(text: string | undefined, next: string | undefined): string {
  let kept = text;
  if (kept === undefined) return "none";
  const first = kept.length;
  kept = next;
  return `${first} ${String(kept!)}`;
}
log("asserted after a write", absentAfterAll("abc", undefined));

function anotherText(text: string | undefined, next: string | undefined): string {
  let out = "";
  let kept = text;
  if (kept !== undefined) {
    out += kept.length;
    out += kept;
    kept = next;
    if (kept !== undefined) {
      out += kept.length;
      out += kept;
    }
  }
  return out;
}
log("another value", anotherText("abc", "de"));

interface Part {
  a: number;
  b: number;
}
function anotherPart(part: Part | undefined, next: Part): number {
  const replace = (): void => {
    part = next;
  };
  const first = part!.a;
  replace();
  return first * 10 + part!.b;
}
log("a closure gives another record", anotherPart({ a: 1, b: 2 }, { a: 3, b: 4 }));

function absentInALoop(items: (number | undefined)[]): number {
  let last: number | undefined = 1;
  let sum = 0;
  for (const item of items) {
    if (last !== undefined) sum += last + last;
    last = item;
    if (last !== undefined) sum += last * last;
  }
  return sum;
}
log("absent the next time round", absentInALoop([3, undefined, 4]));

// A copy, after the name it was made from is written.
function pair(left: number, right: number): string {
  return `${left} ${right} `;
}
function copyThenWrite(n: number): string {
  let count = n;
  const before = count;
  count = count + 1;
  return pair(before, count) + pair(count, (count = 9)) + pair(count, count++);
}
log("the source is written", copyThenWrite(1));

function copyThenCall(): string {
  let count = 1;
  const bump = (): number => {
    count += 1;
    return count;
  };
  const before = count;
  const after = bump();
  return `${pair(count, bump())} ${before} ${after} ${count}`;
}
log("a closure writes the source", copyThenCall());

function copyThenConvert(): string {
  let count = 1;
  class Loud {
    valueOf(): number {
      count += 10;
      return count;
    }
  }
  const loud = new Loud();
  const sum = count + +loud;
  return pair(count, +loud) + pair(count, loud.valueOf()) + pair(sum, count);
}
log("a conversion writes the source", copyThenConvert());

function copyThenUntyped(): string {
  let count = 1;
  const loud: any = {
    valueOf(): number {
      count += 10;
      return count;
    },
  };
  return pair(count, +loud) + pair(count, 2 * loud) + pair(count, count);
}
log("an untyped conversion writes the source", copyThenUntyped());

function copyThenGetter(): string {
  let count = 1;
  class Counter {
    get next(): number {
      count += 100;
      return count;
    }
  }
  const counter = new Counter();
  return pair(count, counter.next) + pair(counter.next, count);
}
log("a getter writes the source", copyThenGetter());

function fieldThenWrite(box: { n: number }, same: { n: number }): string {
  return pair(box.n, (same.n = 5)) + pair(box.n, same.n++);
}
const box = { n: 1 };
log("a field through another name", fieldThenWrite(box, box));

// A number that is an integer in a range, after it is not.
function notWhole(n: number): number {
  let value = 1;
  for (let i = 0; i < n; i++) value = i === 2 ? value / 2 : value * 3;
  return value;
}
log("halved", notWhole(4));

function wholeUntilAClosure(): number {
  let value = 1;
  const halve = (): void => {
    value = value / 2;
  };
  halve();
  return value + 1;
}
log("a closure halves", wholeUntilAClosure());

function beyondIntegers(): number {
  let value = 1;
  for (let i = 0; i < 70; i++) value = value * 2;
  return value + 1;
}
log("past the integers", beyondIntegers());

function indexByAClosure(xs: number[]): string {
  let at = 0;
  const move = (): void => {
    at = at + 0.5;
  };
  let out = "";
  while (at < xs.length && out.length < 20) {
    out += `${at} `;
    move();
  }
  at = 1;
  const first = xs[at];
  move();
  return `${out}${first} ${at}`;
}
log("a closure moves by a half", indexByAClosure([1, 2, 3]));

// The answer of a test, after what it tested changed.
function testedTwice(xs: number[]): string {
  let out = "";
  let isEmpty = xs.length === 0;
  if (!isEmpty) out += "a";
  xs.length = 0;
  isEmpty = xs.length === 0;
  if (!isEmpty) out += "b";
  return out;
}
log("tested again", testedTwice([1]));

function testedAgain(isFirst: boolean, isSecond: boolean): string {
  let out = "";
  let isKnown = isFirst;
  if (isKnown) {
    out += "a";
    isKnown = isSecond;
  }
  if (isKnown) out += "b";
  return out;
}
log("assigned in the branch", testedAgain(true, false) + testedAgain(true, true));

function testedByAClosure(isOpen: boolean): string {
  const close = (): void => {
    isOpen = false;
  };
  let out = "";
  if (isOpen) {
    out += "open ";
    close();
  }
  if (isOpen) out += "still open";
  return out;
}
log("a closure changes the test", testedByAClosure(true));

// A list that is read while it is lent, and written from there.
function writtenWhileWalked(): string {
  const xs = [3, 1, 2];
  const seen: number[] = [];
  xs.forEach((x, at) => {
    if (at === 0) xs.push(9);
    seen.push(x);
  });
  xs.sort((a, b) => {
    seen.push(xs.length);
    return a - b;
  });
  return `${seen.slice(0, 4).join()} ${xs.join()}`;
}
log("written while it is walked", writtenWhileWalked());

function last(rest: number[], by: () => number): number {
  return by() + rest.length;
}
function spreadThenRun(): number {
  const xs = [1, 2];
  return last([...xs], () => xs.push(3));
}
log("spread, then written", spreadThenRun());

const shared = [1, 2];
const pending = shorterInAnAwait(shared);
shared.length = 0;
pending.then((sum) => log("emptied in an await", sum));
