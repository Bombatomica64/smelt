// The same accessors through the class itself.
class Trap { ok = true; runs = 0; get value(): number { this.runs++; if (!this.ok) throw new Error("no value"); return this.runs; } set value(v: number) { if (v < 0) throw new RangeError("low " + v); this.runs = v; } }
class Late extends Trap { get value(): number { return super.value + 100; } set value(v: number) { super.value = v * 2; } }
function local(r: Trap): string { try { const v = r.value; return "got " + v; } catch (error) { return (error as Error).message; } finally { console.log("finally"); } }
const trap = new Trap(); console.log(local(trap)); trap.ok = false; console.log(local(trap)); trap.ok = true;
function branch(r: Trap): string { try { if (r.value > 3) return "big"; return "small"; } catch { return "thrown"; } }
console.log(branch(trap), trap.runs);
function set(r: Trap, v: number): string { try { r.value = v; return "set " + r.runs; } catch (error) { return (error as Error).name + " " + (error as Error).message; } }
console.log(set(trap, 5), set(trap, -5), set(new Late(), 5), set(new Late(), -5));
function add(r: Trap): string { try { r.value -= 9; r.value++; return "done " + r.runs; } catch (error) { return (error as Error).message; } }
console.log(add(trap), add(new Late()));
function drop(r: Trap): void { r.value; void r.value; r.ok ? r.value : 0; }
const before = trap.runs; drop(trap); console.log(trap.runs - before);
export {};
