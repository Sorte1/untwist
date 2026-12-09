function f(...r){ console.log(new.target.length, r[0]) } new f(1);
