import { Kept, Lost, Later, type Outcome } from "./outcomes.ts";
class Up { constructor(public from: number) {} *items(): Generator<number, string, unknown> { yield this.from; yield this.from + 1; return "up"; } async *later(): AsyncGenerator<number, string, unknown> { yield this.from; return "later up"; } }
class Down { constructor(public from: number) {} *items(): Generator<number, string, unknown> { yield this.from; yield this.from - 1; return "down"; } async *later(): AsyncGenerator<number, string, unknown> { yield -this.from; return "later down"; } }
function listed(x: Up | Down): string { return [...x.items()].join("+"); }
function stepped(x: Up | Down): string { const it = x.items(); return `${it.next().value} ${it.next().value} ${it.next().value} ${it.next().done}`; }
function* both(x: Up | Down): Generator<number, string, unknown> { const end = yield* x.items(); return end + "!"; }
async function awaited(x: Up | Down): Promise<string> { let text = ""; const it = x.later(); let step = await it.next(); while (!step.done) { text += `${step.value};`; step = await it.next(); } return text; }
async function resumed(x: Up | Down): Promise<string> { const it = x.later(); return `${(await it.next()).value} ${(await it.next()).value}`; }
function outcome(good: boolean): Outcome<number> { return good ? new Kept(5) : new Lost(6); }
async function main(): Promise<void> {
  for (const x of [new Up(1), new Down(9)]) {
    console.log(listed(x), stepped(x), [...both(x)].join(), await awaited(x), await resumed(x));
  }
  for (const good of [true, false]) {
    const steps = new Later<number>(Promise.resolve(outcome(good))).unwrap();
    const first = await steps.next(); const second = await steps.next();
    console.log(first.done, first.value, second.done, second.value);
  }
}
main();
