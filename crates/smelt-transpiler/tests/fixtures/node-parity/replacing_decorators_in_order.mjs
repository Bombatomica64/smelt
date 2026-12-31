"use strict";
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
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
const log = [];
function say(text) { log.push(text); return text; }
function sub(value, context) {
    say("sub " + String(context.name) + " " + context.kind);
    return class extends value {
        static tag = say("tag");
        extra = 1;
    };
}
let X = (() => {
    let _classDecorators = [sub];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var X = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            X = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        static origin = say("origin");
        static { say("block " + (_classThis === X)); }
        static make() { return new X(); }
        own = 2;
        me() { return this instanceof X; }
        static {
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return X = _classThis;
})();
say("after " + X.origin + " " + X.make().own + " " + X.make().me());
for (const line of log)
    console.log(line);
// Several, from the last to the first; some leave the class what it is.
const seen = [];
function noted(value, context) { seen.push("noted " + context.name + " " + value.name); }
function same(value, context) { seen.push("same " + context.name); return value; }
function wide(value, _context) { return class Wide extends value {
    wide = true;
}; }
function tall(value, _context) { return class Tall extends value {
    tall = this.constructor.name;
}; }
let Box = (() => {
    let _classDecorators = [noted, tall, same, wide, noted];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Box = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Box = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        size = 1;
    };
    return Box = _classThis;
})();
console.log(seen.join(", "));
console.log(Box.name, new Box());
