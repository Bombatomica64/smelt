// Calls of members of an erased value that is absent, or lacks the member.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message.replace(/^.* is not a function$/, "not a function")); }
}
let ran = 0;
function arg(): number { ran += 1; return ran; }
const key: string = "run";
type Box = { run?: any; text: string };
function typed(b: Box | undefined): void {
  report("t run()", () => b?.run());
  report("t run?.()", () => b?.run?.());
  report("t run.x", () => b?.run.x);
  report("t text.length", () => b?.text.length);
  report("t text.trim", () => b?.text.trim().length);
}
for (const v of [undefined, null, 3, "txt", {}, { run: (n: number) => "ran" + String(n) }, { a: { run: () => ({ b: 5 }) } }] as any[]) {
  report(".run()", () => v.run(arg()));
  report("?.run()", () => v?.run(arg()));
  report(".run?.()", () => v.run?.(arg()));
  report("?.run?.()", () => v?.run?.(arg()));
  report("?.[key]()", () => v?.[key](arg()));
  report("?.[key]?.()", () => v?.[key]?.(arg()));
  report("?.a.run()", () => v?.a.run(arg()));
  report("?.a?.run()", () => v?.a?.run(arg()));
  report("?.a.run().b", () => v?.a.run().b);
  report("?.a?.run().b", () => v?.a?.run().b);
  report("?.a?.run().b.c", () => v?.a?.run().b.c);
  report("?.a?.run?.().z.c", () => v?.a?.run?.().z.c);
  report("?.toString()", () => typeof v?.toString());
  report("?.run.call", () => v?.run.call(null, 9));
  report("?.run?.call", () => v?.run?.call(null, 9));
}
typed(undefined); typed({ text: " a " }); typed({ text: "b", run: () => 1 });
console.log("ran", ran);
