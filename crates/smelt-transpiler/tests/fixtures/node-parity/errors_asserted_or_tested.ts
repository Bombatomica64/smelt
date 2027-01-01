function tested(f: () => void): string {
  try { f(); return "ok"; } catch (e) {
    if (!(e instanceof RangeError)) return e instanceof Error && e.message.length > 0 ? e.message : "other";
    return `${e.name}: ${e.message}`;
  }
}
function asserted(f: () => void): string {
  try { f(); return "ok"; } catch (e) { return `${(e as Error).message}`; }
}
console.log(tested(() => { throw new RangeError("far"); }), tested(() => { throw new Error("x"); }), tested(() => { throw 4; }));
console.log(asserted(() => { throw { message: 5 }; }), asserted(() => { throw new Error("y"); }), asserted(() => { throw "text"; }));
function text(error: Error): string { return `${error.name}/${error.message}`; }
function held(f: () => void): string {
  try { f(); return "ok"; } catch (e) { return text(e as Error); }
}
console.log(held(() => { throw { message: 5 }; }), held(() => { throw new Error("z"); }));
