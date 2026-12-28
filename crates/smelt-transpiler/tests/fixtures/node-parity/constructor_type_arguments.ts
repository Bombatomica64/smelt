// The arguments of a constructor type bind to the constructor's parameters by position.
interface Shape { describe(): string }
type Numbers = new (...args: number[]) => Shape;
type Anys = new (...args: any[]) => Shape;
type Unknowns = new (...args: unknown[]) => Shape;
type FixedRest = new (side: number, ...more: number[]) => Shape;
type Fixed = new (side: number, other: number) => Shape;
type One = new (side: number) => Shape;

const numbers = (c: Numbers, ...list: number[]): string => new c(...list).describe();
const pair = (c: Numbers): string => `${new c().describe()} ${new c(3).describe()} ${new c(3, 4).describe()} ${new c(3, 4, 5).describe()}`;
const anys = (c: Anys): string => `${new c(3).describe()} ${new c(3, 4).describe()} ${new c(3, undefined, 5).describe()}`;
const fixedRest = (c: FixedRest): string => `${new c(3).describe()} ${new c(3, 4).describe()} ${new c(3, 4, 5).describe()}`;
const fixed = (c: Fixed): string => new c(3, 4).describe();
const one = (c: One): string => new c(3).describe();

function makeBox(tag: string) {
  class Box implements Shape {
    constructor(public side: number, public other: number = 7) {}
    describe(): string { return `${tag}:${this.side}:${this.other}`; }
  }
  return Box;
}
function makeSum(tag: string) {
  class Sum implements Shape {
    items: number[];
    constructor(...items: number[]) { this.items = items; }
    describe(): string { return `${tag}+${this.items.join("+")}`; }
  }
  return Sum;
}
function makeBoth(tag: string) {
  class Both implements Shape {
    items: number[];
    constructor(public first: number, public second: number = 9, ...items: number[]) { this.items = items; }
    describe(): string { return `${tag}|${this.first}|${this.second}|${this.items.length}`; }
  }
  return Both;
}
function makeNone(tag: string) {
  class None implements Shape { describe(): string { return `${tag}.`; } }
  return None;
}
function makeErased(tag: string) {
  class Erased implements Shape {
    constructor(public value: unknown, public next?: unknown) {}
    describe(): string { return `${tag}?${String(this.value)}?${String(this.next)}`; }
  }
  return Erased;
}
class Box implements Shape {
  constructor(public side: number, public other: number = 7) {}
  describe(): string { return `m:${this.side}:${this.other}`; }
}
class Sum implements Shape {
  items: number[];
  constructor(...items: number[]) { this.items = items; }
  describe(): string { return `m+${this.items.join("+")}`; }
}
class Both implements Shape {
  items: number[];
  constructor(public first: number, public second: number = 9, ...items: number[]) { this.items = items; }
  describe(): string { return `m|${this.first}|${this.second}|${this.items.length}`; }
}
class None implements Shape { describe(): string { return "m."; } }
class Erased implements Shape {
  constructor(public value: unknown, public next?: unknown) {}
  describe(): string { return `m?${String(this.value)}?${String(this.next)}`; }
}
const unknowns = (c: Unknowns): string => `${new c("x").describe()} ${new c(1, true).describe()}`;
console.log(pair(makeBox("a")), "/", pair(Box));
console.log(pair(makeSum("a")), "/", pair(Sum));
console.log(pair(makeBoth("a")), "/", pair(Both));
console.log(pair(makeNone("a")), "/", pair(None));
console.log(numbers(makeBoth("a"), 1, 2, 3, 4), "/", numbers(Both, 1, 2, 3, 4));
console.log(anys(makeBox("a")), "/", anys(Box));
console.log(anys(makeSum("a")), "/", anys(Sum));
console.log(anys(makeBoth("a")), "/", anys(Both));
console.log(unknowns(makeErased("a")), "/", unknowns(Erased));
console.log(fixedRest(makeBox("a")), "/", fixedRest(Box));
console.log(fixedRest(makeSum("a")), "/", fixedRest(Sum));
console.log(fixedRest(makeBoth("a")), "/", fixedRest(Both));
console.log(fixed(makeSum("a")), fixed(makeBoth("a")), fixed(makeNone("a")), "/", fixed(Sum), fixed(Both), fixed(None));
console.log(one(makeBox("a")), one(makeSum("a")), one(makeBoth("a")), "/", one(Box), one(Sum), one(Both));

// The same classes read from an object that holds several.
const held = { Box: makeBox("h"), Sum: makeSum("h"), Both: makeBoth("h"), None: makeNone("h") };
function several(tag: string) {
  class First { constructor(public side: number, public other: number = 7) {} describe(): string { return `${tag}:${this.side}:${this.other}`; } }
  class Second { items: number[]; constructor(...items: number[]) { this.items = items; } describe(): string { return `${tag}+${this.items.join("+")}`; } }
  return { First, Second };
}
const two = several("s");
console.log(numbers(held.Box, 3), numbers(held.Sum, 1, 2, 3), numbers(held.Both, 1, 2, 3), anys(held.None));
console.log(numbers(two.First, 3), numbers(two.First, 3, 4), numbers(two.Second, 1, 2, 3), pair(two.Second), fixedRest(two.Second), one(two.Second));

// A built-in error, and classes that inherit its constructor or call it.
type Fails = new (...args: any[]) => Error;
type FailsWith = new (message: string) => Error;
const fail = (c: Fails): string => new c("bad", 1).message;
const failWith = (c: FailsWith): string => new c("worse").message;
class Mine extends Error {}
class Coded extends Error { constructor(message: string, public code: number = 5) { super(message + code); } }
console.log(fail(TypeError), failWith(RangeError), fail(Mine), failWith(Mine), fail(Coded), failWith(Coded));
