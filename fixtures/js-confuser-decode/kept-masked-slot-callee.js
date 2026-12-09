function f(...r){ return r[0]() } function g(){ "use strict"; return typeof this } console.log(f(g));
function t(...r){ return r[0]`x` } console.log(t(g));
function o(...r){ return r[0]?.() } console.log(o(g));
