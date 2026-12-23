// Reads proven in bounds (`xs.borrow()[i]`) next to writes of the same list. The
// element's borrow has to end before any of these writes begins.

interface Box { v: number; }

const shared: number[] = [1, 2, 3];
const boxes: Box[] = [{ v: 1 }, { v: 2 }, { v: 3 }];

function pushShared(x: number): number {
  if (shared.length < 6) shared.push(x * 10);
  return x + 1;
}

function pushBox(box: Box): Box {
  if (boxes.length < 6) boxes.push({ v: box.v * 10 });
  box.v += 1;
  return { v: box.v * 2 };
}

// `xs[i] = f(xs[i])`, where `f` writes `xs`.
function replaceNumbers(xs: number[]): void {
  for (let i = 0; i < xs.length; i++) {
    xs[i] = pushShared(xs[i]);
  }
}

function replaceBoxes(xs: Box[]): void {
  for (let i = 0; i < xs.length; i++) {
    xs[i] = pushBox(xs[i]);
  }
}

// `xs[xs[i]]`: two borrows of one list.
function follow(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[xs[i]]},`;
  }
  return out;
}

function followAndStore(xs: number[]): void {
  for (let i = 0; i < xs.length; i++) {
    xs[xs[i]] = xs[i];
  }
}

function pair(x: number, length: number): number {
  return x * 100 + length;
}

function boxPair(box: Box, length: number): number {
  return box.v * 100 + length;
}

// `g(xs[i], xs.push(1))`: the element is read before the push.
function pushAsArgument(xs: number[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i > 3) break;
    sum += pair(xs[i], xs.push(1));
  }
  return sum;
}

function pushBoxAsArgument(xs: Box[]): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i > 3) break;
    sum += boxPair(xs[i], xs.push({ v: 1 }));
  }
  return sum;
}

// `xs[i] += xs.pop()!`: the element is read first, and the store may grow the list.
function addPopped(xs: number[]): void {
  for (let i = 0; i < xs.length; i++) {
    xs[i] += xs.pop()!;
  }
}

function addPoppedBox(xs: Box[]): void {
  for (let i = 0; i < xs.length; i++) {
    xs[i].v += xs.pop()!.v;
  }
}

// A callback writes the list while the element is in use.
function useNumbers(xs: number[], use: (x: number) => number): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    sum += use(xs[i]) + xs.length;
  }
  return sum;
}

function useBoxes(xs: Box[], use: (box: Box) => number): number {
  let sum = 0;
  for (let i = 0; i < xs.length; i++) {
    sum += use(xs[i]) + xs.length;
  }
  return sum;
}

// A method that writes the list takes one of its elements.
function growByOwnElements(xs: number[]): void {
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.push(xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.unshift(xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.splice(i, 1, xs[i], xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.fill(xs[i], i + 1, i + 2);
  }
}

function growByOwnBoxes(xs: Box[]): void {
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.push(xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.unshift(xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.splice(i, 1, xs[i], xs[i]);
  }
  for (let i = 0; i < xs.length; i++) {
    if (i > 1) break;
    xs.fill(xs[i], i + 1, i + 2);
  }
}

// The callback is generic code that keeps the element across the write.
function mapWhile<T>(xs: T[], use: (x: T) => T): T[] {
  const out: T[] = [];
  for (let i = 0; i < xs.length; i++) {
    out.push(use(xs[i]));
  }
  return out;
}

replaceNumbers(shared);
console.log(shared.join(","));
replaceBoxes(boxes);
console.log(JSON.stringify(boxes));
console.log(follow([2, 0, 1, 7]));
const stored = [1, 2, 0];
followAndStore(stored);
console.log(stored.join(","));
const pushed = [5, 6];
console.log(pushAsArgument(pushed), pushed.join(","));
const pushedBoxes: Box[] = [{ v: 5 }, { v: 6 }];
console.log(pushBoxAsArgument(pushedBoxes), JSON.stringify(pushedBoxes));
const popped = [1, 2, 3, 4, 5];
addPopped(popped);
console.log(popped.join(","));
const poppedBoxes: Box[] = [{ v: 1 }, { v: 2 }, { v: 3 }, { v: 4 }, { v: 5 }, { v: 6 }];
addPoppedBox(poppedBoxes);
console.log(JSON.stringify(poppedBoxes));

const used = [1, 2, 3];
console.log(useNumbers(used, (x) => {
  if (used.length < 7) used.push(x + 10);
  used[0] = 99;
  return x * 2;
}), used.join(","));
const usedBoxes: Box[] = [{ v: 1 }, { v: 2 }];
console.log(useBoxes(usedBoxes, (box) => {
  if (usedBoxes.length < 5) usedBoxes.unshift({ v: box.v + 10 });
  usedBoxes[0] = { v: 7 };
  return box.v;
}), JSON.stringify(usedBoxes));
const mapped = ["a", "b"];
console.log(mapWhile(mapped, (x) => {
  if (mapped.length < 5) mapped.push(x + "!");
  return x + mapped.length;
}).join(","), mapped.join(","));
const grown = [1, 2];
growByOwnElements(grown);
console.log(grown.join(","));
const grownBoxes: Box[] = [{ v: 1 }, { v: 2 }];
growByOwnBoxes(grownBoxes);
grownBoxes[0].v = 50;
console.log(JSON.stringify(grownBoxes));

// A callee shortens a list through the record it is given, which is the caller's
// own, so the guard says nothing about the read after the call.
interface Bag { items: number[]; name: string; }

function cut(bag: { items: number[] }): void {
  if (bag.items.length > 2) bag.items.length = 2;
}

function cutAny<T>(bag: { items: T[]; name?: string }): void {
  if (bag.items.length > 2) bag.items.pop();
}

function cutInner(outer: { bag: { items: number[] } }): void {
  cut(outer.bag);
}

function readStored(cutter: number): string {
  const xs = [1, 2, 3, 4];
  const bag: Bag = { items: xs, name: "stored" };
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    if (i === 1 && cutter === 0) cut(bag);
    if (i > 0 && cutter === 1) cutAny(bag);
    if (i === 3 && cutter === 2) cutInner({ bag });
    out += `${xs[i]},`;
  }
  return `${out}${xs.length}`;
}

function readHeld(bag: Bag, at: number): string {
  const xs = bag.items;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    if (i === at) cut(bag);
    out += `${xs[i]},`;
  }
  return `${out}${xs.length}`;
}

// The list is in no record, so its read stays proven next to the same call.
function readApart(bag: Bag): string {
  const xs = [1, 2, 3];
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    cut(bag);
    out += `${xs[i]},`;
  }
  return `${out}${bag.items.length}`;
}

console.log(readStored(0), readStored(1), readStored(2));
console.log(readHeld({ items: [5, 6, 7, 8], name: "held" }, 1), readHeld({ items: [5, 6, 7, 8], name: "held" }, 3));
console.log(readApart({ items: [5, 6, 7], name: "apart" }));
