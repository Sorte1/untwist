function add(...__p_args){let __p_mask;[...__p_mask]=__p_args;__p_mask["length"]=2;__p_mask[5]=__p_mask[0]+__p_mask[1];return __p_mask[5]*2}
var pick=function(...__p_in){let __p_lift;[...__p_lift]=__p_in;__p_lift["length"]=1;return __p_lift[0]};
console.log("sum", add(3, 4), add(1, 2, 99), pick("x", "y"));
