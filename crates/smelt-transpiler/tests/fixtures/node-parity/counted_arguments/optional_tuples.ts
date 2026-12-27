function t(...args: [a: number, b?: string]): string {
  return `${args.length}|${args[0]}|${args[1]}|${1 in args}`;
}
console.log(t(1));
console.log(t(1, undefined));
console.log(t(1, "x"));
const p: [number, string?] = [3];
const q: [number, string?] = [3, undefined];
console.log(p.length, q.length);
console.log(t(...p));
console.log(t(...q));
const h = t;
console.log(h(1), h(1, undefined), h.length);
console.log(t.apply(null, [1]), t.call(null, 1, undefined));
console.log(JSON.stringify([p.length, q.length]));
export {};
