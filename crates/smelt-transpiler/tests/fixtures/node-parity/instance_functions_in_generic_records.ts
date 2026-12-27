// An object type filled from an instance calls the function the instance has now, with the instance as `this`.
function shown(this: { held: unknown }): string { return `<${String(this.held)}>`; }
class Gen<T> {
  held: T; read: () => T; show: () => string = shown;
  constructor(v: T) { this.held = v; this.read = () => this.held; }
}
interface Getter<T> { read: () => T; show: () => string; }
function pass<T>(g: Gen<T>): Getter<T> { return g; }
const gen = new Gen(1); const view = pass(gen);
gen.held = 7; console.log(view.read(), gen.show());
gen.read = () => 42; console.log(view.read());
gen.show = () => "new"; console.log(view.show());
