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
interface HasMaybe {
  q?: P;
}
interface HasList {
  l?: number[];
}
class Maybe {
  point: P = { x: 1, tags: [] };
  list = [1];
  sets = 0;
  get q(): P | undefined {
    return this.point;
  }
  set q(v: P | undefined) {
    this.sets += 1;
  }
  get l(): number[] | undefined {
    return this.list;
  }
}
const change = (m: HasMaybe, l: HasList): string => {
  m.q!.x = 8;
  m.q!.tags.push("b");
  l.l!.push(2);
  l.l![0] = 7;
  return `${m.q!.x} ${m.q!.tags.join()} ${l.l!.join()}`;
};
const maybe = new Maybe();
console.log(change(maybe, maybe), maybe.point.x, maybe.list.join(), maybe.sets);
console.log(change({ q: { x: 1, tags: [] } }, { l: [0] }));
const pairs: HasT = {
  get t(): [number, number] {
    return [1, 2];
  },
};
pairs.t[0] = 9;
console.log(pairs.t[0]);
const pair: HasT = { t: [1, 2] };
pair.t[0] = 9;
console.log(pair.t[0]);
