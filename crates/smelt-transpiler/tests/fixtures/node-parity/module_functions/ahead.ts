export const ping = (n: number): string => (n === 0 ? "ping" : pong(n - 1));
export const pong = (n: number): string => (n === 0 ? "pong" : ping(n - 1));
const inferred = (n: number) => (n > 0 ? helper(n) : 0);
const helper = (n: number) => n * 2;
class K { m(): number { return tail(1); } }
const tail = (n: number): number => helper(n) + inferred(n);
console.log(ping(3), pong(3), inferred(4), new K().m());
