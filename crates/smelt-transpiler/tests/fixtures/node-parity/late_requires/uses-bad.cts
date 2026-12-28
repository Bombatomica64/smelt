console.log("uses-bad starts");
import bad = require("./bad.cts");
console.log("uses-bad goes on", bad.x);
export = { y: bad.x };
