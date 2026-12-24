// A value changed in place is not a write of its property.
export {};
interface P {
  x: number;
  tags: string[];
}
interface HasT {
  t: [number, number];
}
interface HasP {
  p: P;
}
interface HasO {
  o: { a?: number } | undefined;
}
class C {
  pair: [number, number] = [1, 2];
  point: P = { x: 1, tags: [] };
  sets: string[] = [];
  get t(): [number, number] {
    this.sets.push("get t");
    return this.pair;
  }
  set t(v: [number, number]) {
    this.sets.push("set t");
    this.pair = v;
  }
  get p(): P {
    this.sets.push("get p");
    return this.point;
  }
  set p(v: P) {
    this.sets.push("set p");
    this.point = v;
  }
}
class Fresh {
  reads = 0;
  get t(): [number, number] {
    this.reads += 1;
    return [this.reads, 0];
  }
  get p(): P {
    return { x: 1, tags: ["fresh"] };
  }
}
const poke = (h: HasP): number => {
  h.p.x += 40;
  h.p.tags.push("a");
  return h.p.x;
};
const c = new C();
console.log(poke(c), c.point.x, c.point.tags.join(), c.sets.join());
console.log(poke(new Fresh()));
const plain: HasP = { p: { x: 2, tags: [] } };
console.log(poke(plain), plain.p.x, plain.p.tags.join());
const later: HasO = {
  get o() {
    return undefined;
  },
};
console.log(later.o?.a);
c.p.x = 3;
console.log(c.point.x, c.sets.length);
const g: HasT = new Fresh();
console.log(g.t[0], g.t[0], g.t[1]);
const s: HasT = c;
s.t = [7, 8];
console.log(s.t.join(), c.pair[0], c.sets.join());
