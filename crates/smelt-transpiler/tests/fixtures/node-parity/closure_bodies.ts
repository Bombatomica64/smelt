// The same bodies in a function and in a closure.
function f0(x: number): string { const y = x > 1 ? "a" : "b"; return y + x; }
function g0(): (x: number) => string {
    return (x: number): string => { const y = x > 1 ? "a" : "b"; return y + x; };
}
function f1(x: number): string { let t = ""; for (let i = 0; i < x; i++) { if (i === 2) continue; if (i > 4) break; t += i; } return t; }
function g1(): (x: number) => string {
    return (x: number): string => { let t = ""; for (let i = 0; i < x; i++) { if (i === 2) continue; if (i > 4) break; t += i; } return t; };
}
function f2(x: number): string { for (const c of "abc") { if (c === "b") { return c + x; } } return "none"; }
function g2(): (x: number) => string {
    return (x: number): string => { for (const c of "abc") { if (c === "b") { return c + x; } } return "none"; };
}
function f3(x: number): string { switch (x) { case 1: return "one"; case 2: case 3: return "few"; default: return "many"; } }
function g3(): (x: number) => string {
    return (x: number): string => { switch (x) { case 1: return "one"; case 2: case 3: return "few"; default: return "many"; } };
}
function f4(x: number): string { let n = x; while (n > 0) { n -= 2; if (n === 1) { return "odd"; } } return "even"; }
function g4(): (x: number) => string {
    return (x: number): string => { let n = x; while (n > 0) { n -= 2; if (n === 1) { return "odd"; } } return "even"; };
}
function f5(x: number): string { try { if (x > 2) { throw new Error("big"); } return "ok"; } catch (e) { return (e as Error).message; } }
function g5(): (x: number) => string {
    return (x: number): string => { try { if (x > 2) { throw new Error("big"); } return "ok"; } catch (e) { return (e as Error).message; } };
}
function f6(x: number): string { let t = "s"; outer: for (let i = 0; i < x; i++) { for (let j = 0; j < 3; j++) { if (j === i) continue outer; if (j > 1) break outer; t += j; } } return t; }
function g6(): (x: number) => string {
    return (x: number): string => { let t = "s"; outer: for (let i = 0; i < x; i++) { for (let j = 0; j < 3; j++) { if (j === i) continue outer; if (j > 1) break outer; t += j; } } return t; };
}
const given = [0, 1, 2, 3, 7];
console.log(given.map((x) => f0(x)).join(), given.map((x) => g0()(x)).join());
console.log(given.map((x) => f1(x)).join(), given.map((x) => g1()(x)).join());
console.log(given.map((x) => f2(x)).join(), given.map((x) => g2()(x)).join());
console.log(given.map((x) => f3(x)).join(), given.map((x) => g3()(x)).join());
console.log(given.map((x) => f4(x)).join(), given.map((x) => g4()(x)).join());
console.log(given.map((x) => f5(x)).join(), given.map((x) => g5()(x)).join());
console.log(given.map((x) => f6(x)).join(), given.map((x) => g6()(x)).join());
const later = (x: number): Promise<string> => new Promise((done) => done(`later ${x}`));
const settled = async (x: number): Promise<string> => {
    let t = "";
    for (let i = 0; i < x; i++) {
        if (i === 1) continue;
        try {
            if (i === 3) throw new Error("three");
            t += await later(i);
        } catch (e) {
            return `${t} ${(e as Error).message}`;
        }
    }
    return t;
};
settled(2).then((t) => { console.log(t); return settled(6); }).then((t) => console.log(t));
