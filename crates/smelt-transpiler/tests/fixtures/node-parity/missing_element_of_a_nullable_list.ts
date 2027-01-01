const xs: (string | null)[] = ["a", null];
const o: { [key: string]: string | null } = { k: "v", n: null };
const pick = (c: boolean, at: number, key: string): string | null | undefined => (c ? xs[at] : o[key]);
console.log(pick(true, 0, ""), pick(true, 1, ""), pick(true, 9, ""), pick(false, 0, "k"), pick(false, 0, "n"), pick(false, 0, "z"));
const direct: string | null | undefined = xs[9]; console.log(direct);
let later: string | null | undefined; later = xs[7]; console.log(later);
const both = (c: boolean): string | null | undefined => { const v: string | null | undefined = c ? xs[9] : "q"; return v; };
console.log(both(true), both(false));
