import { randomLiteral, text } from "./literals.mjs";

export const HELPERS = `
var __assign = (this && this.__assign) || function () {
    __assign = Object.assign || function(t) {
        for (var s, i = 1, n = arguments.length; i < n; i++) {
            s = arguments[i];
            for (var p in s) if (Object.prototype.hasOwnProperty.call(s, p))
                t[p] = s[p];
        }
        return t;
    };
    return __assign.apply(this, arguments);
};
var __defProp = Object.defineProperty;
var __defProps = Object.defineProperties;
var __getOwnPropDescs = Object.getOwnPropertyDescriptors;
var __getOwnPropSymbols = Object.getOwnPropertySymbols;
var __hasOwnProp = Object.prototype.hasOwnProperty;
var __propIsEnum = Object.prototype.propertyIsEnumerable;
var __defNormalProp = (obj, key, value) => key in obj ? __defProp(obj, key, { enumerable: true, configurable: true, writable: true, value }) : obj[key] = value;
var __spreadValues = (a, b) => {
  for (var prop in b || (b = {}))
    if (__hasOwnProp.call(b, prop))
      __defNormalProp(a, prop, b[prop]);
  if (__getOwnPropSymbols)
    for (var prop of __getOwnPropSymbols(b)) {
      if (__propIsEnum.call(b, prop))
        __defNormalProp(a, prop, b[prop]);
    }
  return a;
};
var __spreadProps = (a, b) => __defProps(a, __getOwnPropDescs(b));
`;

export const SHOW = `
function show(object) {
  return Reflect.ownKeys(object).map((key) => {
    const own = Object.getOwnPropertyDescriptor(object, key);
    const value = own.get ? "get" + own.get.call(object) : own.set ? "set" : typeof own.value === "function" ? "function " + own.value.name : own.value;
    return key + "=" + value;
  }).join();
}
`;

const KNOWN = ["S", "Q", "\"xy\"", "null", "undefined"];

function literal(pick, plain) {
  const members = randomLiteral(pick);
  return text(plain ? members.filter((member) => member.spread || !["get", "set"].includes(member.kind)) : members);
}

function source(pick, plain) {
  return pick(5) < 2 ? KNOWN[pick(KNOWN.length)] : literal(pick, plain || pick(4) > 0);
}

function target(pick, depth) {
  if (depth > 0 && pick(3) > 0) {
    return helperCall(pick, depth - 1);
  }
  return pick(3) > 0 ? "{}" : literal(pick, true);
}

export function helperCall(pick, depth) {
  const first = target(pick, depth);
  const kind = pick(3);
  if (kind === 0) {
    const sources = Array.from({ length: 1 + pick(3) }, () => source(pick, false));
    return `__assign(${[first, ...sources].join(", ")})`;
  }
  return kind === 1 ? `__spreadValues(${first}, ${source(pick, false)})` : `__spreadProps(${first}, ${literal(pick, false)})`;
}
