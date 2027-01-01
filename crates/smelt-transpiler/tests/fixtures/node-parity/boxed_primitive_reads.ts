// The primitive a wrapper holds, read by arithmetic, a comparison, an index
// and a `string` or `number` slot.
type Tagged = string & { tag: true };
const tag = (text: string): Tagged => Object.assign(new String(text), { tag: true as const }) as unknown as Tagged;
const texts: string[] = [];
const push = (value: string | Tagged): void => { texts.push(typeof value === "object" ? (value as string).toString() : value); };
push("p"); push(tag("q"));
console.log(texts, texts.join("").length);
const kept: [string] = [tag("held") as string];
console.log(kept[0] + "!", `${kept[0]}`);
const three: any = new Number(3);
console.log(three * 2, three > 2, Number(three), [1, 2, 3, 4][three], Math.max(three, 1), three + 1, -three);
const yes: any = new Boolean(false);
console.log(Number(yes), yes ? "truthy" : "falsy", `${yes}`);
const seven: any = Object(7);
console.log(seven - 1, String(seven), JSON.stringify({ seven }));
// Read at a type that a cast or a type argument claims for it.
const held: Record<string, unknown> = { n: Object.assign(new Number(4), { unit: "px" }), s: new String("abc"), no: new Boolean(false) };
function get<T>(key: string): T { return held[key] as T; }
const half = (n: number): number => n / 2;
const pick = (b: boolean): string => (b ? "yes" : "no");
console.log(half(get<number>("n")), get<number>("n") + 1, get<string>("s").toUpperCase(), pick(get<boolean>("no")));
const four: any = held.n, no: any = held.no;
console.log((four as number) + 1, half(four as number), pick(no as boolean), (no as number) + 1);
