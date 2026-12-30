var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
var __setFunctionName = (this && this.__setFunctionName) || function (f, name, prefix) {
    if (typeof name === "symbol") name = name.description ? "[".concat(name.description, "]") : "";
    return Object.defineProperty(f, "name", { configurable: true, value: prefix ? "".concat(prefix, " ", name) : name });
};
var __propKey = (this && this.__propKey) || function (x) {
    return typeof x === "symbol" ? x : "".concat(x);
};
// Imported decorators on generic, private, async, rest, destructured, computed and quoted methods.
import { note, seen, traced } from "./tools.mjs";
const KEY = Symbol("key");
let Shape = (() => {
    var _a;
    let _instanceExtraInitializers = [];
    let _read_decorators;
    let _private_secret_decorators;
    let _private_secret_descriptor;
    let _later_decorators;
    let _soon_decorators;
    let _sum_decorators;
    let _pair_decorators;
    let _member_decorators;
    let _member_decorators_1;
    return class Shape {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _member_decorators_1 = [note];
            __esDecorate(this, null, _read_decorators, { kind: "method", name: "read", static: false, private: false, access: { has: obj => "read" in obj, get: obj => obj.read }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, _private_secret_descriptor = { value: __setFunctionName(function (n) { return n * 2; }, "#secret") }, _private_secret_decorators, { kind: "method", name: "#secret", static: false, private: true, access: { has: obj => #secret in obj, get: obj => obj.#secret }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _later_decorators, { kind: "method", name: "later", static: false, private: false, access: { has: obj => "later" in obj, get: obj => obj.later }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _soon_decorators, { kind: "method", name: "soon", static: false, private: false, access: { has: obj => "soon" in obj, get: obj => obj.soon }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _sum_decorators, { kind: "method", name: "sum", static: false, private: false, access: { has: obj => "sum" in obj, get: obj => obj.sum }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _pair_decorators, { kind: "method", name: "pair", static: false, private: false, access: { has: obj => "pair" in obj, get: obj => obj.pair }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _member_decorators, { kind: "method", name: _a, static: false, private: false, access: { has: obj => _a in obj, get: obj => obj[_a] }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _member_decorators_1, { kind: "method", name: "two words", static: false, private: false, access: { has: obj => "two words" in obj, get: obj => obj["two words"] }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        value = __runInitializers(this, _instanceExtraInitializers);
        constructor(value) {
            this.value = value;
        }
        read(extra = 1) { note; return this.value; }
        get #secret() { return _private_secret_descriptor.value; }
        open(n) { return this.#secret(n); }
        async later(n) { await null; return n + 1; }
        async soon(n) { return n + 2; }
        sum(...ns) { return ns.reduce((a, b) => a + b, 0); }
        pair({ a, b }, [c]) { return `${a}${b}${c}`; }
        [(_read_decorators = [traced], _private_secret_decorators = [note, traced], _later_decorators = [note], _soon_decorators = [traced], _sum_decorators = [traced], _pair_decorators = [traced], _member_decorators = [note], _a = __propKey(KEY))]() { return "key"; }
        "two words"() { return 2; }
    };
})();
let Louder = (() => {
    let _classSuper = Shape;
    let _instanceExtraInitializers = [];
    let _read_decorators;
    return class Louder extends _classSuper {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            _read_decorators = [traced];
            __esDecorate(this, null, _read_decorators, { kind: "method", name: "read", static: false, private: false, access: { has: obj => "read" in obj, get: obj => obj.read }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        read() { return super.read(2).toUpperCase(); }
        constructor() {
            super(...arguments);
            __runInitializers(this, _instanceExtraInitializers);
        }
    };
})();
const s = new Shape(4);
console.log(s.read(3), s.open(5), s.sum(1, 2, 3), s.pair({ a: 1, b: 2 }, ["x"]), s[KEY](), s["two words"](), new Louder("hi").read());
console.log(await s.later(1), await s.soon(1));
console.log(seen.join("\n"));
function make(tag) {
    let Local = (() => {
        let _instanceExtraInitializers = [];
        let _tag_decorators;
        let _other_decorators;
        return class Local {
            static {
                const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
                _tag_decorators = [traced];
                _other_decorators = [note];
                __esDecorate(this, null, _tag_decorators, { kind: "method", name: "tag", static: false, private: false, access: { has: obj => "tag" in obj, get: obj => obj.tag }, metadata: _metadata }, null, _instanceExtraInitializers);
                __esDecorate(this, null, _other_decorators, { kind: "method", name: "other", static: false, private: false, access: { has: obj => "other" in obj, get: obj => obj.other }, metadata: _metadata }, null, _instanceExtraInitializers);
                if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            }
            tag() { return tag; }
            other() { return tag; }
            constructor() {
                __runInitializers(this, _instanceExtraInitializers);
            }
        };
    })();
    return new Local();
}
console.log(make("a").tag(), make("b").tag(), seen.length);
