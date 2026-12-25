// How often a getter runs: once for each time the source reads the property.
interface Point {
  x: number;
  tags: string[];
}
class Counted {
  runs = 0;
  point: Point = { x: 1, tags: [] };
  level = 0;
  get p(): Point {
    this.runs += 1;
    return this.point;
  }
  get pair(): [number, number] {
    this.runs += 1;
    return [1, 2];
  }
  get n(): number {
    this.runs += 1;
    return this.level;
  }
  set n(value: number) {
    this.level = value;
  }
}
interface HasPoint {
  p: Point;
}
interface HasPair {
  pair: [number, number];
}
interface HasLevel {
  n: number;
}
const c = new Counted();
const log: string[] = [];
const ran = (name: string): void => {
  log.push(`${name} ${c.runs}`);
  c.runs = 0;
};
const show = (title: string): void => {
  console.log(title, log.join(", "));
  log.length = 0;
};

const point = (h: HasPoint): number => {
  h.p.x = 2;
  ran("set");
  h.p.x += 2;
  ran("add");
  h.p.x++;
  ran("increment");
  const before = h.p.x--;
  ran("old value");
  h.p.tags.push("a");
  ran("push");
  h.p.tags[0] += "z";
  ran("add to an element");
  h.p.tags[1] ??= "b";
  ran("absent element");
  h.p.tags.length = 0;
  ran("length");
  return before;
};
console.log(point(c));
show("interface");
c.p.x = 2;
ran("set");
c.p.x += 2;
ran("add");
c.p.x++;
ran("increment");
const old = c.p.x--;
ran("old value");
c.p.tags.push("a");
ran("push");
c.p.tags[0] += "z";
ran("add to an element");
show("class");
console.log(old, c.point.x, c.point.tags);

const pair = (h: HasPair): string => {
  const text = h.pair.join();
  ran("join");
  const [a, b] = h.pair;
  ran("destructure");
  return `${text} ${a} ${b}`;
};
console.log(pair(c));
show("interface");
console.log(c.pair.join());
ran("join");
show("class");

const level = (h: HasLevel): string => {
  const kept = (h.n ||= 5);
  ran("or");
  const same = (h.n ||= 7);
  ran("or kept");
  h.n &&= 6;
  ran("and");
  h.n ??= 8;
  ran("nullish");
  const truth = h.n ? "yes" : "no";
  ran("condition");
  const old = h.n++;
  ran("old value");
  return `${kept} ${same} ${truth} ${old} ${h.n}`;
};
console.log(level(c));
c.runs = 0;
show("interface");
if (c.n && c.n > 2) {
  ran("two reads");
}
while (c.n > 5) {
  c.n -= 1;
}
ran("loop");
show("class");
