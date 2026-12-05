function __p_c(o,a,b){switch(o){case"p":return a+b}}
console.log(__p_c("p",1,2));
try { throw 1 } catch (e) { function __p_c(o,a,b){ return 9 } }
console.log(__p_c("p",1,2));
