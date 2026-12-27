// A spread or a rest copies the properties of an object, and shares the lists, maps and objects they hold.
export {};

{
  class SharedParts { items: number[] = [1]; meta: { n: number } = { n: 1 }; map = new Map([["a", 1]]); }
  const p = new SharedParts();
  const c = { ...p };
  c.items.push(2); c.meta.n = 5; c.map.set("b", 2);
  console.log(p.items, p.meta, p.map);
  const pa: any = p;
  const d = { ...pa };
  d.items.push(3); d.meta.n = 6;
  console.log(p.items, p.meta);
}

{
  class SharedStack<T> { items: T[] = []; push(v: T): this { this.items.push(v); return this; } }
  const st = new SharedStack<number>().push(1);
  const cp = { ...st };
  cp.items.push(3);
  console.log(cp, st);
  const sa: any = st;
  sa.items.push(4);
  const ca = { ...sa };
  ca.items.push(5);
  const { ...r } = st;
  r.items.push(6);
  console.log(st);
}

{
  const frozen: any = Object.freeze({ a: 1, inner: { b: 2 }, list: [1] });
  const thawed: any = { ...frozen };
  thawed.a = 5; thawed.inner.b = 7; thawed.list.push(2);
  console.log(thawed, frozen);
  frozen.inner.b = 8;
  console.log(thawed, frozen);
  const plain: any = { a: 1, inner: { b: 2 }, list: [1] };
  const copy: any = { ...plain };
  copy.inner.b = 7; copy.list.push(2);
  console.log(plain);
  const typed = Object.freeze({ inner: { b: 2 }, list: [1] });
  const tcopy = { ...typed };
  tcopy.inner.b = 9; tcopy.list.push(3);
  console.log(typed, tcopy);
}
