// A field of a literal takes a value as an argument does. Node hands `undefined` on; Smelt
// throws a `TypeError` where a required value is absent, before the fields after it.
interface Part { name: string }
interface Due { at: number; part: Part; after: number }
interface Reply { at: number; body: string; after: number }
const order: string[] = [];
function seen(label: string, n: number): number { order.push(label); return n; }
class Queue {
  dues: Due[] = [];
  push(due: Due): string { this.dues.push(due); return due.part.name; }
  reply(reply: Reply): string { return reply.body; }
}
const queue = new Queue();
function attempt(label: string, run: () => string): void {
  order.length = 0;
  try { console.log(label, run()); } catch (e) { console.log(label, e instanceof TypeError, (e as Error).message); }
  console.log(" ", order.join(), queue.dues.length);
}
function takeReply(reply: Reply): string { return reply.body; }

const parts: Part[] = [];
const byName = new Map<string, Part>();
attempt("pop", () => queue.push({ at: seen("before", 1), part: parts.pop()!, after: seen("after", 2) }));
attempt("local", () => { const part = parts.pop()!; return queue.push({ at: seen("before", 1), part, after: seen("after", 2) }); });
attempt("get", () => queue.push({ at: seen("before", 1), part: byName.get("x")!, after: seen("after", 2) }));
const nothing: unknown = undefined;
attempt("json", () => queue.reply({ at: seen("before", 1), body: JSON.stringify(nothing), after: seen("after", 2) }));
attempt("json function", () => takeReply({ at: seen("before", 1), body: JSON.stringify(nothing), after: seen("after", 2) }));
const draft: { body?: string } = { body: "b" };
function clear(): number { draft.body = undefined; return seen("cleared", 1); }
attempt("emptied", () => {
  if (!draft.body) return "none";
  const at = clear();
  return queue.reply({ at, body: draft.body, after: seen("after", 2) });
});
