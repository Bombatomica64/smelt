type Listener<T> = (value: T) => void;
class Bus<T> {
  listeners: Listener<T>[] = [];
  byName: Record<string, Listener<T>> = {};
  keyed = new Map<string, (value: T, at: number) => T>();
  ways = new Set<(value: T) => boolean>();
  constructor(public last: T) {}
  on(listener: Listener<T>): () => void { this.listeners.push(listener); return () => { this.listeners = this.listeners.filter((one) => one !== listener); }; }
  emit(value: T): void { this.last = value; for (const listener of this.listeners) listener(value); for (const name of Object.keys(this.byName)) this.byName[name](value); }
  adder(): (value: T) => T { return (value) => { const before = this.last; this.emit(value); return before; }; }
  each(all: Listener<T>[]): void { for (const one of all) one(this.last); }
}
class Texts extends Bus<string> { loud(): void { this.listeners.push((text) => console.log("loud", text.toUpperCase())); } }
interface Point { x: number; y: number }
const seen: number[] = [];
const bus = new Bus<number>(0);
const first: Listener<number> = (value) => { seen.push(value); };
const off = bus.on(first);
bus.listeners.push((value) => { seen.push(value * 10); });
bus.byName["sum"] = (value) => { seen.push(value + 0.5); };
bus.keyed.set("twice", (value, at) => value * 2 + at);
bus.ways.add((value) => value > 2);
bus.emit(3); off(); bus.emit(4);
console.log(seen, bus.listeners.length, bus.listeners[0] === first, bus.keyed.get("twice")!(4, 1), [...bus.ways].map((way) => way(3)));
bus.listeners[0](7); bus.byName.sum(8);
const add = bus.adder(); console.log(add(9), add(10), seen.length);
const others: ((value: number) => void)[] = [first, (value) => { seen.push(-value); }];
bus.each(others); bus.listeners = others; others.push(first); bus.emit(1); console.log(seen, bus.listeners === others);
const [head, ...tail] = bus.listeners; head(5); tail.forEach((one) => one(6)); console.log(seen.length, tail.length);
const texts = new Texts("t"); texts.loud(); texts.listeners.push((text) => console.log("own", text.length)); texts.emit("word"); console.log(texts.adder()("next"), texts.last);
const points = new Bus<Point>({ x: 1, y: 2 }); points.on((point) => { point.x += 1; }); points.listeners[0](points.last); points.emit(points.last); console.log(points.last.x);
const plain: (value: number) => number = (value) => value + 1; console.log([1, 2].map(plain), [3, 1, 2].sort((a, b) => a - b), plain(4));
const wide = new Bus<number | string>("w"); wide.on((value) => { seen.push(String(value).length); }); wide.listeners[0]("abc"); wide.emit(12); console.log(seen.slice(-2));
