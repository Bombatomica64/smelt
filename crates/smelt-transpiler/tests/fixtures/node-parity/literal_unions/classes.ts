type Mode = "fast" | "slow";
interface Car { mode: Mode; name: string; extra?: Mode }
interface Named { name: string }
class Box {
  mode: Mode = "fast";
  other: Mode;
  constructor(mode: Mode) { this.other = mode; }
  flip(): Mode { this.mode = this.other; return this.mode; }
}
class Big extends Box { size = 1; stop(): void { this.mode = "slow"; } }
function make(mode: Mode): Car { return { mode, name: "x" }; }
function change(car: Car): Car { return { ...car, mode: "slow" }; }
function show(n: Named): void { console.log(n.name, n); }
function toggle(car: Car): void { car.mode = car.mode === "fast" ? "slow" : "fast"; car.extra = car.mode; }
function main(): void {
  const car = make("fast"); const two = change(car); toggle(car); show(car);
  console.log(car.mode, two.mode, two.extra, car.extra, two, JSON.stringify(two));
  const box = new Big("slow"); console.log(box.flip(), box.mode, box); box.stop(); console.log(box.mode === "slow");
  const cars = [car, two, make("slow")]; console.log(cars.filter((c) => c.mode === "slow").length, cars.map((c) => c.mode).join());
  switch (cars[0]!.mode) { case "fast": console.log("F"); break; case "slow": console.log("S"); }
  const { mode, extra = "fast" } = two; console.log(mode, extra);
}
main();
class Base { constructor(readonly name: string, readonly gear: Mode) {} }
class Fixed extends Base { constructor() { super("f", "slow"); } }
class Told extends Base { own: Mode; constructor(gear: Mode) { super("t", gear); this.own = gear; } }
for (const one of [new Fixed(), new Told("fast")]) console.log(one.name, one.gear, one.gear === "slow", one);
class Open { constructor(readonly gear: Mode, readonly next: Mode) {} }
class Wrong extends Open { constructor(text: string) { super("fast", text as Mode); } }
console.log(new Wrong("other").next, new Wrong("slow").gear, new Open("slow", "fast").next);
