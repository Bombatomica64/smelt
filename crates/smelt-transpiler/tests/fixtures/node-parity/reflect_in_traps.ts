// A trap that hands on its receiver reads and writes the target.
const log: string[] = [];
const target: any = {
  a: 1,
  get twice(): number {
    return this.a * 2;
  },
};
const p: any = new Proxy(target, {
  get: (t: any, k: any, r: any): any => {
    log.push("get " + String(k));
    return Reflect.get(t, k, r);
  },
  set: (t: any, k: any, v: any, r: any): boolean => {
    log.push("set " + String(k));
    return Reflect.set(t, k, v, r);
  },
});
console.log(p.a, p.twice);
p.a = 5;
p.b = 6;
console.log(target.a, target.b);
console.log(p.b);
console.log(log.join());
const q: any = new Proxy(target, {
  get: (t: any, k: string) => Reflect.get(t, k),
  set: (t: any, k: string, v: any) => Reflect.set(t, k, v),
});
q.a = 9;
console.log(q.a, target.a, Reflect.set(q, "a", 10), target.a);
