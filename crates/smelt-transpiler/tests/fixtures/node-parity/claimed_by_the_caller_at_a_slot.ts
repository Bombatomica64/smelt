export {};
const src: Record<string, unknown> = { b: "text", n: 5 };
function get<T>(k: string): T { return src[k] as T; }
const attempt = (run: () => void): void => { try { run(); } catch (e) { console.log(e instanceof TypeError); } };
const say = (text: string): void => { console.log(text.length); };
attempt(() => say(get<string>("missing")));
const all = [get<string>("missing"), get<string>("b")];
console.log(all, all.length);
console.log(`${get<string>("missing")}`, get<string>("missing") ?? "none", get<number>("n") === 5, !get<string>("missing"));
const map = new Map<string, string>([["k", get<string>("b")]]);
console.log(map.get("k"), get<number>("n") * 2, get<boolean>("missing") ? 1 : 2);
const top: number = get("missing");
function later(): number { return top || 3; }
console.log(later(), top);
function own(): void { let n: number = get("missing"); console.log(n || 3, n); n = 4; console.log(n + 1); }
own();
