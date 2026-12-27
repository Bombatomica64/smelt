function f(e?: string[] | null): number { let n = 0; if (e !== undefined && e !== null) for (const x of e) n += x.length; return n; }
console.log(f(["a"]), f(null), f());
function g(e: string[] | null | undefined): number { if (e === undefined || e === null) return -1; let n = 0; for (const x of e) n += x.length; return n + e.length; }
function w(e: string[] | null | undefined): number { if (e === null) return -1; if (e === undefined) return -2; return e.map((x) => x + "!").length; }
console.log(g(["ab"]), g(null), g(undefined), w(["ab"]), w(null), w(undefined));
function letters(e?: Iterable<string> | null): number { let n = 0; if (e !== undefined && e !== null) for (const x of e) n += x.length; return n; }
console.log(letters(["a"]), letters(null), letters(), letters(new Set(["ab", "c"])));
function sum(e?: Map<string, number> | null): number { if (e !== undefined && e !== null) { let n = 0; for (const [k, v] of e) n += v; return n; } return 0; }
console.log(sum(null), sum(), sum(new Map([["a", 2], ["b", 3]])));
function called(e?: (() => number) | null): number { if (e !== undefined && e !== null) return e(); return 0; }
console.log(called(() => 1), called(null), called());
