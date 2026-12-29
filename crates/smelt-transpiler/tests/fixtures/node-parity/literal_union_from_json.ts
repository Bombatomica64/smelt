// A record of a union that comes in as JSON with the text of another one. Node does not
// look; the generated program refuses it where it is parsed.
interface Dot { kind: "dot"; x: number }
interface Line { kind: "line"; from: Dot; length: number }
type Mark = Dot | Line;
function name(mark: Mark): string { return mark.kind; }
export function read(text: string): string {
  try { const dot = JSON.parse(text) as Dot; const kind: Dot["kind"] = dot.kind; return name(dot) + " " + kind; }
  catch (error) { return error instanceof Error ? "refused" : "?"; }
}
console.log(read('{"kind":"dot","x":1}'));
console.log(read('{"kind":"line","x":1}'));
console.log(read('{"kind":"other","x":1}'));
const line: Line = { kind: "line", from: { kind: "dot", x: 1 }, length: 2 };
console.log(name(line), name(line.from), line);
