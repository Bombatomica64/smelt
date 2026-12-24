// A getter of a module constant runs on every read, with the constant as
// `this`, wherever the literal stands: at the top, inside another constant, in
// a list, or stored through its name.
let runs = 0;
const tick = { n: 0, get next(): number { runs += 1; return this.n + runs; } };
function ticks(): number { return tick.next + tick.next; }
tick.n = 10;
console.log(ticks(), tick.next, runs);

const conf = {
  size: { w: 3, get area(): number { return this.w * 2; } },
  other: { w: 1, area: 9 },
};
function size() { return conf.size; }
size().w = 10;
console.log(conf.size.area, size().area, size() === conf.size);

const shapes = [
  { w: 3, get area(): number { return this.w * 2; } },
  { w: 4, get area(): number { return this.w * 3; } },
];
function at(index: number) { return shapes[index]!; }
at(0).w = 10;
console.log(shapes[0]!.area, at(1).area, at(0) === shapes[0]);

const shape = { w: 3, get area(): number { return this.w * 2; } };
const outer = { a: shape, b: { w: 1, area: 9 } };
function first() { return outer.a; }
shape.w = 10;
console.log(first().area, outer.a.area, first() === shape);
first().w = 20;
console.log(shape.area, outer.a.area);
