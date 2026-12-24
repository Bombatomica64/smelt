// Lists and tuples of `T | string` in a generic record: what is read from a field is
// the object the record holds, so a write through it is a write to the record.
interface Opts<T> { many: (T | string)[]; pair: [(T | string)[], number]; maybe?: (T | string)[]; run: [(v: T | string) => T | string, number] }
const o: Opts<number> = { many: [1], pair: [[1], 2], run: [(v) => v, 1] };
o.many.push("s"); o.pair[0].push("t"); o.many[0] = 5;
o.maybe = [3]; o.maybe.push("q"); const m = o.maybe; if (m) m[0] = "z";
const held = o.many; held.push(8);
console.log(JSON.stringify(o.many), JSON.stringify(o.pair), JSON.stringify(o.maybe), held === o.many, o.run[0]("r"), o.run[0](2));
o.pair[1] = 9; o.pair[0] = ["n"]; o.run[0] = (v) => "p" + v;
console.log(JSON.stringify(o.pair), o.run[0](3));
