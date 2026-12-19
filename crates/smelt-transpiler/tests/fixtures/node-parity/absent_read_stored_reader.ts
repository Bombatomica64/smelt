function onTick(): number { return w; }
const handlers: Array<() => number> = [onTick];
var w = 9;
console.log(handlers[0]!());
