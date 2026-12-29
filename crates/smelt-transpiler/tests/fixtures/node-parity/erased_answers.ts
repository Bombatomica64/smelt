type Num = (value: number) => number;
type Loose = (...args: any[]) => any;
const same = <T>(value: T): T => value;
const call = (fn: Loose, ...args: any[]): any => fn(...args);
let asked = 0;
function noted(): Num { asked += 1; return same; }
function pure(): Num { return same; }
function refused(flag: boolean): Num { if (flag) throw new Error("refused"); return same; }
class Maker { made = 0; make(): Num { this.made += 1; return same; } }
const list = [noted(), pure()] as any[];
console.log(list[0]("a"), list[1]("b"), asked);
const all: any[] = [noted(), noted()];
console.log(all.length, asked, call(noted(), "c"), asked);
try { const bad: any[] = [refused(true)]; console.log("not", bad.length); } catch (error) { console.log((error as Error).message); }
try { call(refused(true), 1); console.log("not"); } catch (error) { console.log((error as Error).message); }
const maker = new Maker();
const more: any[] = [maker.make(), 1];
console.log(more[0]("d"), call(maker.make(), "e"), maker.made);
