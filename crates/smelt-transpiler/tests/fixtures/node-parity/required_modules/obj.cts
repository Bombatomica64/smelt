import log = require("./log.cts");
log.push("obj");
const v = { a: 5, f(): number { return this.a; } };
export = v;
