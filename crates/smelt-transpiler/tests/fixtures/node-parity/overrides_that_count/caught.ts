type Log = (text: string, times?: number) => void;
class Out { log: Log = (text, times) => { console.log("plain", text, times); }; }
function noisy(...all: any[]) { if (all.length > 5) throw new Error("many"); console.log("noisy", all.length); }
const o = new Out();
o.log("a");
o.log = noisy;
o.log("a"); o.log("a", undefined);
function safe(x: Out): string { try { x.log("s"); return "ok"; } catch (e) { return "bad " + (e as Error).message; } }
console.log(safe(o));
class Boom extends Out { tries(): number { try { this.log("t"); return 1; } catch { return 2; } } }
const b = new Boom(); b.log = (...all: any[]) => { throw new Error("n" + all.length); };
console.log(safe(b), b.tries());
class Base { get(text: string, times?: number): number { return times ?? -1; } }
class Kid extends Base { override get(...all: any[]): number { if (all.length === 0) throw new Error("none"); return all.length; } }
function tryGet(x: Base): number { try { return x.get("k"); } catch { return 0; } }
console.log(tryGet(new Base()), tryGet(new Kid()));
const fs = [() => new Kid().get("a"), () => (new Kid() as Base).get("a")];
console.log(fs.map(f => f()).join());
export {};
