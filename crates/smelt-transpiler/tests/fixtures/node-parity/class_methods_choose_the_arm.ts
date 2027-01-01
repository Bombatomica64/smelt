export {};
class Shape { readonly side: number; constructor(side: number) { this.side = side; } area(): number { return this.side * this.side; } }
class Cube extends Shape { volume(): number { return this.side ** 3; } }
class Failed extends Error { getResponse(): string { return `R:${this.message}`; } }
interface HasArea { area: () => number }
interface HasVolume { volume: () => number; side: number }
interface Answers extends Error { getResponse: () => string }
type Other = { text: string };
const area = (v: HasArea | Other): string => ("area" in v ? "area " + v.area() : "text " + v.text);
const untyped: unknown[] = [new Shape(2), new Cube(3), { area: () => 7 }, { text: "t" }];
for (const value of untyped) console.log(area(value as HasArea | Other));
const big = (v: HasVolume | Other): string => ("volume" in v ? `volume ${v.volume()} of ${v.side}` : "text " + v.text);
console.log(big(untyped[1] as HasVolume | Other), big(untyped[3] as HasVolume | Other), big({ volume: () => 1, side: 1 }));
const back = (v: Error | Answers | Other): string => {
  if ("getResponse" in v || "text" in v) { const kept: Answers | Other = v; return "text" in kept ? kept.text : kept.getResponse(); }
  return "error " + v.message;
};
console.log(back(new Failed("f")), back(new Error("e")), back({ text: "u" }), back(Object.assign(new Error("g"), { getResponse: () => "G" })));
const mixed: (HasArea | Other)[] = JSON.parse('[{"text":"j"}]'); console.log(mixed.map(area));
