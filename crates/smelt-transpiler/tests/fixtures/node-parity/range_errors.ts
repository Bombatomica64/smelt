export {};
function t(run: () => string): string { try { return run(); } catch (e) { return String(e); } }
function direct(x: number, n: number): string { try { return x.toFixed(n); } catch (e) { return "caught " + String(e); } }
for (const n of [0, 2, 101, -1, NaN, 1.9]) {
  console.log(direct(3.14159, n), "|", t(() => (3.14159).toFixed(n)), "|", t(() => (3.14159).toPrecision(n)), "|", t(() => (3.14159).toExponential(n)), "|", t(() => (255).toString(n)), "|", t(() => "ab".repeat(n)));
}
for (const n of [0, 3, -1, 1.5, NaN, 4294967296]) console.log(t(() => String(new Array<number>(n).length)), t(() => String(Array(n).length)));
function form(f: string): string { try { return String("\u00e9".normalize(f).length); } catch (e) { return String(e); } }
function opt(f?: string): string { return String("e\u0301".normalize(f).length); }
for (const f of ["NFC", "NFD", "NFKC", "NFKD", "nfc", ""]) console.log(form(f));
console.log(opt(), opt("NFD"), t(() => "a".normalize("bad")));
console.log((2.5).toFixed(0), (255).toString(16), "x".normalize("NFC"));
