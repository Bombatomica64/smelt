function area(s: { w: number; h: number } | { r: number }): number { return "r" in s ? s.r * s.r : s.w * s.h; }
console.log(area({ w: 2, h: 3 }), area({ r: 4 }));
type InlineOpt = { width?: "narrow" | "wide" } | { height?: "x" | "y" };
function showInline(o: InlineOpt): string { return JSON.stringify(o); }
console.log(showInline({ width: "wide" }), showInline({ height: "x" }), showInline({}));
function called(p: { first: string } | { last: string }): string { return "first" in p ? p.first : p.last; }
console.log(called({ first: "a" }), called({ last: "b" }));
interface W { width?: "narrow" | "wide" } interface H { height?: "x" | "y" }
type Opt = W | H;
function show(o: Opt): string { return JSON.stringify(o); }
console.log(show({ width: "wide" }), show({ height: "x" }), show({}));
