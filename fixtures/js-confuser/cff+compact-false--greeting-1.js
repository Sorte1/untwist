function __p_y8Dy_cff_hash(int) {
  var a = (int | 0) ^ 0x9e3779b9,
    b = 0x243f6a88 | 0,
    k = 0x6a09e667 | 0;
  for (var i = 0; i < 19; i++) {
    a = a + (b << 7 ^ b >>> 3) + k | 0;
    a = a ^ a >>> 15 | 0;
    a = a + (a << 11) | 0;
    b = b ^ (a << 4) + (a >>> 9) + k | 0;
    b = b + (b << 6) | 0;
    b = b ^ b >>> 13 | 0;
    k = k + 0x7f4a7c15 | 0;
  }
  a = a ^ b | 0;
  a = a + (a << 3) | 0;
  a = a ^ a >>> 11 | 0;
  a = a + (a << 15) | 0;
  b = b ^ b >>> 13 | 0;
  b = b + (b << 7) | 0;
  b = b ^ b >>> 17 | 0;
  return (a >>> 0) * 0x100000 + (b >>> 12);
}
var __p_ErNn_cff_sequence = [-425, 242, 761, -224, -865, -468, 989, 915, 280, 939, -989, -562, -289, 685, 160, 386, 39, 749, -75, -515, 142, 701, -582, -698, 927, -866, 186, 266, -883, 884, -928, -658, 253, -464, 743, 232, -652, 265, 989, 503, -612, 182, 489, -210, 986, 650, 877, -481, -837, 915, -525, 694, 221, 299, 228, 231, -542, -838, 762, 571, 386, 729, -484, -713, 204, 445, 228, -937, 867, 307, 820, 642, 112, 132, 229, 901, -116, 424, -671, 584, 945, 694, 599, 242, 244, 308, -816, 988, -681, -442, -757, -975, -725, 26, 417, -364, -471, -173, 103, -781, -71, -659, -879, -970, -356, 28, 662, 48, 527, 512, 599, 702, -577, 319, -992, -800, -305, 421, -512, 562],
  __p_yXg4_strings = "h}#S;{urf(?F@lIL5WkU4S&RsP(_S#x>boVStaSaLkYyW0l^B>_zSP{*mB )VUwb&~vSac{yL7[$pgB|7\"n_!cdvM(CT^3D#=&r}c*lOKfQwc)W(lkUd?P ^\\]{wc3N*v>1y'i?}DX&LBXi'~.->j]q$9EH^\\`kzZcvmgsZL_1vsN6\" UOkmH k$@";
function __p_qttx_cff_xor(key, start, length) {
  for (var result = '', i = 0; i < length; i++) {
    key = key + 0x9e3779b9 | 0;
    var ks = ((key ^ key >>> 13) % 95 + 95) % 95;
    var normalized = __p_yXg4_strings["charCodeAt"](start + i) - 32;
    var shifted = ((normalized - ks) % 95 + 95) % 95;
    result += String.fromCharCode(shifted + 32);
  }
  return result;
}
function __p_cutu_cff_sum(array) {
  for (var sum = 0, i = 0; i < array["length"]; i++) {
    sum += array[i];
  }
  return sum;
}
function __p_0KFW_cff_slice(min, max) {
  return __p_ErNn_cff_sequence["slice"](min, max);
}
function __p_D5nj_1_main(__p_D5nj_1_states, __p_D5nj_1_scope = {
  ["XTokakV"]: {}
}, __p_D5nj_1_runtime, __p_D5nj_1__arg) {
  while (__p_cutu_cff_sum(__p_D5nj_1_states) !== 113) {
    switch (__p_cutu_cff_sum(__p_D5nj_1_states)) {
      case __p_D5nj_1_states[77] - 936:
        if (__p_D5nj_1_states[__p_D5nj_1_states[3] + 303] == -786) {
;
          break;
        }
        if (!(__p_D5nj_1_states[44] != 866)) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[89] - -67, __p_D5nj_1_states[15] += __p_D5nj_1_states[16] - -1106, __p_D5nj_1_states[29] += __p_D5nj_1_states[64] - 1831, __p_D5nj_1_states[37] += __p_D5nj_1_states[31] - -8053, __p_D5nj_1_states[43] += __p_D5nj_1_states[64] - 671, __p_D5nj_1_states[49] += __p_D5nj_1_states[5] - -483, __p_D5nj_1_states[50] += __p_D5nj_1_states[80] - -316, __p_D5nj_1_states[57] += __p_D5nj_1_states[39] - 7817, __p_D5nj_1_states[68] += __p_D5nj_1_states[37] - 925, __p_D5nj_1_states[79] += __p_D5nj_1_states[29] - -1950;
          break;
        }
        __p_D5nj_1_states[5] += __p_D5nj_1_states[87] - 1066, __p_D5nj_1_states[15] += __p_D5nj_1_states[35] - 779, __p_D5nj_1_states[29] += __p_D5nj_1_states[77] - 6179, __p_D5nj_1_states[37] += __p_D5nj_1_states[65] - -6651, __p_D5nj_1_states[43] += __p_D5nj_1_states[38] - 1503, __p_D5nj_1_states[49] += __p_D5nj_1_states[77] - 800, __p_D5nj_1_states[50] += __p_D5nj_1_states[56] - -910, __p_D5nj_1_states[57] += __p_D5nj_1_states[60] - 80, __p_D5nj_1_states[68] += __p_D5nj_1_states[33] - 106, __p_D5nj_1_states[79] += __p_D5nj_1_states[19] - -1060;
        break;
      case __p_D5nj_1_states[78] - -634:
        __p_D5nj_1_scope["XTokakV"]["kefziH"] = function (...__p_LDVF) {
          return __p_D5nj_1_main([...__p_0KFW_cff_slice(0, 5), -455, ...__p_0KFW_cff_slice(6, 15), 785, ...__p_0KFW_cff_slice(16, 29), -740, ...__p_0KFW_cff_slice(30, 37), 458, ...__p_0KFW_cff_slice(38, 43), -690, ...__p_0KFW_cff_slice(44, 49), 467, 858, ...__p_0KFW_cff_slice(51, 57), -7867, ...__p_0KFW_cff_slice(58, 68), 211, ...__p_0KFW_cff_slice(69, 79), 218, ...__p_0KFW_cff_slice(80, 94)], {
            ["XTokakV"]: __p_D5nj_1_scope["XTokakV"],
            ["Nj_pZdW"]: {}
          }, __p_D5nj_1_runtime, __p_LDVF);
        };
        __p_D5nj_1_scope["XTokakV"]["bcnccv"] = [__p_qttx_cff_xor(__p_D5nj_1_states[__p_D5nj_1_states[2] + -722] + 694910, __p_D5nj_1_states[33] + 506, 3), __p_qttx_cff_xor(__p_D5nj_1_states[19] + 724808, 50, __p_D5nj_1_states[84] + -239), __p_qttx_cff_xor(__p_D5nj_1_states[__p_D5nj_1_states[5] + 250] + 672219, __p_D5nj_1_states[27] + -207, 5)];
        if (__p_D5nj_1_states[__p_D5nj_1_states[52] + -130] > -(__p_D5nj_1_states[69] + 135)) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[6] - 911, __p_D5nj_1_states[15] += __p_D5nj_1_states[13] - 138, __p_D5nj_1_states[29] += __p_D5nj_1_states[77] - -5331, __p_D5nj_1_states[37] += __p_D5nj_1_states[81] - 7790, __p_D5nj_1_states[43] += __p_D5nj_1_states[44] - 472, __p_D5nj_1_states[49] += __p_D5nj_1_states[84] - -132, __p_D5nj_1_states[50] += __p_D5nj_1_states[64] - 572, __p_D5nj_1_states[57] += __p_D5nj_1_states[42] - 795, __p_D5nj_1_states[68] += __p_D5nj_1_states[83] - -328, __p_D5nj_1_states[79] += __p_D5nj_1_states[48] - -292;
          break;
        }
        if (__p_D5nj_1_states[60] != 386) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[58] - 1059, __p_D5nj_1_states[15] += __p_D5nj_1_states[55] - -1461, __p_D5nj_1_states[29] += __p_D5nj_1_states[76] - -4244, __p_D5nj_1_states[37] += __p_D5nj_1_states[59] - 272, __p_D5nj_1_states[43] += __p_D5nj_1_states[15] - 738, __p_D5nj_1_states[49] += __p_D5nj_1_states[31] - -1062, __p_D5nj_1_states[50] += __p_D5nj_1_states[6] - 96, __p_D5nj_1_states[57] += __p_D5nj_1_states[32] - 7873, __p_D5nj_1_states[68] += __p_D5nj_1_states[76] - -219, __p_D5nj_1_states[79] += __p_D5nj_1_states[7] - 250;
          break;
        }
        __p_D5nj_1_states[5] += __p_D5nj_1_states[14] - -361, __p_D5nj_1_states[15] += __p_D5nj_1_states[65] - -106, __p_D5nj_1_states[29] += __p_D5nj_1_states[75] - -4101, __p_D5nj_1_states[37] += __p_D5nj_1_states[45] - 286, __p_D5nj_1_states[43] += __p_D5nj_1_states[39] - 7, __p_D5nj_1_states[49] += __p_D5nj_1_states[10] - -238, __p_D5nj_1_states[50] += __p_D5nj_1_states[63] - -738, __p_D5nj_1_states[57] += __p_D5nj_1_states[72] - -1067, __p_D5nj_1_states[68] += __p_D5nj_1_states[23] - 7026, __p_D5nj_1_states[79] += __p_D5nj_1_states[10] - -855;
        break;
      case 375:
      case 449:
        __p_D5nj_1_states[5] += __p_D5nj_1_states[81] - 975, __p_D5nj_1_states[15] += __p_D5nj_1_states[61] - 512, __p_D5nj_1_states[29] += __p_D5nj_1_states[77] - 1063, __p_D5nj_1_states[37] += __p_D5nj_1_states[44] - 1321, __p_D5nj_1_states[43] += __p_D5nj_1_states[63] - -99, __p_D5nj_1_states[49] += __p_D5nj_1_states[37] - -815, __p_D5nj_1_states[50] += __p_D5nj_1_states[46] - -6207, __p_D5nj_1_states[57] += __p_D5nj_1_states[27] - 7308, __p_D5nj_1_states[68] += __p_D5nj_1_states[66] - 538, __p_D5nj_1_states[79] += __p_D5nj_1_states[57] - -8342;
        break;
      case __p_D5nj_1_states[73] - -410:
      case -610:
        if (__p_D5nj_1_states[79] == -786) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[86] - -732, __p_D5nj_1_states[15] += __p_D5nj_1_states[63] - -4157, __p_D5nj_1_states[29] += __p_D5nj_1_states[61] - -236, __p_D5nj_1_states[37] += __p_D5nj_1_states[7] - 7349, __p_D5nj_1_states[43] += __p_D5nj_1_states[17] - 20, __p_D5nj_1_states[49] += __p_D5nj_1_states[36] - -1940, __p_D5nj_1_states[50] += __p_D5nj_1_states[55] - -2, __p_D5nj_1_states[57] += __p_D5nj_1_states[22] - -708, __p_D5nj_1_states[68] += __p_D5nj_1_states[2] - 147, __p_D5nj_1_states[79] += __p_D5nj_1_states[1] - 2177;
          break;
        }
        if (!(__p_D5nj_1_states[44] != 866)) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[50] - -177, __p_D5nj_1_states[15] += __p_D5nj_1_states[3] - -4813, __p_D5nj_1_states[29] += __p_D5nj_1_states[93] - 688, __p_D5nj_1_states[37] += __p_D5nj_1_states[46] - -84, __p_D5nj_1_states[43] += __p_D5nj_1_states[60] - 124, __p_D5nj_1_states[49] += __p_D5nj_1_states[74] - -1087, __p_D5nj_1_states[50] += __p_D5nj_1_states[62] - -1978, __p_D5nj_1_states[57] += __p_D5nj_1_states[7] - 8103, __p_D5nj_1_states[68] += __p_D5nj_1_states[27] - 119, __p_D5nj_1_states[79] += __p_D5nj_1_states[77] - 1149;
          break;
        }
        __p_D5nj_1_states[5] += __p_D5nj_1_states[65] - 607, __p_D5nj_1_states[15] += __p_D5nj_1_states[71] - -2255, __p_D5nj_1_states[29] += __p_D5nj_1_states[31] - 4132, __p_D5nj_1_states[37] += __p_D5nj_1_states[77] - -238, __p_D5nj_1_states[43] += __p_D5nj_1_states[55] - 16, __p_D5nj_1_states[49] += __p_D5nj_1_states[9] - 27, __p_D5nj_1_states[50] += __p_D5nj_1_states[71] - 41, __p_D5nj_1_states[57] += __p_D5nj_1_states[1] - -190, __p_D5nj_1_states[68] += __p_D5nj_1_states[32] - 209, __p_D5nj_1_states[79] += __p_D5nj_1_states[16] - 1429;
        break;
      case -298:
      case -400:
      case __p_D5nj_1_states[32] - 229:
        if (__p_D5nj_1_states[79] == -786) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[23] - -88, __p_D5nj_1_states[15] += __p_D5nj_1_states[30] - 237, __p_D5nj_1_states[29] += __p_D5nj_1_states[37] - -721, __p_D5nj_1_states[37] += __p_D5nj_1_states[23] - 5846, __p_D5nj_1_states[43] += __p_D5nj_1_states[77] - 60, __p_D5nj_1_states[49] += __p_D5nj_1_states[44] - 740, __p_D5nj_1_states[50] += __p_D5nj_1_states[0] - -249, __p_D5nj_1_states[57] += __p_D5nj_1_states[49] - 174, __p_D5nj_1_states[68] += __p_D5nj_1_states[71] - -227, __p_D5nj_1_states[79] += __p_D5nj_1_states[19] - -6402;
          break;
        }
        if (!(__p_D5nj_1_states[__p_D5nj_1_states[27] + -222] != 866)) {
          __p_D5nj_1_states[5] += __p_D5nj_1_states[38] - 1974, __p_D5nj_1_states[15] += __p_D5nj_1_states[7] - 935, __p_D5nj_1_states[29] += __p_D5nj_1_states[15] - 2084, __p_D5nj_1_states[37] += __p_D5nj_1_states[85] - -543, __p_D5nj_1_states[43] += __p_D5nj_1_states[59] - 674, __p_D5nj_1_states[49] += __p_D5nj_1_states[4] - -1139, __p_D5nj_1_states[50] += __p_D5nj_1_states[58] - -323, __p_D5nj_1_states[57] += __p_D5nj_1_states[37] - 7507, __p_D5nj_1_states[68] += __p_D5nj_1_states[11] - -964, __p_D5nj_1_states[79] += __p_D5nj_1_states[40] - -7709;
          break;
        }
        __p_D5nj_1_states[5] += __p_D5nj_1_states[69] - 995, __p_D5nj_1_states[15] += __p_D5nj_1_states[90] - 955, __p_D5nj_1_states[29] += __p_D5nj_1_states[12] - 5138, __p_D5nj_1_states[37] += __p_D5nj_1_states[5] - -710, __p_D5nj_1_states[43] += __p_D5nj_1_states[7] - 1065, __p_D5nj_1_states[49] += __p_D5nj_1_states[40] - -482, __p_D5nj_1_states[50] += __p_D5nj_1_states[57] - -1010, __p_D5nj_1_states[57] += __p_D5nj_1_states[19] - -1086, __p_D5nj_1_states[68] += __p_D5nj_1_states[35] - -67, __p_D5nj_1_states[79] += __p_D5nj_1_states[62] - -6916;
        break;
      case 154:
      case -89:
      case -258:
        __p_D5nj_1_states[5] += __p_D5nj_1_states[68] - -1203, __p_D5nj_1_states[15] += __p_D5nj_1_states[16] - 345, __p_D5nj_1_states[29] += __p_D5nj_1_states[20] - -926, __p_D5nj_1_states[37] += __p_D5nj_1_states[31] - -1923, __p_D5nj_1_states[43] += __p_D5nj_1_states[86] - 410, __p_D5nj_1_states[49] += __p_D5nj_1_states[32] - 316, __p_D5nj_1_states[50] += __p_D5nj_1_states[88] - -1000, __p_D5nj_1_states[57] += __p_D5nj_1_states[87] - 858, __p_D5nj_1_states[68] += __p_D5nj_1_states[69] - 7419, __p_D5nj_1_states[79] += __p_D5nj_1_states[87] - -3988;
        break;
      case __p_D5nj_1_states[10] - -481:
      case 927:
        for (__p_D5nj_1_scope["XTokakV"]["DhGcUT"] = 0; __p_D5nj_1_scope["XTokakV"]["DhGcUT"] < __p_D5nj_1_scope["XTokakV"]["bcnccv"][__p_qttx_cff_xor(__p_D5nj_1_states[62] + 714849, 126, 6)]; __p_D5nj_1_scope["XTokakV"]["DhGcUT"]++) {
          console[__p_qttx_cff_xor(__p_D5nj_1_states[84] + 91869, 138, 3)]((1, __p_D5nj_1_scope["XTokakV"]["kefziH"])(__p_D5nj_1_scope["XTokakV"]["bcnccv"][__p_D5nj_1_scope["XTokakV"]["DhGcUT"]]));
        }
        return console[__p_qttx_cff_xor(__p_D5nj_1_states[89] + 3494, 147, 3)](__p_qttx_cff_xor(__p_D5nj_1_states[75] + 907181, 157, 10) + __p_D5nj_1_scope["XTokakV"]["bcnccv"][__p_qttx_cff_xor(__p_D5nj_1_states[81] + 178660, 167, 6)] + __p_qttx_cff_xor(__p_D5nj_1_states[24] + 203660, 177, 7));
        __p_D5nj_1_states[5] += __p_D5nj_1_states[18] - -351, __p_D5nj_1_states[15] += __p_D5nj_1_states[18] - -263, __p_D5nj_1_states[29] += __p_D5nj_1_states[93] - 946, __p_D5nj_1_states[37] += __p_D5nj_1_states[43] - 674, __p_D5nj_1_states[43] += __p_D5nj_1_states[60] - 1062, __p_D5nj_1_states[49] += __p_D5nj_1_states[47] - -2050, __p_D5nj_1_states[50] += __p_D5nj_1_states[80] - 421, __p_D5nj_1_states[57] += __p_D5nj_1_states[8] - 1816, __p_D5nj_1_states[68] += __p_D5nj_1_states[46] - -7268, __p_D5nj_1_states[79] += __p_D5nj_1_states[59] - 6605;
        break;
      case 972:
      case __p_D5nj_1_states[2] - 484:
        [__p_D5nj_1_scope[__p_qttx_cff_xor(__p_D5nj_1_states[15] + 66890, 66, __p_D5nj_1_states[61] + -722)][__p_qttx_cff_xor(__p_D5nj_1_states[55] + 577202, 77, 6)]] = __p_D5nj_1__arg;
        return __p_qttx_cff_xor(__p_D5nj_1_states[7] + 621933, 88, 7) + __p_D5nj_1_scope["Nj_pZdW"]["o2GtVB"];
        return undefined;
        if (__p_D5nj_1_states[__p_D5nj_1_states[59] + -515] == 618) {
;
          break;
        }
    }
  }
}
__p_D5nj_1_main([...__p_0KFW_cff_slice(0, 5), -158, ...__p_0KFW_cff_slice(6, 15), -907, ...__p_0KFW_cff_slice(16, 29), -4868, ...__p_0KFW_cff_slice(30, 37), 159, ...__p_0KFW_cff_slice(38, 43), -737, ...__p_0KFW_cff_slice(44, 49), 63, -35, ...__p_0KFW_cff_slice(51, 57), -247, ...__p_0KFW_cff_slice(58, 68), 108, ...__p_0KFW_cff_slice(69, 79), -447, ...__p_0KFW_cff_slice(80, 94)]);
