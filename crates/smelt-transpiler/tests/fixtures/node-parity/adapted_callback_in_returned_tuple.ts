function counter<T>(v: T): [() => T, (n: T) => void] {
  const held = [v];
  return [() => held[0], (n: T) => { held[0] = n; }];
}
const [g, p] = counter(1);
p(7);
console.log(g());
const h: { put: (n: string) => void; get: () => string } = (() => { const [a, b] = counter("a"); return { put: b, get: a }; })();
h.put("z");
console.log(h.get());
