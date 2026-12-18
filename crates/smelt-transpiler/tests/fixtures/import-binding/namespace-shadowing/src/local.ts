// A binding named like a value namespace is that binding wherever it is in
// scope: a parameter, a variable, a catch or loop binding, a destructured
// name, an inner function or class.
export namespace L {
  export const x = "L.x";
  export function f(): string { return "L.f"; }
}
export function param(L: { x: string; f(): string }): string { return L.x + L.f(); }
function variable(): string { const L = { x: "c" }; return L.x; }
function caught(): string { try { throw { x: "t" }; } catch (L) { return (L as { x: string }).x; } }
function looped(): string { let r = ""; for (const L of [{ x: "l" }]) { r += L.x; } return r; }
function destructured(): string { const { L } = { L: { x: "d" } }; return L.x; }
function inner(): string { function L(): string { return "f"; } return L(); }
function innerClass(): string { class L { static x = "k"; } return L.x; }
export function binders(): string {
  return [variable(), caught(), looped(), destructured(), inner(), innerClass(), L.x].join(" ");
}

// The name a class expression gives itself is the class in its own body, even
// where a parameter takes the name the class is bound to.
export const Box = class Inner {
  v = 1;
  static make(Box: number): number { return new Inner().v + Box; }
};
