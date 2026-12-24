const f: any = Object.assign(function hello() { return 1; }, { extra: 1 }); console.log(f.name);
function g(): void { const f: any = Object.assign(function hello() { return 1; }, { extra: 1 }); console.log(f.name); } g();
const h: any = function hi() { return 1; }; console.log(h.name);