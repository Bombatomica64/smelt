export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
function parse<T>(text: string): T { return JSON.parse(text) as T; }
function parsed<T>(text: string): T { return JSON.parse(text); }
interface Point { x: number; y: number }
const p = parse<Point>('{"x":1,"y":2}'); console.log(p.x + p.y, p);
const s = parse<string>("5"); console.log(s, typeof s);
const all = parsed<number[]>("[1,2]"); console.log(all.map((one) => one + 1));
