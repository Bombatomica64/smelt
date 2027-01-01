// Counters that only the loops around them bound, and some that nothing does.
interface Sale { id: number; paid: boolean; tags: string[] }

const sales: Sale[] = [];
for (let i = 0; i < 40; i++) sales.push({ id: i, paid: i % 3 === 0, tags: i % 2 === 0 ? ["a", "b"] : ["a"] });

function risky(n: number): number {
  if (n % 5 === 0) throw new Error("five");
  return n;
}

// Read as a number: divided, printed, joined to text, stored in a record.
function paidShare(list: Sale[]): number {
  let count = 0;
  for (const one of list) if (one.paid) count++;
  return count / list.length;
}
console.log(paidShare(sales), paidShare([]), String(paidShare(sales.slice(0, 2))));

// Down through zero, by more than one. Zero is never -0.
function left(list: Sale[], start: number[]): string {
  let rest = 7;
  const seen: string[] = [];
  for (const one of list) {
    if (one.paid) rest -= 7;
    seen.push(`${rest}:${Object.is(rest, -0)}:${1 / (rest === 0 ? 1 : rest)}`);
  }
  return seen.slice(0, 5).join(" ") + ` ${rest} ${start.length}`;
}
console.log(left(sales, [1]));

// The list grows, and shrinks, while it is walked.
function grows(list: number[]): number {
  let count = 0;
  for (const x of list) {
    count++;
    if (x > 0) list.push(x - 1);
    if (x === 3) list.shift();
  }
  return count;
}
console.log(grows([4, 2, 0]), grows([]));

// Set again on some turns, at the start of each turn, and from another counter.
function runs(list: Sale[]): string {
  let length = 0;
  let longest = 0;
  let changes = 0;
  for (const one of list) {
    if (one.paid) { length = 0; changes += 2; } else length++;
    if (length > longest) longest = length;
  }
  const rows: number[] = [];
  for (const one of list) {
    let tags = 0;
    for (const tag of one.tags) if (tag !== "z") tags++;
    rows.push(tags / 2);
  }
  return `${longest} ${changes} ${rows.slice(0, 4).join()}`;
}
console.log(runs(sales));

// A throw that leaves before the step, and a handler that steps.
function handled(list: Sale[]): number[] {
  let good = 0;
  let bad = 0;
  let turns = 0;
  for (const one of list) {
    turns++;
    try {
      risky(one.id);
      good++;
    } catch {
      bad++;
      continue;
    }
    turns += 10;
  }
  return [good, bad, turns];
}
console.log(handled(sales).join());

// The index stands still on some turns, so nothing bounds the steps.
function stands(limit: number): number {
  let steps = 0;
  let i = 0;
  while (i < 9) {
    steps++;
    if (steps % limit === 0) i++;
  }
  return steps;
}
console.log(stands(3), stands(1));

// Past 2^53 a number stops counting. No loop says that this one stays below.
function past(list: Sale[], from: number): number {
  let count = from;
  for (const one of list) if (one.id >= 0) count++;
  return count;
}
console.log(past(sales, 2 ** 53 - 3), past(sales, 0.5), past(sales, -0), past(sales, NaN));

// The same with a start written in the source.
function by_the_limit(list: Sale[]): number {
  let count = 9007199254740990;
  for (const one of list) if (one.id >= 0) count++;
  return count;
}
console.log(by_the_limit(sales));

// Lists in lists, a few turns in many, and an index that goes down.
function nested(list: Sale[]): number[] {
  let all = 0;
  let few = 0;
  let back = 0;
  for (const one of list) {
    for (const tag of one.tags) if (tag === "b") all++;
    for (let k = 0; k < 3; k++) if (one.tags[k] === "a") few += 2;
  }
  for (let i = list.length - 1; i >= 0; i -= 3) if (list[i].paid) back++;
  return [all, few, back];
}
console.log(nested(sales).join());

// Seen by a closure, and by code without types.
function watched(list: Sale[]): string {
  let count = 0;
  const told: unknown[] = [];
  const now = (): number => count;
  let own = 0;
  for (const one of list) {
    if (one.paid) { count++; own++; }
    told.push(own);
  }
  return `${now()} ${typeof told[3]} ${JSON.stringify(told.slice(0, 5))} ${own === count}`;
}
console.log(watched(sales));
