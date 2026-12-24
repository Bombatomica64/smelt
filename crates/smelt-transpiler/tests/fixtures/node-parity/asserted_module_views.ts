interface Opts { name: string; size: number; tags: string[] }
const raw: unknown = { name: "a", size: 1, tags: ["t"], extra: true };
const view = raw as Opts;
const filled = {} as Opts;
export const shared = raw as { name: string };
function label(): string { return view.name + view.size; }
function grow(): void { view.size += 1; view.tags.push("u"); }
function whole(): Opts { return view; }
function isSame(value: unknown): boolean { return value === view; }
function fill(): void { filled.name = "f"; filled.size = 3; filled.tags = []; }
class Reader { read(): string { return shared.name + view.tags.length; } }
const holder = { view, name: view.name };

console.log(label(), view.size);
grow();
console.log(label(), raw);
console.log(isSame(raw), isSame({ ...view }), "extra" in view, view ? "yes" : "no");
fill();
console.log(filled, new Reader().read());
console.log(holder.name, holder.view.size, whole().tags);
const absent: unknown = {};
const empty = absent as Opts;
function first(): string { try { return empty.tags[0]!; } catch (e) { return (e as Error).message; } }
console.log(first(), [1, 2].map((n) => n + view.size));
