"use strict";
// A frame discards the receiver its call was given only when a call it makes
// without supplying one could reach a function that reads `this`. Each line
// calls through a member call (which supplies the receiver) into a frame that
// then makes a plain call, directly, through a callee that needs no discard of
// its own, through a callback, or through an array operation: the reader
// always sees `undefined`.

function whoAmI(this: any): string {
  return this === undefined ? "undefined" : String(this.name);
}

// Reaches the reader through a plain call: it discards.
function relay(): string {
  return whoAmI();
}

// Calls only `relay`, which discards for itself, so it needs no discard.
function viaRelay(): string {
  return relay() + "/" + relay();
}

// Calls a function value it is handed: it may be a reader, so it discards.
function viaCallback(run: () => string): string {
  return run();
}

// Hands a function value to an array operation: it discards.
function viaMap(items: number[], run: (x: number) => string): string {
  return items.map(run).join(",");
}

// Generic over a callable: the type parameter's values may be readers.
function viaGeneric<F extends () => string>(run: F): string {
  return run();
}

// Leaf frames: they make no call at all, so they need no discard.
function double(x: number): number {
  return x * 2;
}
const valueOf = (item: { value: number }): number => item.value;

const host: any = { name: "host", whoAmI, relay, viaRelay, viaCallback, viaMap, viaGeneric, double };

console.log("member call", host.whoAmI());
console.log("relay as a method", host.relay());
console.log("no-discard frame over a discarding callee", host.viaRelay());
console.log("callback reader", host.viaCallback(whoAmI));
console.log(
  "array callback reader",
  host.viaMap([1, 2], function (this: any) {
    return this === undefined ? "undefined" : String(this.name);
  }),
);
console.log("generic callable reader", host.viaGeneric(whoAmI));
console.log("leaf method", host.double(21));
console.log("leaf arrow", [{ value: 1 }, { value: 2 }].map(valueOf).join(","));

// A method that reads its own receiver, calls a leaf, then a reader plainly.
const reader: any = {
  name: "reader",
  run(this: any): string {
    const doubled = double(4);
    return String(doubled) + ":" + whoAmI() + ":" + String(this.name);
  },
};
console.log("plain call after a leaf", reader.run());
