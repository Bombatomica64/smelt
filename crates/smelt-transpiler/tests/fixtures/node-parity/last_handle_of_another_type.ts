// A closure kept after the last handle on its object, which was seen as another type.
interface Slim { x: number }
class C { x: number; f: () => number; constructor(x: number) { this.x = x; this.f = () => this.x + 1; } bump(): void { this.x += 1; } }
let slot: Slim | undefined;
function viaView(): () => number { const c = new C(3); c.bump(); const f = c.f; slot = c; return f; }
function setView(): void { slot!.x = 9; }
function dropView(): void { slot = undefined; }
const h = viaView();
setView();
dropView();
console.log("view", h());
class A { x: number; constructor(x: number) { this.x = x; } bump(): void { this.x += 1; } }
class B extends A { f: () => number; constructor(x: number) { super(x); this.f = () => this.x + 1; } }
let base: A | undefined;
function viaBase(): () => number { const b = new B(1); b.bump(); base = b; return b.f; }
function setBase(): void { base!.x = 20; }
function dropBase(): void { base = undefined; }
const k = viaBase();
setBase();
dropBase();
console.log("base", k());
export {};
