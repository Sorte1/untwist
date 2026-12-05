function __p_I1IE_cff_hash(int) {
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
var __p_ysBb_cff_sequence = [-319, 551, 830, -979, -375, 591, 534, 307, -551, -487, 567, 701, -517, -607, -131, 297, 214, -530, 651, -813, 883, -103, -172, 403, -802, -366, -279, -457, 969, -536, 839, 236, -743, -447, 175, -284, 453, -910, -112, 583, -636, -669, 571, -553, -432, -552, 783, -180, 680, -605, 312, 335, -92, 892, 205, -436, 767, 65, 768, 531, 673, 27, 92, -517, -216, -792, -270, -409, -791, 428, 990, 688, -947, 919, -568, -533, -705, 469, -399, 140, -779, 249, 97, -735, -476, 297, -430, -532, 347, -316, 187, -222, -941, -716, -183, 313, 32, -414, 602, -501, 335, 684, -129, -919, 478, -1, 732],
  __p_g1Lm_strings = "1T*6LpAw51VM/8T|u$&9<$LEBZgu-qKRA{mniS+OI^8~KdU89%'BFEk\"v*&C`pCw~\\EKkQ6tW!+T]q?OPP]tLHHlK*-63X(*c|UJUmbwk?;4??T/l7r/U_4(l<UP<})^'+3ks8fNWj0Duu^'/_RY/m/&USR%/2%ZW=raK=V?l\\D|@Jrm3r$WS{0Q<Nb2Eiw0(4q +w{7e$n82uyT54tBJ<~R3m?:m`>7]&z!";
function __p_30Qm_cff_xor(key, start, length) {
  for (var result = '', i = 0; i < length; i++) {
    key = key + 0x9e3779b9 | 0;
    var ks = ((key ^ key >>> 13) % 95 + 95) % 95;
    var normalized = __p_g1Lm_strings["charCodeAt"](start + i) - 32;
    var shifted = ((normalized - ks) % 95 + 95) % 95;
    result += String.fromCharCode(shifted + 32);
  }
  return result;
}
function __p_1gyZ_cff_sum(array) {
  for (var sum = 0, i = 0; i < array["length"]; i++) {
    sum += array[i];
  }
  return sum;
}
function __p_NjHt_cff_slice(min, max) {
  return __p_ysBb_cff_sequence["slice"](min, max);
}
function __p_dHEC_1_main(__p_dHEC_1_states, __p_dHEC_1_scope = {
  ["tZqiSim"]: {}
}, __p_dHEC_1_runtime, __p_dHEC_1__arg) {
  while (__p_1gyZ_cff_sum(__p_dHEC_1_states) !== 974) {
    switch (__p_1gyZ_cff_sum(__p_dHEC_1_states)) {
      case 91:
      case -420:
        __p_dHEC_1_scope["tZqiSim"]["Y_QBk8b"] = function (...__p_MtrM) {
          return __p_dHEC_1_main([...__p_NjHt_cff_slice(0, 6), 684, ...__p_NjHt_cff_slice(7, 11), 569, ...__p_NjHt_cff_slice(12, 24), -922, ...__p_NjHt_cff_slice(25, 27), 437, 432, ...__p_NjHt_cff_slice(29, 49), 4150, ...__p_NjHt_cff_slice(50, 78), -726, 140, 6, ...__p_NjHt_cff_slice(81, 85), -436, ...__p_NjHt_cff_slice(86, 94), -521, ...__p_NjHt_cff_slice(95, 99)], {
            ["tZqiSim"]: __p_dHEC_1_scope["tZqiSim"],
            ["UGKlIMJ"]: {}
          }, __p_dHEC_1_runtime, __p_MtrM);
        };
        __p_dHEC_1_scope["tZqiSim"]["VoT80Vd"] = [__p_dHEC_1_states[37] + 913, __p_dHEC_1_states[12] + 521, __p_dHEC_1_states[26] + 284];
        if (!(__p_dHEC_1_states[9] == -487)) {
          __p_dHEC_1_states[6] += __p_dHEC_1_states[34] - 3997, __p_dHEC_1_states[11] += __p_dHEC_1_states[77] - 599, __p_dHEC_1_states[24] += __p_dHEC_1_states[46] - -63, __p_dHEC_1_states[27] += __p_dHEC_1_states[11] - 142, __p_dHEC_1_states[28] += __p_dHEC_1_states[69] - 235, __p_dHEC_1_states[49] += __p_dHEC_1_states[94] - 371, __p_dHEC_1_states[78] += __p_dHEC_1_states[41] - -2408, __p_dHEC_1_states[80] += __p_dHEC_1_states[91] - 224, __p_dHEC_1_states[85] += __p_dHEC_1_states[1] - -23, __p_dHEC_1_states[94] += __p_dHEC_1_states[45] - -1280;
          break;
        }
        if (__p_dHEC_1_states[__p_dHEC_1_states[32] + 766] < -273) {
          __p_dHEC_1_states[6] += __p_dHEC_1_states[37] - 1745, __p_dHEC_1_states[11] += __p_dHEC_1_states[63] - 1097, __p_dHEC_1_states[24] += __p_dHEC_1_states[60] - 783, __p_dHEC_1_states[27] += __p_dHEC_1_states[82] - 1119, __p_dHEC_1_states[28] += __p_dHEC_1_states[80] - -824, __p_dHEC_1_states[49] += __p_dHEC_1_states[47] - -2300, __p_dHEC_1_states[78] += __p_dHEC_1_states[19] - -2688, __p_dHEC_1_states[80] += __p_dHEC_1_states[16] - 274, __p_dHEC_1_states[85] += __p_dHEC_1_states[1] - -663, __p_dHEC_1_states[94] += __p_dHEC_1_states[43] - -923;
          break;
        }
        if (!(__p_dHEC_1_states[__p_dHEC_1_states[85] + 537] != __p_dHEC_1_states[66] + 713)) {
          __p_dHEC_1_states[6] += __p_dHEC_1_states[94] - 3862, __p_dHEC_1_states[11] += __p_dHEC_1_states[96] - 162, __p_dHEC_1_states[24] += __p_dHEC_1_states[52] - -938, __p_dHEC_1_states[27] += __p_dHEC_1_states[4] - -988, __p_dHEC_1_states[28] += __p_dHEC_1_states[68] - -984, __p_dHEC_1_states[49] += __p_dHEC_1_states[42] - 902, __p_dHEC_1_states[78] += __p_dHEC_1_states[26] - -2018, __p_dHEC_1_states[80] += __p_dHEC_1_states[93] - -270, __p_dHEC_1_states[85] += __p_dHEC_1_states[53] - 318, __p_dHEC_1_states[94] += __p_dHEC_1_states[58] - 40;
          break;
        }
        __p_dHEC_1_states[6] += __p_dHEC_1_states[13] - 3215, __p_dHEC_1_states[11] += __p_dHEC_1_states[1] - 681, __p_dHEC_1_states[24] += __p_dHEC_1_states[3] - -1825, __p_dHEC_1_states[27] += __p_dHEC_1_states[26] - -892, __p_dHEC_1_states[28] += __p_dHEC_1_states[14] - -324, __p_dHEC_1_states[49] += __p_dHEC_1_states[58] - 1099, __p_dHEC_1_states[78] += __p_dHEC_1_states[35] - -2023, __p_dHEC_1_states[80] += __p_dHEC_1_states[43] - -107, __p_dHEC_1_states[85] += __p_dHEC_1_states[59] - -43, __p_dHEC_1_states[94] += __p_dHEC_1_states[31] - -492;
        break;
      case 674:
        console[__p_30Qm_cff_xor(__p_dHEC_1_states[92] + 156376, 197, 3)](__p_30Qm_cff_xor(__p_dHEC_1_states[45] + 786598, 205, 9), __p_dHEC_1_scope["tZqiSim"]["jKBOIl"], __p_dHEC_1_scope["tZqiSim"]["jKBOIl"] / 2);
        return console[__p_30Qm_cff_xor(__p_dHEC_1_states[53] + 229785, 215, 3)](__p_30Qm_cff_xor(__p_dHEC_1_states[6] + 708697, 221, 5), 2 * (__p_dHEC_1_states[88] + -344) + 4, (8 - 3) * (__p_dHEC_1_states[5] + -589 + (__p_dHEC_1_states[79] + -139)), 100 / 8 - 0.5);
        __p_dHEC_1_states[6] += __p_dHEC_1_states[33] - 1250, __p_dHEC_1_states[11] += __p_dHEC_1_states[12] - -1556, __p_dHEC_1_states[24] += __p_dHEC_1_states[39] - 515, __p_dHEC_1_states[27] += __p_dHEC_1_states[90] - -875, __p_dHEC_1_states[28] += __p_dHEC_1_states[22] - 1142, __p_dHEC_1_states[49] += __p_dHEC_1_states[81] - -2673, __p_dHEC_1_states[78] += __p_dHEC_1_states[27] - 1856, __p_dHEC_1_states[80] += __p_dHEC_1_states[90] - -190, __p_dHEC_1_states[85] += __p_dHEC_1_states[8] - -443, __p_dHEC_1_states[94] += __p_dHEC_1_states[68] - -451;
        break;
      case __p_dHEC_1_states[57] - 36:
        __p_dHEC_1_states[6] += __p_dHEC_1_states[35] - 4235, __p_dHEC_1_states[11] += __p_dHEC_1_states[40] - -1314, __p_dHEC_1_states[24] += __p_dHEC_1_states[39] - -35, __p_dHEC_1_states[27] += __p_dHEC_1_states[48] - 274, __p_dHEC_1_states[28] += __p_dHEC_1_states[59] - 164, __p_dHEC_1_states[49] += __p_dHEC_1_states[59] - 275, __p_dHEC_1_states[78] += __p_dHEC_1_states[96] - -1734, __p_dHEC_1_states[80] += __p_dHEC_1_states[5] - 1526, __p_dHEC_1_states[85] += __p_dHEC_1_states[53] - 711, __p_dHEC_1_states[94] += __p_dHEC_1_states[36] - -244;
        break;
      case 74:
        [__p_dHEC_1_scope[__p_30Qm_cff_xor(__p_dHEC_1_states[42] + 116271, __p_dHEC_1_states[36] + -407, __p_dHEC_1_states[49] + -4143)][__p_30Qm_cff_xor(__p_dHEC_1_states[__p_dHEC_1_states[13] + 692] + 616652, __p_dHEC_1_states[55] + 497, 6)], __p_dHEC_1_scope["UGKlIMJ"]["nnp3sxu"]] = __p_dHEC_1__arg;
        return __p_dHEC_1_scope["UGKlIMJ"]["xOtknV"] * __p_dHEC_1_scope["UGKlIMJ"]["nnp3sxu"];
        return undefined;
      case -459:
      case __p_dHEC_1_states[54] - 435:
        __p_dHEC_1_states[6] += __p_dHEC_1_states[85] - 993, __p_dHEC_1_states[11] += __p_dHEC_1_states[21] - 296, __p_dHEC_1_states[24] += __p_dHEC_1_states[60] - 499, __p_dHEC_1_states[27] += __p_dHEC_1_states[58] - -1048, __p_dHEC_1_states[28] += __p_dHEC_1_states[9] - -1859, __p_dHEC_1_states[49] += __p_dHEC_1_states[7] - -1325, __p_dHEC_1_states[78] += __p_dHEC_1_states[23] - -319, __p_dHEC_1_states[80] += __p_dHEC_1_states[76] - 48, __p_dHEC_1_states[85] += __p_dHEC_1_states[12] - -2192, __p_dHEC_1_states[94] += __p_dHEC_1_states[92] - 3107;
        break;
      case -456:
        __p_dHEC_1_scope["tZqiSim"]["jKBOIl"] = __p_dHEC_1_scope[__p_30Qm_cff_xor(__p_dHEC_1_states[11] + 781650, 102, 7)][__p_30Qm_cff_xor(__p_dHEC_1_states[49] + 52785, 115, 7)][__p_dHEC_1_states[46] + -783] + __p_dHEC_1_scope[__p_30Qm_cff_xor(__p_dHEC_1_states[53] + 465905, 125, 7)][__p_30Qm_cff_xor(__p_dHEC_1_states[90] + 455226, 133, 7)][__p_dHEC_1_states[9] + 488] + __p_dHEC_1_scope[__p_30Qm_cff_xor(__p_dHEC_1_states[15] + 718202, 140, 7)][__p_30Qm_cff_xor(__p_dHEC_1_states[23] + 740816, 154, 7)][__p_dHEC_1_scope[__p_30Qm_cff_xor(__p_dHEC_1_states[71] + 385298, 163, 7)][__p_30Qm_cff_xor(__p_dHEC_1_states[97] + 793661, 177, 7)][__p_30Qm_cff_xor(__p_dHEC_1_states[23] + 717455, 91, 6)] - 1];
        console[__p_30Qm_cff_xor(__p_dHEC_1_states[9] + 928497, 185, 3)](__p_30Qm_cff_xor(__p_dHEC_1_states[19] + 149527, 190, 4), (1, __p_dHEC_1_scope["tZqiSim"]["Y_QBk8b"])(3, 4), (__p_dHEC_1_states[28] + -35) * 4, 10 / (__p_dHEC_1_states[28] + -34), __p_dHEC_1_states[41] + 676 - (__p_dHEC_1_states[83] + 744), 1 + 2);
        __p_dHEC_1_states[6] += __p_dHEC_1_states[78] - -316, __p_dHEC_1_states[11] += __p_dHEC_1_states[87] - 952, __p_dHEC_1_states[24] += __p_dHEC_1_states[20] - 1839, __p_dHEC_1_states[27] += __p_dHEC_1_states[81] - 1884, __p_dHEC_1_states[28] += __p_dHEC_1_states[44] - -1215, __p_dHEC_1_states[49] += __p_dHEC_1_states[7] - -2144, __p_dHEC_1_states[78] += __p_dHEC_1_states[42] - 435, __p_dHEC_1_states[80] += __p_dHEC_1_states[16] - -172, __p_dHEC_1_states[85] += __p_dHEC_1_states[68] - -1431, __p_dHEC_1_states[94] += __p_dHEC_1_states[34] - 533;
        break;
      case -376:
      case __p_dHEC_1_states[57] - -834:
      case -822:
        __p_dHEC_1_states[6] += __p_dHEC_1_states[71] - 1590, __p_dHEC_1_states[11] += __p_dHEC_1_states[84] - -1847, __p_dHEC_1_states[24] += __p_dHEC_1_states[89] - 1079, __p_dHEC_1_states[27] += __p_dHEC_1_states[60] - -270, __p_dHEC_1_states[28] += __p_dHEC_1_states[58] - 950, __p_dHEC_1_states[49] += __p_dHEC_1_states[31] - -1462, __p_dHEC_1_states[78] += __p_dHEC_1_states[49] - 5199, __p_dHEC_1_states[80] += __p_dHEC_1_states[54] - -311, __p_dHEC_1_states[85] += __p_dHEC_1_states[52] - -1056, __p_dHEC_1_states[94] += __p_dHEC_1_states[78] - -253;
        break;
      case 371:
        if (__p_dHEC_1_states[92] != -941) {
          __p_dHEC_1_states[6] += __p_dHEC_1_states[44] - -2258, __p_dHEC_1_states[11] += __p_dHEC_1_states[72] - 258, __p_dHEC_1_states[24] += __p_dHEC_1_states[13] - -1141, __p_dHEC_1_states[27] += __p_dHEC_1_states[98] - 2475, __p_dHEC_1_states[28] += __p_dHEC_1_states[97] - -623, __p_dHEC_1_states[49] += __p_dHEC_1_states[90] - -841, __p_dHEC_1_states[78] += __p_dHEC_1_states[44] - -900, __p_dHEC_1_states[80] += __p_dHEC_1_states[91] - -138, __p_dHEC_1_states[85] += __p_dHEC_1_states[58] - 1143, __p_dHEC_1_states[94] += __p_dHEC_1_states[52] - 133;
          break;
        }
        __p_dHEC_1_states[6] += __p_dHEC_1_states[63] - -646, __p_dHEC_1_states[11] += __p_dHEC_1_states[43] - -387, __p_dHEC_1_states[24] += __p_dHEC_1_states[63] - -1119, __p_dHEC_1_states[27] += __p_dHEC_1_states[53] - 1703, __p_dHEC_1_states[28] += __p_dHEC_1_states[33] - 658, __p_dHEC_1_states[49] += __p_dHEC_1_states[34] - -3775, __p_dHEC_1_states[78] += __p_dHEC_1_states[31] - 1477, __p_dHEC_1_states[80] += __p_dHEC_1_states[14] - -424, __p_dHEC_1_states[85] += __p_dHEC_1_states[10] - 1050, __p_dHEC_1_states[94] += __p_dHEC_1_states[97] - 151;
        break;
    }
  }
}
__p_dHEC_1_main([...__p_NjHt_cff_slice(0, 6), 3606, ...__p_NjHt_cff_slice(7, 11), 885, ...__p_NjHt_cff_slice(12, 24), 149, ...__p_NjHt_cff_slice(25, 27), 107, -155, ...__p_NjHt_cff_slice(29, 49), -206, ...__p_NjHt_cff_slice(50, 78), -888, 140, 152, ...__p_NjHt_cff_slice(81, 85), -511, ...__p_NjHt_cff_slice(86, 94), 40, ...__p_NjHt_cff_slice(95, 99)]);
