"use strict";
function f(...r){ delete r[0]; return r[0] } console.log(f(5));
