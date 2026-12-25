// Arrows that call one declared further down in the same block: a `switch`,
// a `try`, a `catch`, a `finally` and a `static` block.
export {};
function chosen(k: number): string {
  const label = "outer";
  switch (k) {
    case 1: {
      const a = (): number => b() + 1;
      const b = (): number => 2;
      return `one ${a()}`;
    }
    case 2:
      const c = (): number => d() * 10;
      const d = (): number => 3;
      return `two ${c()}`;
    case 3: {
      const label = "inner";
      return `three ${label}`;
    }
    default:
      return `rest ${label}`;
  }
}
console.log(chosen(1), chosen(2), chosen(3), chosen(4));
function guarded(n: number): string {
  let text = "";
  try {
    const a = (): number => b(n);
    const b = (x: number): number => { if (x > 1) throw new Error(`no ${x}`); return x; };
    text = `${a()}`;
  } catch (error) {
    const show = (): string => tag() + (error as Error).message;
    const tag = (): string => "caught ";
    text = show();
  } finally {
    const end = (): string => mark();
    const mark = (): string => ".";
    text += end();
  }
  return text;
}
console.log(guarded(1), guarded(2));
class Totals {
  static total = 0;
  static {
    const a = (): number => b();
    const b = (): number => 5;
    Totals.total = a();
  }
}
console.log(Totals.total);
