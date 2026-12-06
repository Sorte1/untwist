function add(...__p_mask){__p_mask["length"]=2;__p_mask[5]=__p_mask[0]+__p_mask[1];return __p_mask[5]*2}
function twice(...__p_twice){__p_twice[3]=__p_twice[0];__p_twice[3]+=__p_twice[0];return __p_twice[3]}
console.log("sum", add(3, 4), add(1, 2, 99), twice(21));
