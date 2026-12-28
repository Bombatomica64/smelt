console.log("before");
void import("./bad.ts");
console.log("after");
setTimeout(() => console.log("not reached"), 20);
