// A union that only some of the objects of a union have.
type Pace = "brisk" | "calm";
interface Paid { kind: "paid"; pace: Pace; n: number }
interface Sent { kind: "sent"; to: string }
interface Held { kind: "held"; pace?: Pace }
type Event = Paid | Sent | Held;
function told(event: Event): string {
  if (event.kind === "sent") return event.to;
  const both: Paid | Held = event;
  return both.kind === "paid" ? both.pace + both.n : (both.pace ?? "-");
}
const events: Event[] = [{ kind: "paid", pace: "calm", n: 1 }, { kind: "sent", to: "x" }, { kind: "held" }];
events.push({ kind: "held", pace: "brisk" });
console.log(events.map(told), JSON.stringify(events));
class Plain { constructor(public r: number) {} }
class Tinted extends Plain { constructor(public tint: "rose" | "teal") { super(3); } }
class Label { constructor(public text: string) {} }
type Drawn = Plain | Tinted | Label;
function drawn(one: Drawn): string {
  if (one instanceof Tinted) return one.tint;
  return one instanceof Label ? one.text : String(one.r);
}
console.log(([new Tinted("rose"), new Plain(2), new Label("teal")] as Drawn[]).map(drawn));
const plains: Plain[] = [new Tinted("teal"), new Plain(9)];
console.log(plains.map((one) => (one instanceof Tinted ? one.tint : one.r)));
type Result = { ok: true; level: "hi" | "lo" } | { ok: false; error: string };
function made(n: number): Result {
  if (n > 1) return { ok: true, level: n > 2 ? "hi" : "lo" };
  return { ok: false, error: "e" + n };
}
for (const n of [1, 2, 3]) {
  const result = made(n);
  console.log(result.ok ? result.level : result.error);
}
