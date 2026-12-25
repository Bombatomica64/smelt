// A record seen as a type through another one, below a property.
interface Near { near: number }
interface Both { near: number; deep?: number }
interface Only { deep?: number }
interface HoldNear { a: { b: Near } }
interface HoldBoth { a: { b: Both } }
interface HoldOnly { a: { b: Only } }
const near: HoldNear = { a: { b: { near: 1 } } };
const both: HoldBoth = near;
const only: HoldOnly = both;
console.log(only.a.b === near.a.b, only.a.b.deep, "deep" in only.a.b, only.a === near.a);
only.a.b.deep = 7;
console.log(both.a.b.deep, near, "deep" in near.a.b);
both.a.b.near = 3;
console.log(near.a.b.near, only);

class Clock { constructor(public ticks: number) {} label(): string { return "clock " + this.ticks; } }
interface Ticking { ticks: number; label(): string }
interface Labelled { label(): string }
interface HoldClock { part: Clock }
interface HoldTicking { part: Ticking }
interface HoldLabelled { part: Labelled }
const clock: HoldClock = { part: new Clock(1) };
const ticking: HoldTicking = clock;
const labelled: HoldLabelled = ticking;
clock.part.ticks = 5;
console.log(labelled.part.label(), ticking.part.ticks, ticking.part === clock.part);
ticking.part.ticks += 1;
console.log(clock.part.label(), labelled.part.label());

// The object comes from text, and the middle type requires what the last one reads.
interface Leaf { deep: number | undefined; near: number }
interface Text { a: { b: Leaf } }
interface Tail { deep: number | undefined }
interface Seen { a: { b: Tail } }
const five = (near as Text).a.b;
console.log(five.near);
const again: Seen = JSON.parse('{"a":{"b":{"near":2,"deep":4}}}') as Text;
console.log(again.a.b.deep, Object.keys(again.a.b));
