// An asserted value used where it is read: nothing requires it, so Node's answer.
class P { name = "x"; }
const xs: P[] = []; const ys: P[] = []; const ns: number[] = []; const ss: string[] = [];
const m = new Map<string, P>(); const words = new Map<string, string>(); const counts = new Map<string, number>();
const d: Record<string, P> = {}; const t: Record<string, string> = {};
function run(name: string, f: () => void): void { try { f(); } catch (e) { console.log(name, "threw", (e as Error).message); } }
run("typeof element", () => { console.log("typeof element", typeof xs[9]!); });
run("typeof get", () => { console.log("typeof get", typeof m.get("z")!); });
run("typeof find", () => { console.log("typeof find", typeof xs.find(() => true)!); });
run("typeof entry", () => { console.log("typeof entry", typeof d["z"]!); });
run("typeof number", () => { console.log("typeof number", typeof ns[9]!, typeof counts.get("z")!); });
run("typeof text", () => { console.log("typeof text", typeof ss[9]!, typeof words.get("z")!, typeof t["z"]!); });
run("typeof is object", () => { console.log("typeof is object", typeof xs[9]! === "object", typeof m.get("z")! === "undefined"); });
run("typeof cast", () => { console.log("typeof cast", typeof (xs[9] as P), typeof (m.get("z") as P)); });
run("both elements", () => { console.log("both elements", xs[9]! === ys[9]!, xs[9]! !== ys[9]!, xs[9]! == ys[9]!); });
run("both gets", () => { console.log("both gets", m.get("y")! === m.get("z")!, xs[9]! === m.get("z")!); });
run("against present", () => { const p = new P(); console.log("against present", xs[9]! === p, p !== m.get("z")!); });
run("empty text", () => { console.log("empty text", words.get("z")! === "", ss[9]! === "", t["z"]! === ""); });
run("zero", () => { console.log("zero", counts.get("z")! === 0, ns[9]! === 0, ns[9]! === ns[8]!); });
run("print get", () => { console.log("print get", m.get("z")!); });
run("print element", () => { console.log("print element", xs[9]!, ns[9]!, ss[9]!); });
run("print others", () => { console.log("print others", words.get("z")!, counts.get("z")!, d["z"]!, t["z"]!, xs.find(() => true)!, xs.pop()!); });
run("template", () => { console.log(`template ${ss[9]!} ${words.get("z")!} ${ns[9]!}`); });
run("concatenation", () => { console.log("concatenation " + ss[9]! + words.get("z")!); });
run("condition", () => { console.log("condition", xs[9]! ? "there" : "absent", m.get("z")! ? "there" : "absent", !xs[9]!); });
run("fallback", () => { console.log("fallback", ss[9]! || "none", words.get("z")! ?? "none"); });
run("String", () => { console.log("String", String(ss[9]!), String(m.get("z")!), Boolean(xs[9]!)); });
run("local", () => { const p = m.get("z")!; console.log("local", p === undefined, typeof p, p); });
run("sum", () => { console.log("sum", ns[9]! + 1, counts.get("z")! + 1); });
run("JSON", () => { console.log("JSON", JSON.stringify(xs[9]!), JSON.stringify(m.get("z")!)); });
run("tested text", () => { const w = words.get("z")!; console.log("tested text", w ? "there" : "absent", w === "", !w); });
run("numbers", () => { console.log("numbers", counts.get("z")! * 2, counts.get("z")! < 1, 1 - counts.get("z")!); });
run("choices", () => { console.log("choices", words.get("z")! || "none", counts.get("z")! || 5, m.get("z")! ? 1 : 2); });
run("erased sum", () => { const u: unknown = { size: 1 }; console.log("erased sum", (u as { length: number }).length + 1); });
