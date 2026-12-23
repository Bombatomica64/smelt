// `repeat` rejects a negative or infinite count and a result past the longest
// string; any other count truncates.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message, error instanceof RangeError); }
}
function pad(text: string, count: number): string { return text.repeat(count); }
for (const n of [-1, -0.5, -1.5, 0, 2.7, NaN, Infinity, -Infinity, 2 ** 30]) report("repeat " + n, () => pad("ab", n));
report("repeat empty", () => pad("", 2 ** 31).length);
report("repeat constant", () => "ab".repeat(3) + "ab".repeat(-1));
report("repeat finally", () => { let log = ""; try { pad("a", -1); } catch { log += "c"; } finally { log += "f"; } return log; });
report("repeat in map", () => [1, 2, -3].map((n) => "a".repeat(n)).join());
report("repeat discarded", () => { pad("a", -1); "a".repeat(-2); return "not reached"; });
report("repeat discarded in try", () => { try { "a".repeat(-2); return "not reached"; } catch (error) { return (error as Error).name; } });
