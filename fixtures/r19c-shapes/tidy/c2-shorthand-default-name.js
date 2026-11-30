function f(a) { var n = a.length; a = 1; ({ a = function () {} } = {}); return n + a.name; }
function g(a) { var n = a.length; a = (function () {}); return n + a.name; }
function h(a) { var n = a.length; a = 0; a ||= function () {}; return n + a.name; }
function k(a) { var n = a.length; a = 0; [a = () => {}] = []; return n + a.name; }
function m(a) { var n = a.length; a = 0; a = class {}; return n + a.name; }
function o(a) { var n = a.length; a = 0; var { a = class {} } = {}; return n + a.name; }
function p(a) { var n = a.length; a = 5; var q = { a }; ({ a } = { a: n }); var { a: b, n: a } = { a: 1, n: 2 }; return JSON.stringify(q) + a + b; }
console.log(f("xx"), g("xx"), h("xx"), k("xx"), m("xx"), o("xx"), p("xx"));
