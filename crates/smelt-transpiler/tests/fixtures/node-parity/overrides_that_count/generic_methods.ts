class Base<T> {
  constructor(public v: T) {}
  say<U>(text: U, times?: number): string { return String(text) + String(times); }
  plain(t: T, times?: number): string { return String(t) + String(times); }
}
class Other<T> extends Base<T> {
  override say<U>(...all: any[]): string { return "n" + all.length; }
  override plain(...all: any[]): string { return "p" + all.length; }
}
function run(b: Base<string>) { console.log(b.say("a"), b.say(1, 2), b.plain("x"), b.plain("x", 1)); }
run(new Base("q")); run(new Other("q"));
abstract class Shape { abstract area(scale?: number, by?: string): number; total(): number { return this.area() + this.area(1); } }
class Sq extends Shape { area(...xs: any[]): number { return xs.length; } }
class Named extends Shape { area(scale?: number): number { return scale ?? 50; } }
function tot(s: Shape) { return [s.area(), s.area(undefined), s.area(1, "b"), s.total()].join(); }
console.log(tot(new Sq()), tot(new Named()));
export {};
