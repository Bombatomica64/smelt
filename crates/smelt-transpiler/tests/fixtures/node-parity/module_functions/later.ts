// Bindings given a function after their declaration.
let handler: (n: number) => number;
let maybe: ((n: number) => number) | undefined;
let text: string;
function run(): string { return `${handler(2)} ${maybe?.(3)} ${text}`; }
handler = (n) => n * 10; text = "set";
console.log(run());
maybe = (n) => n * 100;
console.log(run());
export {};
// Called only when it is there; called all the same, it throws by its own name.
let absent: ((n: number) => number) | undefined;
function guarded(): string { try { return `${absent?.(1) ?? "none"} ${absent!(2)}`; } catch (error) { return (error as Error).message; } }
console.log(guarded());
absent = (n) => n + 1;
console.log(guarded());
