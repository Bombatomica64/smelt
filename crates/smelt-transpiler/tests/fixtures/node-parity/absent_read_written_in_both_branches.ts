let x: number;
const flag: boolean = Date.now() < 0;
if (flag) { x = 1; } else { x = 2; }
function get(): number { return x; }
console.log(get());
