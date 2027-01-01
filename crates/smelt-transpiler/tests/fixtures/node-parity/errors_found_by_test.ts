function read(f: () => void): string {
  try { f(); return "ok"; } catch (e) {
    if (e instanceof RangeError) return `${e.name}: ${e.message}`;
    return e instanceof Error && e.message.length > 0 ? e.message : "other";
  }
}
console.log(read(() => { throw new RangeError("far"); }), read(() => { throw new Error("x"); }), read(() => {}));
