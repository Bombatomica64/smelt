// An alias names a generic interface below it and leaves out its arguments.
type Any1 = Box1 | Other1;
interface Box1<T = unknown> { kind: "box"; value: T }
interface Other1 { kind: "other"; n: number }
function show1(it: Any1): string { return it.kind === "box" ? `box ${it.value}` : `other ${it.n}`; }
console.log(show1({ kind: "box", value: 2 }), show1({ kind: "other", n: 3 }));
type Any2 = Box2 | Other2;
interface Box2<T extends (...args: any) => any = (...args: any) => any> { kind: "box"; value: T }
interface Other2 { kind: "other"; n: number }
function show2(it: Any2): string { return it.kind === "box" ? `box ${it.value(1)}` : `other ${it.n}`; }
console.log(show2({ kind: "box", value: (n: number) => n + 1 }), show2({ kind: "other", n: 3 }));
type Any3 = Box3 | Other3;
interface Box3<U = unknown, T extends (this: U, ...args: any) => any = (this: U, ...args: any) => any> { kind: "box"; value: T }
interface Other3 { kind: "other"; n: number }
function show3(it: Any3): string { return it.kind === "box" ? `box ${it.value(1)}` : `other ${it.n}`; }
console.log(show3({ kind: "box", value: (n: number) => n + 1 }), show3({ kind: "other", n: 3 }));
export {};
