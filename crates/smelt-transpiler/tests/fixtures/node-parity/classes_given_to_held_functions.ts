// A class given as a value: a generic one, and one made on each call, to a function a static or a field holds.
type AnyClass = abstract new (...args: any) => object;
const log: string[] = [];
const known: AnyClass[] = [];
function sealed(value: AnyClass): void { known.push(value); }
class Box<T> { held: T[] = []; static { sealed(Box); } put(one: T): number { return this.held.push(one); } }
class Named<T extends string, U = T> { constructor(readonly first: T, readonly second?: U) {} both(): string { return this.first + String(this.second); } }
sealed(Named);
console.log(known.map((one) => one.name).join(), new Box<number>().put(1), new Named("a", "b").both());
function build(value: new (first: string) => { both(): string }): string { return new value("made").both(); }
console.log(build(Named));

function tagged(tag: string) { return (value: AnyClass): void => { log.push(tag + " " + value.name); }; }
function made(tag: string): string {
  class Made { static origin = "in " + tag; static #seen = tagged(tag); static { Made.#seen(Made); } read(): string { return tag; } }
  return new Made().read();
}
function open(tag: string): string {
  class Open { static seen = tagged(tag); static { Open.seen(Open); } read(): string { return tag; } }
  return new Open().read();
}
console.log(made("c"), open("d"), log.join());

// What takes an iterable takes any.
class Sums { #sum = (from: Iterable<number>): number => { let all = 0; for (const one of from) all += one; return all; }; sum = this.#sum; both(): string { return this.#sum(new Set([1, 2])) + " " + this.sum(new Map([[3, 4]]).values()) + " " + this.#sum([5]); } }
console.log(new Sums().both());
