// Members of such an object that may be absent, in a `try` and under `typeof`.
type Part = { partitioned: true; secure: true } | { partitioned?: boolean; secure?: boolean };
type Opts = { domain?: string; path?: string } & Part;
function domain(o: Opts): string {
  try { return String(o.domain); } catch (e) { return "caught " + (e as Error).message; }
}
function pick<T, K extends keyof T>(v: T, k: K): string {
  try { return String(v[k]); } catch (e) { return "caught " + (e as Error).message; }
}
function part(p: Part): string {
  try { return String(p.secure); } catch (e) { return "caught " + (e as Error).message; }
}
const none: any = JSON.parse("null");
console.log(domain({ domain: "x" }), domain(none));
console.log(pick({ a: 1 }, "a"), pick(none, "a" as never));
console.log(part({ secure: true }), part(none));
type Text = { text?: string; deep?: string | null } & Part;
function kind(o: Text): string {
  return [typeof o.text === "string", typeof o.text !== "string", typeof o.text === "undefined", typeof o.text !== "undefined",
    typeof o.deep === "string", typeof o.deep === "object", typeof o.deep === "undefined"].join();
}
console.log(kind({}), kind({ text: "t", deep: null }), kind({ deep: "d" }));
function when(o: Text): string {
  let out = "";
  if (typeof o.text === "undefined") out += "none,";
  if (typeof o.text !== "undefined") out += "some,";
  if (typeof o.text === "string") out += "text,";
  if (typeof o.text !== "string") out += "other,";
  if (typeof o.deep === "undefined") out += "no deep,";
  if (typeof o.deep === "object") out += "null deep,";
  if (typeof o.deep === "string") out += "deep,";
  return out;
}
console.log(when({}), when({ text: "t", deep: null }), when({ deep: "d" }));
