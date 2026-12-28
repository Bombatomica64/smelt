import log = require("./log.cts");
const first = () => "first";
log("part runs");
import other = require("./other.cts");
const second = () => other.name;
export = { first, second };
