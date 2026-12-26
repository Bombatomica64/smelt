// A callback that takes the bound and one that takes the type itself.
class An {
  n = 1;
  grow(): void { this.n++; }
}
class Dog extends An {
  bark(): string { return "w" + this.n; }
}
function run<D extends An>(f: (v: D) => D, v: D): D {
  const d = f(v);
  d.grow();
  return d;
}
function only<D extends An>(n: number, f: (v: D) => D, g: () => D): D {
  const d = f(g());
  d.grow();
  return d;
}
const rex = new Dog();
const up = (v: An): Dog => { v.grow(); return rex; };
const same = (v: Dog): Dog => v;
console.log(run(up, rex).bark(), run(same, rex).bark());
console.log(only(1, up, () => rex).bark(), only(1, same, () => rex).bark());
// Only the callback names the type, and names two.
function keep<D extends An>(f: (v: D) => D): (v: D) => D {
  return (v) => { const d = f(v); d.grow(); return d; };
}
console.log(keep(up)(rex).bark(), keep(same)(rex).bark());
