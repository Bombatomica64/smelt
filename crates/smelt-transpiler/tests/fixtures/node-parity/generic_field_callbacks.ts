// A callback that returns the state it is given may write into it. Held in a
// field whose declared type is the record's own type parameter, it still does.
type State = { count: number; names: string[] };
type Step = (state: State, name: string) => [State, number];
type Holder<F> = { on: F };

function direct(on: Step, state: State): number {
  const [, size] = on(state, "direct");
  return size;
}
function named(holder: { on: Step }, state: State): number {
  const [, size] = holder.on(state, "named");
  return size;
}
function generic(holder: Holder<Step>, state: State): number {
  const [, size] = holder.on(state, "generic");
  return size;
}
function twice(holder: Holder<Step>, state: State): number {
  return generic(holder, state) + generic(holder, state);
}
const step: Step = (state, name) => {
  state.count += 1;
  state.names.push(name);
  return [state, state.names.length];
};
const state: State = { count: 0, names: [] };
console.log(direct(step, state), state.count, state.names.join());
console.log(named({ on: step }, state), state.count, state.names.join());
console.log(generic({ on: step }, state), state.count, state.names.join());
console.log(twice({ on: step }, state), state.count, state.names.join());

type Push = (items: number[], next: number) => [number[], number];
function pushed(holder: Holder<Push>, items: number[]): number {
  const [, size] = holder.on(items, items.length);
  return size;
}
const items = [7];
console.log(pushed({ on: (all, next) => { all.push(next); return [all, all.length]; } }, items), items.join());

function open<T>(holder: Holder<(items: T[]) => [T[], number]>, items: T[]): number {
  const [, size] = holder.on(items);
  return size;
}
const texts = ["x"];
console.log(open({ on: (all) => { all.push(all[0]); return [all, all.length]; } }, texts), texts.join());

class Box<F> {
  constructor(public on: F) {}
}
function boxed(box: Box<Push>, items: number[]): number {
  const [, size] = box.on(items, 5);
  return size;
}
console.log(boxed(new Box<Push>((all, next) => { all.push(next); return [all, all.length]; }), items), items.join());

type Entries = (seen: Set<string>) => [Set<string>, number];
function added(holder: Holder<Entries>, seen: Set<string>): number {
  const [, size] = holder.on(seen);
  return size;
}
const seen = new Set<string>();
console.log(added({ on: (all) => { all.add("a"); return [all, all.size]; } }, seen), [...seen].join());

// A field another type gives its function is one of that type.
class Pusher extends Box<Push> {
  apply(into: number[]): number {
    const [, size] = this.on(into, 1);
    return size;
  }
}
interface Tagged extends Holder<Push> {
  tag: string;
}
function tagged(holder: Tagged, into: number[]): number {
  const [, size] = holder.on(into, 3);
  return size;
}
const push: Push = (all, next) => { all.push(next); return [all, all.length]; };
const more: number[] = [];
const pusher = new Pusher(push);
console.log(pusher.apply(more), boxed(pusher, more), tagged({ on: push, tag: "t" }, more), more.join());
