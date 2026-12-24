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
