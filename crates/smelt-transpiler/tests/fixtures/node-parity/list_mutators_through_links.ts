// Each mutator through a cast, and through a generic whose `T` stays erased.
function show(op: string, xs: number[]): void {
  console.log(op, xs.length, xs.join());
}
const nums: number[] = [3, 1, 2];
(nums as unknown[]).push(7);
show("push", nums);
(nums as unknown[]).push(...nums);
show("push spread", nums);
(nums as unknown[]).pop();
show("pop", nums);
(nums as unknown[]).shift();
show("shift", nums);
(nums as unknown[]).splice(1, 1, 8 as unknown, ...(nums as unknown[]));
show("splice", nums);
(nums as unknown[]).reverse();
show("reverse", nums);
(nums as unknown[]).sort();
show("sort", nums);
(nums as unknown[]).sort((a, b) => (b as number) - (a as number) + 0 * nums.length);
show("sort reading", nums);
(nums as unknown[]).copyWithin(0, 2);
show("copyWithin", nums);
(nums as unknown[]).fill(nums[1] as unknown, 0, 1);
show("fill", nums);
(nums as unknown[])[0] = nums[2];
show("index", nums);
(nums as unknown[]).length = 3;
show("length", nums);
const view = nums as unknown[];
view.unshift(9 as unknown, nums[0] as unknown);
show("unshift", nums);
const both = view.concat(nums);
console.log("concat", both.length, nums.length);

function each<T>(xs: T[], x: T, compare: (a: T, b: T) => number): void {
  const say = (op: string): void => console.log(op, xs.length, xs.join());
  xs.push(x);
  say("push");
  xs.push(...xs);
  say("push spread");
  xs.pop();
  say("pop");
  xs.shift();
  say("shift");
  xs.splice(1, 1, x, ...xs);
  say("splice");
  xs.reverse();
  say("reverse");
  xs.sort(compare);
  say("sort");
  xs.copyWithin(0, 2);
  say("copyWithin");
  xs.fill(xs[1], 0, 1);
  say("fill");
  xs[0] = xs[2];
  say("index");
  xs.length = 3;
  say("length");
  xs.unshift(x, xs[0]);
  say("unshift");
}
const typed: number[] = [3, 1, 2];
each(typed, 7, (a, b) => a - b + 0 * typed.length);
show("typed", typed);
const words: string[] = ["c", "a", "b"];
each(words, "d", (a, b) => (words.includes(a) && a < b ? -1 : 1));
console.log(words.join());

// The list itself, with no cast and no link.
const own: number[] = [2, 1];
own.splice(1, 0, ...own);
own.splice(0, 1, own.length, ...own);
own.push(...own);
own.unshift(own[0], own[1]);
own.sort((a, b) => (own.indexOf(a) - own.indexOf(b)) * 0 + a - b);
show("own", own);
let seen = 0;
own.sort((a, b) => {
  seen = own[0];
  return b - a;
});
console.log(seen, own.join());

// Every argument is read before the list changes.
const args: number[] = [4, 2];
args.push(args[args.length - 1], args.length, args.length);
console.log(args.join());
args.unshift(args[0], args[1], args.length);
console.log(args.join());
args.splice(0, 1, args[0], args[args.length - 1], args.length);
console.log(args.join());
const texts: string[] = ["a", "b"];
texts.push("n", texts[texts.length - 1]);
texts.unshift("m", texts[0]);
console.log(texts.join());

// An `unknown[]` parameter the callee mutates.
function grow(xs: unknown[]): void {
  xs.push(...xs);
  xs[xs.length] = xs[0];
}
const handed: number[] = [1, 2];
grow(handed);
handed.push(handed[0]);
grow(handed as unknown[]);
console.log(handed.join());

// A comparator that reads the list under another name, and in a closure body.
function outer(base: number[]): string {
  const run = (extra: number[]): string => {
    const xs = [...base, ...extra];
    let seen = "";
    xs.sort((a, b) => { seen = xs.join(); return a - b; });
    return seen + "|" + xs.join() + "|" + extra.slice().sort((a, b) => b - a + 0 * extra.length).join();
  };
  const ys = base.slice();
  const zs = ys;
  ys.sort((a, b) => zs.length * (a - b));
  return run([3, 1]) + ys.join();
}
console.log(outer([9, 5]));

// A comparator that reads no list sorts in place.
function ascending(items: number[]): void {
  items.sort((a, b) => a - b);
}
const plain: number[] = [3, 1, 2];
ascending(plain);
console.log(plain.join());
