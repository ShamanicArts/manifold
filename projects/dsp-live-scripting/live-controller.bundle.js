"use strict";
var ManifoldProject = (() => {
  var __defProp = Object.defineProperty;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  var __typeError = (msg) => {
    throw TypeError(msg);
  };
  var __defNormalProp = (obj, key, value) => key in obj ? __defProp(obj, key, { enumerable: true, configurable: true, writable: true, value }) : obj[key] = value;
  var __export = (target, all) => {
    for (var name3 in all)
      __defProp(target, name3, { get: all[name3], enumerable: true });
  };
  var __copyProps = (to, from, except, desc) => {
    if (from && typeof from === "object" || typeof from === "function") {
      for (let key of __getOwnPropNames(from))
        if (!__hasOwnProp.call(to, key) && key !== except)
          __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
    }
    return to;
  };
  var __toCommonJS = (mod) => __copyProps(__defProp({}, "__esModule", { value: true }), mod);
  var __publicField = (obj, key, value) => __defNormalProp(obj, typeof key !== "symbol" ? key + "" : key, value);
  var __accessCheck = (obj, member3, msg) => member3.has(obj) || __typeError("Cannot " + msg);
  var __privateGet = (obj, member3, getter) => (__accessCheck(obj, member3, "read from private field"), getter ? getter.call(obj) : member3.get(obj));
  var __privateAdd = (obj, member3, value) => member3.has(obj) ? __typeError("Cannot add the same private member more than once") : member3 instanceof WeakSet ? member3.add(obj) : member3.set(obj, value);
  var __privateSet = (obj, member3, value, setter) => (__accessCheck(obj, member3, "write to private field"), setter ? setter.call(obj, value) : member3.set(obj, value), value);
  var __privateMethod = (obj, member3, method) => (__accessCheck(obj, member3, "access private method"), method);
  var __privateWrapper = (obj, member3, setter, getter) => ({
    set _(value) {
      __privateSet(obj, member3, value, setter);
    },
    get _() {
      return __privateGet(obj, member3, getter);
    }
  });

  // packages/manifold/examples/live-primitives-controller.mjs
  var live_primitives_controller_exports = {};
  __export(live_primitives_controller_exports, {
    createProject: () => createProject,
    restoreProject: () => restoreProject
  });

  // packages/manifold/node_modules/acorn/dist/acorn.mjs
  var astralIdentifierCodes = [509, 0, 227, 0, 150, 4, 294, 9, 1368, 2, 2, 1, 6, 3, 41, 2, 5, 0, 166, 1, 574, 3, 9, 9, 7, 9, 32, 4, 318, 1, 80, 3, 71, 10, 50, 3, 123, 2, 54, 14, 32, 10, 3, 1, 11, 3, 46, 10, 8, 0, 46, 9, 7, 2, 37, 13, 2, 9, 6, 1, 45, 0, 13, 2, 49, 13, 9, 3, 2, 11, 83, 11, 7, 0, 3, 0, 158, 11, 6, 9, 7, 3, 56, 1, 2, 6, 3, 1, 3, 2, 10, 0, 11, 1, 3, 6, 4, 4, 68, 8, 2, 0, 3, 0, 2, 3, 2, 4, 2, 0, 15, 1, 83, 17, 10, 9, 5, 0, 82, 19, 13, 9, 214, 6, 3, 8, 28, 1, 83, 16, 16, 9, 82, 12, 9, 9, 7, 19, 58, 14, 5, 9, 243, 14, 166, 9, 71, 5, 2, 1, 3, 3, 2, 0, 2, 1, 13, 9, 120, 6, 3, 6, 4, 0, 29, 9, 41, 6, 2, 3, 9, 0, 10, 10, 47, 15, 343, 9, 54, 7, 2, 7, 17, 9, 57, 21, 2, 13, 123, 5, 4, 0, 2, 1, 2, 6, 2, 0, 9, 9, 49, 4, 2, 1, 2, 4, 9, 9, 330, 3, 10, 1, 2, 0, 49, 6, 4, 4, 14, 10, 5350, 0, 7, 14, 11465, 27, 2343, 9, 87, 9, 39, 4, 60, 6, 26, 9, 535, 9, 470, 0, 2, 54, 8, 3, 82, 0, 12, 1, 19628, 1, 4178, 9, 519, 45, 3, 22, 543, 4, 4, 5, 9, 7, 3, 6, 31, 3, 149, 2, 1418, 49, 513, 54, 5, 49, 9, 0, 15, 0, 23, 4, 2, 14, 1361, 6, 2, 16, 3, 6, 2, 1, 2, 4, 101, 0, 161, 6, 10, 9, 357, 0, 62, 13, 499, 13, 245, 1, 2, 9, 726, 6, 110, 6, 6, 9, 4759, 9, 787719, 239];
  var astralIdentifierStartCodes = [0, 11, 2, 25, 2, 18, 2, 1, 2, 14, 3, 13, 35, 122, 70, 52, 268, 28, 4, 48, 48, 31, 14, 29, 6, 37, 11, 29, 3, 35, 5, 7, 2, 4, 43, 157, 19, 35, 5, 35, 5, 39, 9, 51, 13, 10, 2, 14, 2, 6, 2, 1, 2, 10, 2, 14, 2, 6, 2, 1, 4, 51, 13, 310, 10, 21, 11, 7, 25, 5, 2, 41, 2, 8, 70, 5, 3, 0, 2, 43, 2, 1, 4, 0, 3, 22, 11, 22, 10, 30, 66, 18, 2, 1, 11, 21, 11, 25, 71, 55, 7, 1, 65, 0, 16, 3, 2, 2, 2, 28, 43, 28, 4, 28, 36, 7, 2, 27, 28, 53, 11, 21, 11, 18, 14, 17, 111, 72, 56, 50, 14, 50, 14, 35, 39, 27, 10, 22, 251, 41, 7, 1, 17, 2, 60, 28, 11, 0, 9, 21, 43, 17, 47, 20, 28, 22, 13, 52, 58, 1, 3, 0, 14, 44, 33, 24, 27, 35, 30, 0, 3, 0, 9, 34, 4, 0, 13, 47, 15, 3, 22, 0, 2, 0, 36, 17, 2, 24, 20, 1, 64, 6, 2, 0, 2, 3, 2, 14, 2, 9, 8, 46, 39, 7, 3, 1, 3, 21, 2, 6, 2, 1, 2, 4, 4, 0, 19, 0, 13, 4, 31, 9, 2, 0, 3, 0, 2, 37, 2, 0, 26, 0, 2, 0, 45, 52, 19, 3, 21, 2, 31, 47, 21, 1, 2, 0, 185, 46, 42, 3, 37, 47, 21, 0, 60, 42, 14, 0, 72, 26, 38, 6, 186, 43, 117, 63, 32, 7, 3, 0, 3, 7, 2, 1, 2, 23, 16, 0, 2, 0, 95, 7, 3, 38, 17, 0, 2, 0, 29, 0, 11, 39, 8, 0, 22, 0, 12, 45, 20, 0, 19, 72, 200, 32, 32, 8, 2, 36, 18, 0, 50, 29, 113, 6, 2, 1, 2, 37, 22, 0, 26, 5, 2, 1, 2, 31, 15, 0, 328, 18, 16, 0, 2, 12, 2, 33, 125, 0, 80, 921, 103, 110, 18, 195, 2637, 96, 16, 1071, 18, 5, 26, 3994, 6, 582, 6842, 29, 1763, 568, 8, 30, 18, 78, 18, 29, 19, 47, 17, 3, 32, 20, 6, 18, 433, 44, 212, 63, 129, 74, 6, 0, 67, 12, 65, 1, 2, 0, 29, 6135, 9, 1237, 42, 9, 8936, 3, 2, 6, 2, 1, 2, 290, 16, 0, 30, 2, 3, 0, 15, 3, 9, 395, 2309, 106, 6, 12, 4, 8, 8, 9, 5991, 84, 2, 70, 2, 1, 3, 0, 3, 1, 3, 3, 2, 11, 2, 0, 2, 6, 2, 64, 2, 3, 3, 7, 2, 6, 2, 27, 2, 3, 2, 4, 2, 0, 4, 6, 2, 339, 3, 24, 2, 24, 2, 30, 2, 24, 2, 30, 2, 24, 2, 30, 2, 24, 2, 30, 2, 24, 2, 7, 1845, 30, 7, 5, 262, 61, 147, 44, 11, 6, 17, 0, 322, 29, 19, 43, 485, 27, 229, 29, 3, 0, 496, 6, 2, 3, 2, 1, 2, 14, 2, 196, 60, 67, 8, 0, 1205, 3, 2, 26, 2, 1, 2, 0, 3, 0, 2, 9, 2, 3, 2, 0, 2, 0, 7, 0, 5, 0, 2, 0, 2, 0, 2, 2, 2, 1, 2, 0, 3, 0, 2, 0, 2, 0, 2, 0, 2, 0, 2, 1, 2, 0, 3, 3, 2, 6, 2, 3, 2, 3, 2, 0, 2, 9, 2, 16, 6, 2, 2, 4, 2, 16, 4421, 42719, 33, 4153, 7, 221, 3, 5761, 15, 7472, 16, 621, 2467, 541, 1507, 4938, 6, 4191];
  var nonASCIIidentifierChars = "\u200C\u200D\xB7\u0300-\u036F\u0387\u0483-\u0487\u0591-\u05BD\u05BF\u05C1\u05C2\u05C4\u05C5\u05C7\u0610-\u061A\u064B-\u0669\u0670\u06D6-\u06DC\u06DF-\u06E4\u06E7\u06E8\u06EA-\u06ED\u06F0-\u06F9\u0711\u0730-\u074A\u07A6-\u07B0\u07C0-\u07C9\u07EB-\u07F3\u07FD\u0816-\u0819\u081B-\u0823\u0825-\u0827\u0829-\u082D\u0859-\u085B\u0897-\u089F\u08CA-\u08E1\u08E3-\u0903\u093A-\u093C\u093E-\u094F\u0951-\u0957\u0962\u0963\u0966-\u096F\u0981-\u0983\u09BC\u09BE-\u09C4\u09C7\u09C8\u09CB-\u09CD\u09D7\u09E2\u09E3\u09E6-\u09EF\u09FE\u0A01-\u0A03\u0A3C\u0A3E-\u0A42\u0A47\u0A48\u0A4B-\u0A4D\u0A51\u0A66-\u0A71\u0A75\u0A81-\u0A83\u0ABC\u0ABE-\u0AC5\u0AC7-\u0AC9\u0ACB-\u0ACD\u0AE2\u0AE3\u0AE6-\u0AEF\u0AFA-\u0AFF\u0B01-\u0B03\u0B3C\u0B3E-\u0B44\u0B47\u0B48\u0B4B-\u0B4D\u0B55-\u0B57\u0B62\u0B63\u0B66-\u0B6F\u0B82\u0BBE-\u0BC2\u0BC6-\u0BC8\u0BCA-\u0BCD\u0BD7\u0BE6-\u0BEF\u0C00-\u0C04\u0C3C\u0C3E-\u0C44\u0C46-\u0C48\u0C4A-\u0C4D\u0C55\u0C56\u0C62\u0C63\u0C66-\u0C6F\u0C81-\u0C83\u0CBC\u0CBE-\u0CC4\u0CC6-\u0CC8\u0CCA-\u0CCD\u0CD5\u0CD6\u0CE2\u0CE3\u0CE6-\u0CEF\u0CF3\u0D00-\u0D03\u0D3B\u0D3C\u0D3E-\u0D44\u0D46-\u0D48\u0D4A-\u0D4D\u0D57\u0D62\u0D63\u0D66-\u0D6F\u0D81-\u0D83\u0DCA\u0DCF-\u0DD4\u0DD6\u0DD8-\u0DDF\u0DE6-\u0DEF\u0DF2\u0DF3\u0E31\u0E34-\u0E3A\u0E47-\u0E4E\u0E50-\u0E59\u0EB1\u0EB4-\u0EBC\u0EC8-\u0ECE\u0ED0-\u0ED9\u0F18\u0F19\u0F20-\u0F29\u0F35\u0F37\u0F39\u0F3E\u0F3F\u0F71-\u0F84\u0F86\u0F87\u0F8D-\u0F97\u0F99-\u0FBC\u0FC6\u102B-\u103E\u1040-\u1049\u1056-\u1059\u105E-\u1060\u1062-\u1064\u1067-\u106D\u1071-\u1074\u1082-\u108D\u108F-\u109D\u135D-\u135F\u1369-\u1371\u1712-\u1715\u1732-\u1734\u1752\u1753\u1772\u1773\u17B4-\u17D3\u17DD\u17E0-\u17E9\u180B-\u180D\u180F-\u1819\u18A9\u1920-\u192B\u1930-\u193B\u1946-\u194F\u19D0-\u19DA\u1A17-\u1A1B\u1A55-\u1A5E\u1A60-\u1A7C\u1A7F-\u1A89\u1A90-\u1A99\u1AB0-\u1ABD\u1ABF-\u1ACE\u1B00-\u1B04\u1B34-\u1B44\u1B50-\u1B59\u1B6B-\u1B73\u1B80-\u1B82\u1BA1-\u1BAD\u1BB0-\u1BB9\u1BE6-\u1BF3\u1C24-\u1C37\u1C40-\u1C49\u1C50-\u1C59\u1CD0-\u1CD2\u1CD4-\u1CE8\u1CED\u1CF4\u1CF7-\u1CF9\u1DC0-\u1DFF\u200C\u200D\u203F\u2040\u2054\u20D0-\u20DC\u20E1\u20E5-\u20F0\u2CEF-\u2CF1\u2D7F\u2DE0-\u2DFF\u302A-\u302F\u3099\u309A\u30FB\uA620-\uA629\uA66F\uA674-\uA67D\uA69E\uA69F\uA6F0\uA6F1\uA802\uA806\uA80B\uA823-\uA827\uA82C\uA880\uA881\uA8B4-\uA8C5\uA8D0-\uA8D9\uA8E0-\uA8F1\uA8FF-\uA909\uA926-\uA92D\uA947-\uA953\uA980-\uA983\uA9B3-\uA9C0\uA9D0-\uA9D9\uA9E5\uA9F0-\uA9F9\uAA29-\uAA36\uAA43\uAA4C\uAA4D\uAA50-\uAA59\uAA7B-\uAA7D\uAAB0\uAAB2-\uAAB4\uAAB7\uAAB8\uAABE\uAABF\uAAC1\uAAEB-\uAAEF\uAAF5\uAAF6\uABE3-\uABEA\uABEC\uABED\uABF0-\uABF9\uFB1E\uFE00-\uFE0F\uFE20-\uFE2F\uFE33\uFE34\uFE4D-\uFE4F\uFF10-\uFF19\uFF3F\uFF65";
  var nonASCIIidentifierStartChars = "\xAA\xB5\xBA\xC0-\xD6\xD8-\xF6\xF8-\u02C1\u02C6-\u02D1\u02E0-\u02E4\u02EC\u02EE\u0370-\u0374\u0376\u0377\u037A-\u037D\u037F\u0386\u0388-\u038A\u038C\u038E-\u03A1\u03A3-\u03F5\u03F7-\u0481\u048A-\u052F\u0531-\u0556\u0559\u0560-\u0588\u05D0-\u05EA\u05EF-\u05F2\u0620-\u064A\u066E\u066F\u0671-\u06D3\u06D5\u06E5\u06E6\u06EE\u06EF\u06FA-\u06FC\u06FF\u0710\u0712-\u072F\u074D-\u07A5\u07B1\u07CA-\u07EA\u07F4\u07F5\u07FA\u0800-\u0815\u081A\u0824\u0828\u0840-\u0858\u0860-\u086A\u0870-\u0887\u0889-\u088E\u08A0-\u08C9\u0904-\u0939\u093D\u0950\u0958-\u0961\u0971-\u0980\u0985-\u098C\u098F\u0990\u0993-\u09A8\u09AA-\u09B0\u09B2\u09B6-\u09B9\u09BD\u09CE\u09DC\u09DD\u09DF-\u09E1\u09F0\u09F1\u09FC\u0A05-\u0A0A\u0A0F\u0A10\u0A13-\u0A28\u0A2A-\u0A30\u0A32\u0A33\u0A35\u0A36\u0A38\u0A39\u0A59-\u0A5C\u0A5E\u0A72-\u0A74\u0A85-\u0A8D\u0A8F-\u0A91\u0A93-\u0AA8\u0AAA-\u0AB0\u0AB2\u0AB3\u0AB5-\u0AB9\u0ABD\u0AD0\u0AE0\u0AE1\u0AF9\u0B05-\u0B0C\u0B0F\u0B10\u0B13-\u0B28\u0B2A-\u0B30\u0B32\u0B33\u0B35-\u0B39\u0B3D\u0B5C\u0B5D\u0B5F-\u0B61\u0B71\u0B83\u0B85-\u0B8A\u0B8E-\u0B90\u0B92-\u0B95\u0B99\u0B9A\u0B9C\u0B9E\u0B9F\u0BA3\u0BA4\u0BA8-\u0BAA\u0BAE-\u0BB9\u0BD0\u0C05-\u0C0C\u0C0E-\u0C10\u0C12-\u0C28\u0C2A-\u0C39\u0C3D\u0C58-\u0C5A\u0C5D\u0C60\u0C61\u0C80\u0C85-\u0C8C\u0C8E-\u0C90\u0C92-\u0CA8\u0CAA-\u0CB3\u0CB5-\u0CB9\u0CBD\u0CDD\u0CDE\u0CE0\u0CE1\u0CF1\u0CF2\u0D04-\u0D0C\u0D0E-\u0D10\u0D12-\u0D3A\u0D3D\u0D4E\u0D54-\u0D56\u0D5F-\u0D61\u0D7A-\u0D7F\u0D85-\u0D96\u0D9A-\u0DB1\u0DB3-\u0DBB\u0DBD\u0DC0-\u0DC6\u0E01-\u0E30\u0E32\u0E33\u0E40-\u0E46\u0E81\u0E82\u0E84\u0E86-\u0E8A\u0E8C-\u0EA3\u0EA5\u0EA7-\u0EB0\u0EB2\u0EB3\u0EBD\u0EC0-\u0EC4\u0EC6\u0EDC-\u0EDF\u0F00\u0F40-\u0F47\u0F49-\u0F6C\u0F88-\u0F8C\u1000-\u102A\u103F\u1050-\u1055\u105A-\u105D\u1061\u1065\u1066\u106E-\u1070\u1075-\u1081\u108E\u10A0-\u10C5\u10C7\u10CD\u10D0-\u10FA\u10FC-\u1248\u124A-\u124D\u1250-\u1256\u1258\u125A-\u125D\u1260-\u1288\u128A-\u128D\u1290-\u12B0\u12B2-\u12B5\u12B8-\u12BE\u12C0\u12C2-\u12C5\u12C8-\u12D6\u12D8-\u1310\u1312-\u1315\u1318-\u135A\u1380-\u138F\u13A0-\u13F5\u13F8-\u13FD\u1401-\u166C\u166F-\u167F\u1681-\u169A\u16A0-\u16EA\u16EE-\u16F8\u1700-\u1711\u171F-\u1731\u1740-\u1751\u1760-\u176C\u176E-\u1770\u1780-\u17B3\u17D7\u17DC\u1820-\u1878\u1880-\u18A8\u18AA\u18B0-\u18F5\u1900-\u191E\u1950-\u196D\u1970-\u1974\u1980-\u19AB\u19B0-\u19C9\u1A00-\u1A16\u1A20-\u1A54\u1AA7\u1B05-\u1B33\u1B45-\u1B4C\u1B83-\u1BA0\u1BAE\u1BAF\u1BBA-\u1BE5\u1C00-\u1C23\u1C4D-\u1C4F\u1C5A-\u1C7D\u1C80-\u1C8A\u1C90-\u1CBA\u1CBD-\u1CBF\u1CE9-\u1CEC\u1CEE-\u1CF3\u1CF5\u1CF6\u1CFA\u1D00-\u1DBF\u1E00-\u1F15\u1F18-\u1F1D\u1F20-\u1F45\u1F48-\u1F4D\u1F50-\u1F57\u1F59\u1F5B\u1F5D\u1F5F-\u1F7D\u1F80-\u1FB4\u1FB6-\u1FBC\u1FBE\u1FC2-\u1FC4\u1FC6-\u1FCC\u1FD0-\u1FD3\u1FD6-\u1FDB\u1FE0-\u1FEC\u1FF2-\u1FF4\u1FF6-\u1FFC\u2071\u207F\u2090-\u209C\u2102\u2107\u210A-\u2113\u2115\u2118-\u211D\u2124\u2126\u2128\u212A-\u2139\u213C-\u213F\u2145-\u2149\u214E\u2160-\u2188\u2C00-\u2CE4\u2CEB-\u2CEE\u2CF2\u2CF3\u2D00-\u2D25\u2D27\u2D2D\u2D30-\u2D67\u2D6F\u2D80-\u2D96\u2DA0-\u2DA6\u2DA8-\u2DAE\u2DB0-\u2DB6\u2DB8-\u2DBE\u2DC0-\u2DC6\u2DC8-\u2DCE\u2DD0-\u2DD6\u2DD8-\u2DDE\u3005-\u3007\u3021-\u3029\u3031-\u3035\u3038-\u303C\u3041-\u3096\u309B-\u309F\u30A1-\u30FA\u30FC-\u30FF\u3105-\u312F\u3131-\u318E\u31A0-\u31BF\u31F0-\u31FF\u3400-\u4DBF\u4E00-\uA48C\uA4D0-\uA4FD\uA500-\uA60C\uA610-\uA61F\uA62A\uA62B\uA640-\uA66E\uA67F-\uA69D\uA6A0-\uA6EF\uA717-\uA71F\uA722-\uA788\uA78B-\uA7CD\uA7D0\uA7D1\uA7D3\uA7D5-\uA7DC\uA7F2-\uA801\uA803-\uA805\uA807-\uA80A\uA80C-\uA822\uA840-\uA873\uA882-\uA8B3\uA8F2-\uA8F7\uA8FB\uA8FD\uA8FE\uA90A-\uA925\uA930-\uA946\uA960-\uA97C\uA984-\uA9B2\uA9CF\uA9E0-\uA9E4\uA9E6-\uA9EF\uA9FA-\uA9FE\uAA00-\uAA28\uAA40-\uAA42\uAA44-\uAA4B\uAA60-\uAA76\uAA7A\uAA7E-\uAAAF\uAAB1\uAAB5\uAAB6\uAAB9-\uAABD\uAAC0\uAAC2\uAADB-\uAADD\uAAE0-\uAAEA\uAAF2-\uAAF4\uAB01-\uAB06\uAB09-\uAB0E\uAB11-\uAB16\uAB20-\uAB26\uAB28-\uAB2E\uAB30-\uAB5A\uAB5C-\uAB69\uAB70-\uABE2\uAC00-\uD7A3\uD7B0-\uD7C6\uD7CB-\uD7FB\uF900-\uFA6D\uFA70-\uFAD9\uFB00-\uFB06\uFB13-\uFB17\uFB1D\uFB1F-\uFB28\uFB2A-\uFB36\uFB38-\uFB3C\uFB3E\uFB40\uFB41\uFB43\uFB44\uFB46-\uFBB1\uFBD3-\uFD3D\uFD50-\uFD8F\uFD92-\uFDC7\uFDF0-\uFDFB\uFE70-\uFE74\uFE76-\uFEFC\uFF21-\uFF3A\uFF41-\uFF5A\uFF66-\uFFBE\uFFC2-\uFFC7\uFFCA-\uFFCF\uFFD2-\uFFD7\uFFDA-\uFFDC";
  var reservedWords = {
    3: "abstract boolean byte char class double enum export extends final float goto implements import int interface long native package private protected public short static super synchronized throws transient volatile",
    5: "class enum extends super const export import",
    6: "enum",
    strict: "implements interface let package private protected public static yield",
    strictBind: "eval arguments"
  };
  var ecma5AndLessKeywords = "break case catch continue debugger default do else finally for function if return switch throw try var while with null true false instanceof typeof void delete new in this";
  var keywords$1 = {
    5: ecma5AndLessKeywords,
    "5module": ecma5AndLessKeywords + " export import",
    6: ecma5AndLessKeywords + " const class extends export import super"
  };
  var keywordRelationalOperator = /^in(stanceof)?$/;
  var nonASCIIidentifierStart = new RegExp("[" + nonASCIIidentifierStartChars + "]");
  var nonASCIIidentifier = new RegExp("[" + nonASCIIidentifierStartChars + nonASCIIidentifierChars + "]");
  function isInAstralSet(code, set) {
    var pos = 65536;
    for (var i2 = 0; i2 < set.length; i2 += 2) {
      pos += set[i2];
      if (pos > code) {
        return false;
      }
      pos += set[i2 + 1];
      if (pos >= code) {
        return true;
      }
    }
    return false;
  }
  function isIdentifierStart(code, astral) {
    if (code < 65) {
      return code === 36;
    }
    if (code < 91) {
      return true;
    }
    if (code < 97) {
      return code === 95;
    }
    if (code < 123) {
      return true;
    }
    if (code <= 65535) {
      return code >= 170 && nonASCIIidentifierStart.test(String.fromCharCode(code));
    }
    if (astral === false) {
      return false;
    }
    return isInAstralSet(code, astralIdentifierStartCodes);
  }
  function isIdentifierChar(code, astral) {
    if (code < 48) {
      return code === 36;
    }
    if (code < 58) {
      return true;
    }
    if (code < 65) {
      return false;
    }
    if (code < 91) {
      return true;
    }
    if (code < 97) {
      return code === 95;
    }
    if (code < 123) {
      return true;
    }
    if (code <= 65535) {
      return code >= 170 && nonASCIIidentifier.test(String.fromCharCode(code));
    }
    if (astral === false) {
      return false;
    }
    return isInAstralSet(code, astralIdentifierStartCodes) || isInAstralSet(code, astralIdentifierCodes);
  }
  var TokenType = function TokenType2(label2, conf) {
    if (conf === void 0) conf = {};
    this.label = label2;
    this.keyword = conf.keyword;
    this.beforeExpr = !!conf.beforeExpr;
    this.startsExpr = !!conf.startsExpr;
    this.isLoop = !!conf.isLoop;
    this.isAssign = !!conf.isAssign;
    this.prefix = !!conf.prefix;
    this.postfix = !!conf.postfix;
    this.binop = conf.binop || null;
    this.updateContext = null;
  };
  function binop(name3, prec) {
    return new TokenType(name3, { beforeExpr: true, binop: prec });
  }
  var beforeExpr = { beforeExpr: true };
  var startsExpr = { startsExpr: true };
  var keywords = {};
  function kw(name3, options) {
    if (options === void 0) options = {};
    options.keyword = name3;
    return keywords[name3] = new TokenType(name3, options);
  }
  var types$1 = {
    num: new TokenType("num", startsExpr),
    regexp: new TokenType("regexp", startsExpr),
    string: new TokenType("string", startsExpr),
    name: new TokenType("name", startsExpr),
    privateId: new TokenType("privateId", startsExpr),
    eof: new TokenType("eof"),
    // Punctuation token types.
    bracketL: new TokenType("[", { beforeExpr: true, startsExpr: true }),
    bracketR: new TokenType("]"),
    braceL: new TokenType("{", { beforeExpr: true, startsExpr: true }),
    braceR: new TokenType("}"),
    parenL: new TokenType("(", { beforeExpr: true, startsExpr: true }),
    parenR: new TokenType(")"),
    comma: new TokenType(",", beforeExpr),
    semi: new TokenType(";", beforeExpr),
    colon: new TokenType(":", beforeExpr),
    dot: new TokenType("."),
    question: new TokenType("?", beforeExpr),
    questionDot: new TokenType("?."),
    arrow: new TokenType("=>", beforeExpr),
    template: new TokenType("template"),
    invalidTemplate: new TokenType("invalidTemplate"),
    ellipsis: new TokenType("...", beforeExpr),
    backQuote: new TokenType("`", startsExpr),
    dollarBraceL: new TokenType("${", { beforeExpr: true, startsExpr: true }),
    // Operators. These carry several kinds of properties to help the
    // parser use them properly (the presence of these properties is
    // what categorizes them as operators).
    //
    // `binop`, when present, specifies that this operator is a binary
    // operator, and will refer to its precedence.
    //
    // `prefix` and `postfix` mark the operator as a prefix or postfix
    // unary operator.
    //
    // `isAssign` marks all of `=`, `+=`, `-=` etcetera, which act as
    // binary operators with a very low precedence, that should result
    // in AssignmentExpression nodes.
    eq: new TokenType("=", { beforeExpr: true, isAssign: true }),
    assign: new TokenType("_=", { beforeExpr: true, isAssign: true }),
    incDec: new TokenType("++/--", { prefix: true, postfix: true, startsExpr: true }),
    prefix: new TokenType("!/~", { beforeExpr: true, prefix: true, startsExpr: true }),
    logicalOR: binop("||", 1),
    logicalAND: binop("&&", 2),
    bitwiseOR: binop("|", 3),
    bitwiseXOR: binop("^", 4),
    bitwiseAND: binop("&", 5),
    equality: binop("==/!=/===/!==", 6),
    relational: binop("</>/<=/>=", 7),
    bitShift: binop("<</>>/>>>", 8),
    plusMin: new TokenType("+/-", { beforeExpr: true, binop: 9, prefix: true, startsExpr: true }),
    modulo: binop("%", 10),
    star: binop("*", 10),
    slash: binop("/", 10),
    starstar: new TokenType("**", { beforeExpr: true }),
    coalesce: binop("??", 1),
    // Keyword token types.
    _break: kw("break"),
    _case: kw("case", beforeExpr),
    _catch: kw("catch"),
    _continue: kw("continue"),
    _debugger: kw("debugger"),
    _default: kw("default", beforeExpr),
    _do: kw("do", { isLoop: true, beforeExpr: true }),
    _else: kw("else", beforeExpr),
    _finally: kw("finally"),
    _for: kw("for", { isLoop: true }),
    _function: kw("function", startsExpr),
    _if: kw("if"),
    _return: kw("return", beforeExpr),
    _switch: kw("switch"),
    _throw: kw("throw", beforeExpr),
    _try: kw("try"),
    _var: kw("var"),
    _const: kw("const"),
    _while: kw("while", { isLoop: true }),
    _with: kw("with"),
    _new: kw("new", { beforeExpr: true, startsExpr: true }),
    _this: kw("this", startsExpr),
    _super: kw("super", startsExpr),
    _class: kw("class", startsExpr),
    _extends: kw("extends", beforeExpr),
    _export: kw("export"),
    _import: kw("import", startsExpr),
    _null: kw("null", startsExpr),
    _true: kw("true", startsExpr),
    _false: kw("false", startsExpr),
    _in: kw("in", { beforeExpr: true, binop: 7 }),
    _instanceof: kw("instanceof", { beforeExpr: true, binop: 7 }),
    _typeof: kw("typeof", { beforeExpr: true, prefix: true, startsExpr: true }),
    _void: kw("void", { beforeExpr: true, prefix: true, startsExpr: true }),
    _delete: kw("delete", { beforeExpr: true, prefix: true, startsExpr: true })
  };
  var lineBreak = /\r\n?|\n|\u2028|\u2029/;
  var lineBreakG = new RegExp(lineBreak.source, "g");
  function isNewLine(code) {
    return code === 10 || code === 13 || code === 8232 || code === 8233;
  }
  function nextLineBreak(code, from, end) {
    if (end === void 0) end = code.length;
    for (var i2 = from; i2 < end; i2++) {
      var next = code.charCodeAt(i2);
      if (isNewLine(next)) {
        return i2 < end - 1 && next === 13 && code.charCodeAt(i2 + 1) === 10 ? i2 + 2 : i2 + 1;
      }
    }
    return -1;
  }
  var nonASCIIwhitespace = /[\u1680\u2000-\u200a\u202f\u205f\u3000\ufeff]/;
  var skipWhiteSpace = /(?:\s|\/\/.*|\/\*[^]*?\*\/)*/g;
  var ref = Object.prototype;
  var hasOwnProperty = ref.hasOwnProperty;
  var toString = ref.toString;
  var hasOwn = Object.hasOwn || (function(obj, propName) {
    return hasOwnProperty.call(obj, propName);
  });
  var isArray = Array.isArray || (function(obj) {
    return toString.call(obj) === "[object Array]";
  });
  var regexpCache = /* @__PURE__ */ Object.create(null);
  function wordsRegexp(words) {
    return regexpCache[words] || (regexpCache[words] = new RegExp("^(?:" + words.replace(/ /g, "|") + ")$"));
  }
  function codePointToString(code) {
    if (code <= 65535) {
      return String.fromCharCode(code);
    }
    code -= 65536;
    return String.fromCharCode((code >> 10) + 55296, (code & 1023) + 56320);
  }
  var loneSurrogate = /(?:[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?:[^\uD800-\uDBFF]|^)[\uDC00-\uDFFF])/;
  var Position = function Position2(line, col) {
    this.line = line;
    this.column = col;
  };
  Position.prototype.offset = function offset(n) {
    return new Position(this.line, this.column + n);
  };
  var SourceLocation = function SourceLocation2(p, start, end) {
    this.start = start;
    this.end = end;
    if (p.sourceFile !== null) {
      this.source = p.sourceFile;
    }
  };
  function getLineInfo(input, offset2) {
    for (var line = 1, cur = 0; ; ) {
      var nextBreak = nextLineBreak(input, cur, offset2);
      if (nextBreak < 0) {
        return new Position(line, offset2 - cur);
      }
      ++line;
      cur = nextBreak;
    }
  }
  var defaultOptions = {
    // `ecmaVersion` indicates the ECMAScript version to parse. Must be
    // either 3, 5, 6 (or 2015), 7 (2016), 8 (2017), 9 (2018), 10
    // (2019), 11 (2020), 12 (2021), 13 (2022), 14 (2023), or `"latest"`
    // (the latest version the library supports). This influences
    // support for strict mode, the set of reserved words, and support
    // for new syntax features.
    ecmaVersion: null,
    // `sourceType` indicates the mode the code should be parsed in.
    // Can be either `"script"` or `"module"`. This influences global
    // strict mode and parsing of `import` and `export` declarations.
    sourceType: "script",
    // `onInsertedSemicolon` can be a callback that will be called when
    // a semicolon is automatically inserted. It will be passed the
    // position of the inserted semicolon as an offset, and if
    // `locations` is enabled, it is given the location as a `{line,
    // column}` object as second argument.
    onInsertedSemicolon: null,
    // `onTrailingComma` is similar to `onInsertedSemicolon`, but for
    // trailing commas.
    onTrailingComma: null,
    // By default, reserved words are only enforced if ecmaVersion >= 5.
    // Set `allowReserved` to a boolean value to explicitly turn this on
    // an off. When this option has the value "never", reserved words
    // and keywords can also not be used as property names.
    allowReserved: null,
    // When enabled, a return at the top level is not considered an
    // error.
    allowReturnOutsideFunction: false,
    // When enabled, import/export statements are not constrained to
    // appearing at the top of the program, and an import.meta expression
    // in a script isn't considered an error.
    allowImportExportEverywhere: false,
    // By default, await identifiers are allowed to appear at the top-level scope only if ecmaVersion >= 2022.
    // When enabled, await identifiers are allowed to appear at the top-level scope,
    // but they are still not allowed in non-async functions.
    allowAwaitOutsideFunction: null,
    // When enabled, super identifiers are not constrained to
    // appearing in methods and do not raise an error when they appear elsewhere.
    allowSuperOutsideMethod: null,
    // When enabled, hashbang directive in the beginning of file is
    // allowed and treated as a line comment. Enabled by default when
    // `ecmaVersion` >= 2023.
    allowHashBang: false,
    // By default, the parser will verify that private properties are
    // only used in places where they are valid and have been declared.
    // Set this to false to turn such checks off.
    checkPrivateFields: true,
    // When `locations` is on, `loc` properties holding objects with
    // `start` and `end` properties in `{line, column}` form (with
    // line being 1-based and column 0-based) will be attached to the
    // nodes.
    locations: false,
    // A function can be passed as `onToken` option, which will
    // cause Acorn to call that function with object in the same
    // format as tokens returned from `tokenizer().getToken()`. Note
    // that you are not allowed to call the parser from the
    // callback—that will corrupt its internal state.
    onToken: null,
    // A function can be passed as `onComment` option, which will
    // cause Acorn to call that function with `(block, text, start,
    // end)` parameters whenever a comment is skipped. `block` is a
    // boolean indicating whether this is a block (`/* */`) comment,
    // `text` is the content of the comment, and `start` and `end` are
    // character offsets that denote the start and end of the comment.
    // When the `locations` option is on, two more parameters are
    // passed, the full `{line, column}` locations of the start and
    // end of the comments. Note that you are not allowed to call the
    // parser from the callback—that will corrupt its internal state.
    // When this option has an array as value, objects representing the
    // comments are pushed to it.
    onComment: null,
    // Nodes have their start and end characters offsets recorded in
    // `start` and `end` properties (directly on the node, rather than
    // the `loc` object, which holds line/column data. To also add a
    // [semi-standardized][range] `range` property holding a `[start,
    // end]` array with the same numbers, set the `ranges` option to
    // `true`.
    //
    // [range]: https://bugzilla.mozilla.org/show_bug.cgi?id=745678
    ranges: false,
    // It is possible to parse multiple files into a single AST by
    // passing the tree produced by parsing the first file as
    // `program` option in subsequent parses. This will add the
    // toplevel forms of the parsed file to the `Program` (top) node
    // of an existing parse tree.
    program: null,
    // When `locations` is on, you can pass this to record the source
    // file in every node's `loc` object.
    sourceFile: null,
    // This value, if given, is stored in every node, whether
    // `locations` is on or off.
    directSourceFile: null,
    // When enabled, parenthesized expressions are represented by
    // (non-standard) ParenthesizedExpression nodes
    preserveParens: false
  };
  var warnedAboutEcmaVersion = false;
  function getOptions(opts) {
    var options = {};
    for (var opt in defaultOptions) {
      options[opt] = opts && hasOwn(opts, opt) ? opts[opt] : defaultOptions[opt];
    }
    if (options.ecmaVersion === "latest") {
      options.ecmaVersion = 1e8;
    } else if (options.ecmaVersion == null) {
      if (!warnedAboutEcmaVersion && typeof console === "object" && console.warn) {
        warnedAboutEcmaVersion = true;
        console.warn("Since Acorn 8.0.0, options.ecmaVersion is required.\nDefaulting to 2020, but this will stop working in the future.");
      }
      options.ecmaVersion = 11;
    } else if (options.ecmaVersion >= 2015) {
      options.ecmaVersion -= 2009;
    }
    if (options.allowReserved == null) {
      options.allowReserved = options.ecmaVersion < 5;
    }
    if (!opts || opts.allowHashBang == null) {
      options.allowHashBang = options.ecmaVersion >= 14;
    }
    if (isArray(options.onToken)) {
      var tokens = options.onToken;
      options.onToken = function(token) {
        return tokens.push(token);
      };
    }
    if (isArray(options.onComment)) {
      options.onComment = pushComment(options, options.onComment);
    }
    return options;
  }
  function pushComment(options, array) {
    return function(block, text, start, end, startLoc, endLoc) {
      var comment2 = {
        type: block ? "Block" : "Line",
        value: text,
        start,
        end
      };
      if (options.locations) {
        comment2.loc = new SourceLocation(this, startLoc, endLoc);
      }
      if (options.ranges) {
        comment2.range = [start, end];
      }
      array.push(comment2);
    };
  }
  var SCOPE_TOP = 1;
  var SCOPE_FUNCTION = 2;
  var SCOPE_ASYNC = 4;
  var SCOPE_GENERATOR = 8;
  var SCOPE_ARROW = 16;
  var SCOPE_SIMPLE_CATCH = 32;
  var SCOPE_SUPER = 64;
  var SCOPE_DIRECT_SUPER = 128;
  var SCOPE_CLASS_STATIC_BLOCK = 256;
  var SCOPE_CLASS_FIELD_INIT = 512;
  var SCOPE_VAR = SCOPE_TOP | SCOPE_FUNCTION | SCOPE_CLASS_STATIC_BLOCK;
  function functionFlags(async, generator) {
    return SCOPE_FUNCTION | (async ? SCOPE_ASYNC : 0) | (generator ? SCOPE_GENERATOR : 0);
  }
  var BIND_NONE = 0;
  var BIND_VAR = 1;
  var BIND_LEXICAL = 2;
  var BIND_FUNCTION = 3;
  var BIND_SIMPLE_CATCH = 4;
  var BIND_OUTSIDE = 5;
  var Parser = function Parser2(options, input, startPos) {
    this.options = options = getOptions(options);
    this.sourceFile = options.sourceFile;
    this.keywords = wordsRegexp(keywords$1[options.ecmaVersion >= 6 ? 6 : options.sourceType === "module" ? "5module" : 5]);
    var reserved = "";
    if (options.allowReserved !== true) {
      reserved = reservedWords[options.ecmaVersion >= 6 ? 6 : options.ecmaVersion === 5 ? 5 : 3];
      if (options.sourceType === "module") {
        reserved += " await";
      }
    }
    this.reservedWords = wordsRegexp(reserved);
    var reservedStrict = (reserved ? reserved + " " : "") + reservedWords.strict;
    this.reservedWordsStrict = wordsRegexp(reservedStrict);
    this.reservedWordsStrictBind = wordsRegexp(reservedStrict + " " + reservedWords.strictBind);
    this.input = String(input);
    this.containsEsc = false;
    if (startPos) {
      this.pos = startPos;
      this.lineStart = this.input.lastIndexOf("\n", startPos - 1) + 1;
      this.curLine = this.input.slice(0, this.lineStart).split(lineBreak).length;
    } else {
      this.pos = this.lineStart = 0;
      this.curLine = 1;
    }
    this.type = types$1.eof;
    this.value = null;
    this.start = this.end = this.pos;
    this.startLoc = this.endLoc = this.curPosition();
    this.lastTokEndLoc = this.lastTokStartLoc = null;
    this.lastTokStart = this.lastTokEnd = this.pos;
    this.context = this.initialContext();
    this.exprAllowed = true;
    this.inModule = options.sourceType === "module";
    this.strict = this.inModule || this.strictDirective(this.pos);
    this.potentialArrowAt = -1;
    this.potentialArrowInForAwait = false;
    this.yieldPos = this.awaitPos = this.awaitIdentPos = 0;
    this.labels = [];
    this.undefinedExports = /* @__PURE__ */ Object.create(null);
    if (this.pos === 0 && options.allowHashBang && this.input.slice(0, 2) === "#!") {
      this.skipLineComment(2);
    }
    this.scopeStack = [];
    this.enterScope(SCOPE_TOP);
    this.regexpState = null;
    this.privateNameStack = [];
  };
  var prototypeAccessors = { inFunction: { configurable: true }, inGenerator: { configurable: true }, inAsync: { configurable: true }, canAwait: { configurable: true }, allowSuper: { configurable: true }, allowDirectSuper: { configurable: true }, treatFunctionsAsVar: { configurable: true }, allowNewDotTarget: { configurable: true }, inClassStaticBlock: { configurable: true } };
  Parser.prototype.parse = function parse() {
    var node2 = this.options.program || this.startNode();
    this.nextToken();
    return this.parseTopLevel(node2);
  };
  prototypeAccessors.inFunction.get = function() {
    return (this.currentVarScope().flags & SCOPE_FUNCTION) > 0;
  };
  prototypeAccessors.inGenerator.get = function() {
    return (this.currentVarScope().flags & SCOPE_GENERATOR) > 0;
  };
  prototypeAccessors.inAsync.get = function() {
    return (this.currentVarScope().flags & SCOPE_ASYNC) > 0;
  };
  prototypeAccessors.canAwait.get = function() {
    for (var i2 = this.scopeStack.length - 1; i2 >= 0; i2--) {
      var ref2 = this.scopeStack[i2];
      var flags = ref2.flags;
      if (flags & (SCOPE_CLASS_STATIC_BLOCK | SCOPE_CLASS_FIELD_INIT)) {
        return false;
      }
      if (flags & SCOPE_FUNCTION) {
        return (flags & SCOPE_ASYNC) > 0;
      }
    }
    return this.inModule && this.options.ecmaVersion >= 13 || this.options.allowAwaitOutsideFunction;
  };
  prototypeAccessors.allowSuper.get = function() {
    var ref2 = this.currentThisScope();
    var flags = ref2.flags;
    return (flags & SCOPE_SUPER) > 0 || this.options.allowSuperOutsideMethod;
  };
  prototypeAccessors.allowDirectSuper.get = function() {
    return (this.currentThisScope().flags & SCOPE_DIRECT_SUPER) > 0;
  };
  prototypeAccessors.treatFunctionsAsVar.get = function() {
    return this.treatFunctionsAsVarInScope(this.currentScope());
  };
  prototypeAccessors.allowNewDotTarget.get = function() {
    for (var i2 = this.scopeStack.length - 1; i2 >= 0; i2--) {
      var ref2 = this.scopeStack[i2];
      var flags = ref2.flags;
      if (flags & (SCOPE_CLASS_STATIC_BLOCK | SCOPE_CLASS_FIELD_INIT) || flags & SCOPE_FUNCTION && !(flags & SCOPE_ARROW)) {
        return true;
      }
    }
    return false;
  };
  prototypeAccessors.inClassStaticBlock.get = function() {
    return (this.currentVarScope().flags & SCOPE_CLASS_STATIC_BLOCK) > 0;
  };
  Parser.extend = function extend() {
    var plugins = [], len = arguments.length;
    while (len--) plugins[len] = arguments[len];
    var cls = this;
    for (var i2 = 0; i2 < plugins.length; i2++) {
      cls = plugins[i2](cls);
    }
    return cls;
  };
  Parser.parse = function parse2(input, options) {
    return new this(options, input).parse();
  };
  Parser.parseExpressionAt = function parseExpressionAt(input, pos, options) {
    var parser = new this(options, input, pos);
    parser.nextToken();
    return parser.parseExpression();
  };
  Parser.tokenizer = function tokenizer(input, options) {
    return new this(options, input);
  };
  Object.defineProperties(Parser.prototype, prototypeAccessors);
  var pp$9 = Parser.prototype;
  var literal = /^(?:'((?:\\[^]|[^'\\])*?)'|"((?:\\[^]|[^"\\])*?)")/;
  pp$9.strictDirective = function(start) {
    if (this.options.ecmaVersion < 5) {
      return false;
    }
    for (; ; ) {
      skipWhiteSpace.lastIndex = start;
      start += skipWhiteSpace.exec(this.input)[0].length;
      var match = literal.exec(this.input.slice(start));
      if (!match) {
        return false;
      }
      if ((match[1] || match[2]) === "use strict") {
        skipWhiteSpace.lastIndex = start + match[0].length;
        var spaceAfter = skipWhiteSpace.exec(this.input), end = spaceAfter.index + spaceAfter[0].length;
        var next = this.input.charAt(end);
        return next === ";" || next === "}" || lineBreak.test(spaceAfter[0]) && !(/[(`.[+\-/*%<>=,?^&]/.test(next) || next === "!" && this.input.charAt(end + 1) === "=");
      }
      start += match[0].length;
      skipWhiteSpace.lastIndex = start;
      start += skipWhiteSpace.exec(this.input)[0].length;
      if (this.input[start] === ";") {
        start++;
      }
    }
  };
  pp$9.eat = function(type) {
    if (this.type === type) {
      this.next();
      return true;
    } else {
      return false;
    }
  };
  pp$9.isContextual = function(name3) {
    return this.type === types$1.name && this.value === name3 && !this.containsEsc;
  };
  pp$9.eatContextual = function(name3) {
    if (!this.isContextual(name3)) {
      return false;
    }
    this.next();
    return true;
  };
  pp$9.expectContextual = function(name3) {
    if (!this.eatContextual(name3)) {
      this.unexpected();
    }
  };
  pp$9.canInsertSemicolon = function() {
    return this.type === types$1.eof || this.type === types$1.braceR || lineBreak.test(this.input.slice(this.lastTokEnd, this.start));
  };
  pp$9.insertSemicolon = function() {
    if (this.canInsertSemicolon()) {
      if (this.options.onInsertedSemicolon) {
        this.options.onInsertedSemicolon(this.lastTokEnd, this.lastTokEndLoc);
      }
      return true;
    }
  };
  pp$9.semicolon = function() {
    if (!this.eat(types$1.semi) && !this.insertSemicolon()) {
      this.unexpected();
    }
  };
  pp$9.afterTrailingComma = function(tokType, notNext) {
    if (this.type === tokType) {
      if (this.options.onTrailingComma) {
        this.options.onTrailingComma(this.lastTokStart, this.lastTokStartLoc);
      }
      if (!notNext) {
        this.next();
      }
      return true;
    }
  };
  pp$9.expect = function(type) {
    this.eat(type) || this.unexpected();
  };
  pp$9.unexpected = function(pos) {
    this.raise(pos != null ? pos : this.start, "Unexpected token");
  };
  var DestructuringErrors = function DestructuringErrors2() {
    this.shorthandAssign = this.trailingComma = this.parenthesizedAssign = this.parenthesizedBind = this.doubleProto = -1;
  };
  pp$9.checkPatternErrors = function(refDestructuringErrors, isAssign) {
    if (!refDestructuringErrors) {
      return;
    }
    if (refDestructuringErrors.trailingComma > -1) {
      this.raiseRecoverable(refDestructuringErrors.trailingComma, "Comma is not permitted after the rest element");
    }
    var parens = isAssign ? refDestructuringErrors.parenthesizedAssign : refDestructuringErrors.parenthesizedBind;
    if (parens > -1) {
      this.raiseRecoverable(parens, isAssign ? "Assigning to rvalue" : "Parenthesized pattern");
    }
  };
  pp$9.checkExpressionErrors = function(refDestructuringErrors, andThrow) {
    if (!refDestructuringErrors) {
      return false;
    }
    var shorthandAssign = refDestructuringErrors.shorthandAssign;
    var doubleProto = refDestructuringErrors.doubleProto;
    if (!andThrow) {
      return shorthandAssign >= 0 || doubleProto >= 0;
    }
    if (shorthandAssign >= 0) {
      this.raise(shorthandAssign, "Shorthand property assignments are valid only in destructuring patterns");
    }
    if (doubleProto >= 0) {
      this.raiseRecoverable(doubleProto, "Redefinition of __proto__ property");
    }
  };
  pp$9.checkYieldAwaitInDefaultParams = function() {
    if (this.yieldPos && (!this.awaitPos || this.yieldPos < this.awaitPos)) {
      this.raise(this.yieldPos, "Yield expression cannot be a default value");
    }
    if (this.awaitPos) {
      this.raise(this.awaitPos, "Await expression cannot be a default value");
    }
  };
  pp$9.isSimpleAssignTarget = function(expr) {
    if (expr.type === "ParenthesizedExpression") {
      return this.isSimpleAssignTarget(expr.expression);
    }
    return expr.type === "Identifier" || expr.type === "MemberExpression";
  };
  var pp$8 = Parser.prototype;
  pp$8.parseTopLevel = function(node2) {
    var exports = /* @__PURE__ */ Object.create(null);
    if (!node2.body) {
      node2.body = [];
    }
    while (this.type !== types$1.eof) {
      var stmt = this.parseStatement(null, true, exports);
      node2.body.push(stmt);
    }
    if (this.inModule) {
      for (var i2 = 0, list2 = Object.keys(this.undefinedExports); i2 < list2.length; i2 += 1) {
        var name3 = list2[i2];
        this.raiseRecoverable(this.undefinedExports[name3].start, "Export '" + name3 + "' is not defined");
      }
    }
    this.adaptDirectivePrologue(node2.body);
    this.next();
    node2.sourceType = this.options.sourceType;
    return this.finishNode(node2, "Program");
  };
  var loopLabel = { kind: "loop" };
  var switchLabel = { kind: "switch" };
  pp$8.isLet = function(context) {
    if (this.options.ecmaVersion < 6 || !this.isContextual("let")) {
      return false;
    }
    skipWhiteSpace.lastIndex = this.pos;
    var skip = skipWhiteSpace.exec(this.input);
    var next = this.pos + skip[0].length, nextCh = this.input.charCodeAt(next);
    if (nextCh === 91 || nextCh === 92) {
      return true;
    }
    if (context) {
      return false;
    }
    if (nextCh === 123 || nextCh > 55295 && nextCh < 56320) {
      return true;
    }
    if (isIdentifierStart(nextCh, true)) {
      var pos = next + 1;
      while (isIdentifierChar(nextCh = this.input.charCodeAt(pos), true)) {
        ++pos;
      }
      if (nextCh === 92 || nextCh > 55295 && nextCh < 56320) {
        return true;
      }
      var ident = this.input.slice(next, pos);
      if (!keywordRelationalOperator.test(ident)) {
        return true;
      }
    }
    return false;
  };
  pp$8.isAsyncFunction = function() {
    if (this.options.ecmaVersion < 8 || !this.isContextual("async")) {
      return false;
    }
    skipWhiteSpace.lastIndex = this.pos;
    var skip = skipWhiteSpace.exec(this.input);
    var next = this.pos + skip[0].length, after;
    return !lineBreak.test(this.input.slice(this.pos, next)) && this.input.slice(next, next + 8) === "function" && (next + 8 === this.input.length || !(isIdentifierChar(after = this.input.charCodeAt(next + 8)) || after > 55295 && after < 56320));
  };
  pp$8.isUsingKeyword = function(isAwaitUsing, isFor) {
    if (this.options.ecmaVersion < 17 || !this.isContextual(isAwaitUsing ? "await" : "using")) {
      return false;
    }
    skipWhiteSpace.lastIndex = this.pos;
    var skip = skipWhiteSpace.exec(this.input);
    var next = this.pos + skip[0].length;
    if (lineBreak.test(this.input.slice(this.pos, next))) {
      return false;
    }
    if (isAwaitUsing) {
      var awaitEndPos = next + 5, after;
      if (this.input.slice(next, awaitEndPos) !== "using" || awaitEndPos === this.input.length || isIdentifierChar(after = this.input.charCodeAt(awaitEndPos)) || after > 55295 && after < 56320) {
        return false;
      }
      skipWhiteSpace.lastIndex = awaitEndPos;
      var skipAfterUsing = skipWhiteSpace.exec(this.input);
      if (skipAfterUsing && lineBreak.test(this.input.slice(awaitEndPos, awaitEndPos + skipAfterUsing[0].length))) {
        return false;
      }
    }
    if (isFor) {
      var ofEndPos = next + 2, after$1;
      if (this.input.slice(next, ofEndPos) === "of") {
        if (ofEndPos === this.input.length || !isIdentifierChar(after$1 = this.input.charCodeAt(ofEndPos)) && !(after$1 > 55295 && after$1 < 56320)) {
          return false;
        }
      }
    }
    var ch = this.input.charCodeAt(next);
    return isIdentifierStart(ch, true) || ch === 92;
  };
  pp$8.isAwaitUsing = function(isFor) {
    return this.isUsingKeyword(true, isFor);
  };
  pp$8.isUsing = function(isFor) {
    return this.isUsingKeyword(false, isFor);
  };
  pp$8.parseStatement = function(context, topLevel, exports) {
    var starttype = this.type, node2 = this.startNode(), kind;
    if (this.isLet(context)) {
      starttype = types$1._var;
      kind = "let";
    }
    switch (starttype) {
      case types$1._break:
      case types$1._continue:
        return this.parseBreakContinueStatement(node2, starttype.keyword);
      case types$1._debugger:
        return this.parseDebuggerStatement(node2);
      case types$1._do:
        return this.parseDoStatement(node2);
      case types$1._for:
        return this.parseForStatement(node2);
      case types$1._function:
        if (context && (this.strict || context !== "if" && context !== "label") && this.options.ecmaVersion >= 6) {
          this.unexpected();
        }
        return this.parseFunctionStatement(node2, false, !context);
      case types$1._class:
        if (context) {
          this.unexpected();
        }
        return this.parseClass(node2, true);
      case types$1._if:
        return this.parseIfStatement(node2);
      case types$1._return:
        return this.parseReturnStatement(node2);
      case types$1._switch:
        return this.parseSwitchStatement(node2);
      case types$1._throw:
        return this.parseThrowStatement(node2);
      case types$1._try:
        return this.parseTryStatement(node2);
      case types$1._const:
      case types$1._var:
        kind = kind || this.value;
        if (context && kind !== "var") {
          this.unexpected();
        }
        return this.parseVarStatement(node2, kind);
      case types$1._while:
        return this.parseWhileStatement(node2);
      case types$1._with:
        return this.parseWithStatement(node2);
      case types$1.braceL:
        return this.parseBlock(true, node2);
      case types$1.semi:
        return this.parseEmptyStatement(node2);
      case types$1._export:
      case types$1._import:
        if (this.options.ecmaVersion > 10 && starttype === types$1._import) {
          skipWhiteSpace.lastIndex = this.pos;
          var skip = skipWhiteSpace.exec(this.input);
          var next = this.pos + skip[0].length, nextCh = this.input.charCodeAt(next);
          if (nextCh === 40 || nextCh === 46) {
            return this.parseExpressionStatement(node2, this.parseExpression());
          }
        }
        if (!this.options.allowImportExportEverywhere) {
          if (!topLevel) {
            this.raise(this.start, "'import' and 'export' may only appear at the top level");
          }
          if (!this.inModule) {
            this.raise(this.start, "'import' and 'export' may appear only with 'sourceType: module'");
          }
        }
        return starttype === types$1._import ? this.parseImport(node2) : this.parseExport(node2, exports);
      // If the statement does not start with a statement keyword or a
      // brace, it's an ExpressionStatement or LabeledStatement. We
      // simply start parsing an expression, and afterwards, if the
      // next token is a colon and the expression was a simple
      // Identifier node, we switch to interpreting it as a label.
      default:
        if (this.isAsyncFunction()) {
          if (context) {
            this.unexpected();
          }
          this.next();
          return this.parseFunctionStatement(node2, true, !context);
        }
        var usingKind = this.isAwaitUsing(false) ? "await using" : this.isUsing(false) ? "using" : null;
        if (usingKind) {
          if (topLevel && this.options.sourceType === "script") {
            this.raise(this.start, "Using declaration cannot appear in the top level when source type is `script`");
          }
          if (usingKind === "await using") {
            if (!this.canAwait) {
              this.raise(this.start, "Await using cannot appear outside of async function");
            }
            this.next();
          }
          this.next();
          this.parseVar(node2, false, usingKind);
          this.semicolon();
          return this.finishNode(node2, "VariableDeclaration");
        }
        var maybeName = this.value, expr = this.parseExpression();
        if (starttype === types$1.name && expr.type === "Identifier" && this.eat(types$1.colon)) {
          return this.parseLabeledStatement(node2, maybeName, expr, context);
        } else {
          return this.parseExpressionStatement(node2, expr);
        }
    }
  };
  pp$8.parseBreakContinueStatement = function(node2, keyword) {
    var isBreak = keyword === "break";
    this.next();
    if (this.eat(types$1.semi) || this.insertSemicolon()) {
      node2.label = null;
    } else if (this.type !== types$1.name) {
      this.unexpected();
    } else {
      node2.label = this.parseIdent();
      this.semicolon();
    }
    var i2 = 0;
    for (; i2 < this.labels.length; ++i2) {
      var lab = this.labels[i2];
      if (node2.label == null || lab.name === node2.label.name) {
        if (lab.kind != null && (isBreak || lab.kind === "loop")) {
          break;
        }
        if (node2.label && isBreak) {
          break;
        }
      }
    }
    if (i2 === this.labels.length) {
      this.raise(node2.start, "Unsyntactic " + keyword);
    }
    return this.finishNode(node2, isBreak ? "BreakStatement" : "ContinueStatement");
  };
  pp$8.parseDebuggerStatement = function(node2) {
    this.next();
    this.semicolon();
    return this.finishNode(node2, "DebuggerStatement");
  };
  pp$8.parseDoStatement = function(node2) {
    this.next();
    this.labels.push(loopLabel);
    node2.body = this.parseStatement("do");
    this.labels.pop();
    this.expect(types$1._while);
    node2.test = this.parseParenExpression();
    if (this.options.ecmaVersion >= 6) {
      this.eat(types$1.semi);
    } else {
      this.semicolon();
    }
    return this.finishNode(node2, "DoWhileStatement");
  };
  pp$8.parseForStatement = function(node2) {
    this.next();
    var awaitAt = this.options.ecmaVersion >= 9 && this.canAwait && this.eatContextual("await") ? this.lastTokStart : -1;
    this.labels.push(loopLabel);
    this.enterScope(0);
    this.expect(types$1.parenL);
    if (this.type === types$1.semi) {
      if (awaitAt > -1) {
        this.unexpected(awaitAt);
      }
      return this.parseFor(node2, null);
    }
    var isLet = this.isLet();
    if (this.type === types$1._var || this.type === types$1._const || isLet) {
      var init$1 = this.startNode(), kind = isLet ? "let" : this.value;
      this.next();
      this.parseVar(init$1, true, kind);
      this.finishNode(init$1, "VariableDeclaration");
      return this.parseForAfterInit(node2, init$1, awaitAt);
    }
    var startsWithLet = this.isContextual("let"), isForOf = false;
    var usingKind = this.isUsing(true) ? "using" : this.isAwaitUsing(true) ? "await using" : null;
    if (usingKind) {
      var init$2 = this.startNode();
      this.next();
      if (usingKind === "await using") {
        this.next();
      }
      this.parseVar(init$2, true, usingKind);
      this.finishNode(init$2, "VariableDeclaration");
      return this.parseForAfterInit(node2, init$2, awaitAt);
    }
    var containsEsc = this.containsEsc;
    var refDestructuringErrors = new DestructuringErrors();
    var initPos = this.start;
    var init = awaitAt > -1 ? this.parseExprSubscripts(refDestructuringErrors, "await") : this.parseExpression(true, refDestructuringErrors);
    if (this.type === types$1._in || (isForOf = this.options.ecmaVersion >= 6 && this.isContextual("of"))) {
      if (awaitAt > -1) {
        if (this.type === types$1._in) {
          this.unexpected(awaitAt);
        }
        node2.await = true;
      } else if (isForOf && this.options.ecmaVersion >= 8) {
        if (init.start === initPos && !containsEsc && init.type === "Identifier" && init.name === "async") {
          this.unexpected();
        } else if (this.options.ecmaVersion >= 9) {
          node2.await = false;
        }
      }
      if (startsWithLet && isForOf) {
        this.raise(init.start, "The left-hand side of a for-of loop may not start with 'let'.");
      }
      this.toAssignable(init, false, refDestructuringErrors);
      this.checkLValPattern(init);
      return this.parseForIn(node2, init);
    } else {
      this.checkExpressionErrors(refDestructuringErrors, true);
    }
    if (awaitAt > -1) {
      this.unexpected(awaitAt);
    }
    return this.parseFor(node2, init);
  };
  pp$8.parseForAfterInit = function(node2, init, awaitAt) {
    if ((this.type === types$1._in || this.options.ecmaVersion >= 6 && this.isContextual("of")) && init.declarations.length === 1) {
      if (this.options.ecmaVersion >= 9) {
        if (this.type === types$1._in) {
          if (awaitAt > -1) {
            this.unexpected(awaitAt);
          }
        } else {
          node2.await = awaitAt > -1;
        }
      }
      return this.parseForIn(node2, init);
    }
    if (awaitAt > -1) {
      this.unexpected(awaitAt);
    }
    return this.parseFor(node2, init);
  };
  pp$8.parseFunctionStatement = function(node2, isAsync, declarationPosition) {
    this.next();
    return this.parseFunction(node2, FUNC_STATEMENT | (declarationPosition ? 0 : FUNC_HANGING_STATEMENT), false, isAsync);
  };
  pp$8.parseIfStatement = function(node2) {
    this.next();
    node2.test = this.parseParenExpression();
    node2.consequent = this.parseStatement("if");
    node2.alternate = this.eat(types$1._else) ? this.parseStatement("if") : null;
    return this.finishNode(node2, "IfStatement");
  };
  pp$8.parseReturnStatement = function(node2) {
    if (!this.inFunction && !this.options.allowReturnOutsideFunction) {
      this.raise(this.start, "'return' outside of function");
    }
    this.next();
    if (this.eat(types$1.semi) || this.insertSemicolon()) {
      node2.argument = null;
    } else {
      node2.argument = this.parseExpression();
      this.semicolon();
    }
    return this.finishNode(node2, "ReturnStatement");
  };
  pp$8.parseSwitchStatement = function(node2) {
    this.next();
    node2.discriminant = this.parseParenExpression();
    node2.cases = [];
    this.expect(types$1.braceL);
    this.labels.push(switchLabel);
    this.enterScope(0);
    var cur;
    for (var sawDefault = false; this.type !== types$1.braceR; ) {
      if (this.type === types$1._case || this.type === types$1._default) {
        var isCase = this.type === types$1._case;
        if (cur) {
          this.finishNode(cur, "SwitchCase");
        }
        node2.cases.push(cur = this.startNode());
        cur.consequent = [];
        this.next();
        if (isCase) {
          cur.test = this.parseExpression();
        } else {
          if (sawDefault) {
            this.raiseRecoverable(this.lastTokStart, "Multiple default clauses");
          }
          sawDefault = true;
          cur.test = null;
        }
        this.expect(types$1.colon);
      } else {
        if (!cur) {
          this.unexpected();
        }
        cur.consequent.push(this.parseStatement(null));
      }
    }
    this.exitScope();
    if (cur) {
      this.finishNode(cur, "SwitchCase");
    }
    this.next();
    this.labels.pop();
    return this.finishNode(node2, "SwitchStatement");
  };
  pp$8.parseThrowStatement = function(node2) {
    this.next();
    if (lineBreak.test(this.input.slice(this.lastTokEnd, this.start))) {
      this.raise(this.lastTokEnd, "Illegal newline after throw");
    }
    node2.argument = this.parseExpression();
    this.semicolon();
    return this.finishNode(node2, "ThrowStatement");
  };
  var empty$1 = [];
  pp$8.parseCatchClauseParam = function() {
    var param = this.parseBindingAtom();
    var simple = param.type === "Identifier";
    this.enterScope(simple ? SCOPE_SIMPLE_CATCH : 0);
    this.checkLValPattern(param, simple ? BIND_SIMPLE_CATCH : BIND_LEXICAL);
    this.expect(types$1.parenR);
    return param;
  };
  pp$8.parseTryStatement = function(node2) {
    this.next();
    node2.block = this.parseBlock();
    node2.handler = null;
    if (this.type === types$1._catch) {
      var clause = this.startNode();
      this.next();
      if (this.eat(types$1.parenL)) {
        clause.param = this.parseCatchClauseParam();
      } else {
        if (this.options.ecmaVersion < 10) {
          this.unexpected();
        }
        clause.param = null;
        this.enterScope(0);
      }
      clause.body = this.parseBlock(false);
      this.exitScope();
      node2.handler = this.finishNode(clause, "CatchClause");
    }
    node2.finalizer = this.eat(types$1._finally) ? this.parseBlock() : null;
    if (!node2.handler && !node2.finalizer) {
      this.raise(node2.start, "Missing catch or finally clause");
    }
    return this.finishNode(node2, "TryStatement");
  };
  pp$8.parseVarStatement = function(node2, kind, allowMissingInitializer) {
    this.next();
    this.parseVar(node2, false, kind, allowMissingInitializer);
    this.semicolon();
    return this.finishNode(node2, "VariableDeclaration");
  };
  pp$8.parseWhileStatement = function(node2) {
    this.next();
    node2.test = this.parseParenExpression();
    this.labels.push(loopLabel);
    node2.body = this.parseStatement("while");
    this.labels.pop();
    return this.finishNode(node2, "WhileStatement");
  };
  pp$8.parseWithStatement = function(node2) {
    if (this.strict) {
      this.raise(this.start, "'with' in strict mode");
    }
    this.next();
    node2.object = this.parseParenExpression();
    node2.body = this.parseStatement("with");
    return this.finishNode(node2, "WithStatement");
  };
  pp$8.parseEmptyStatement = function(node2) {
    this.next();
    return this.finishNode(node2, "EmptyStatement");
  };
  pp$8.parseLabeledStatement = function(node2, maybeName, expr, context) {
    for (var i$1 = 0, list2 = this.labels; i$1 < list2.length; i$1 += 1) {
      var label2 = list2[i$1];
      if (label2.name === maybeName) {
        this.raise(expr.start, "Label '" + maybeName + "' is already declared");
      }
    }
    var kind = this.type.isLoop ? "loop" : this.type === types$1._switch ? "switch" : null;
    for (var i2 = this.labels.length - 1; i2 >= 0; i2--) {
      var label$1 = this.labels[i2];
      if (label$1.statementStart === node2.start) {
        label$1.statementStart = this.start;
        label$1.kind = kind;
      } else {
        break;
      }
    }
    this.labels.push({ name: maybeName, kind, statementStart: this.start });
    node2.body = this.parseStatement(context ? context.indexOf("label") === -1 ? context + "label" : context : "label");
    this.labels.pop();
    node2.label = expr;
    return this.finishNode(node2, "LabeledStatement");
  };
  pp$8.parseExpressionStatement = function(node2, expr) {
    node2.expression = expr;
    this.semicolon();
    return this.finishNode(node2, "ExpressionStatement");
  };
  pp$8.parseBlock = function(createNewLexicalScope, node2, exitStrict) {
    if (createNewLexicalScope === void 0) createNewLexicalScope = true;
    if (node2 === void 0) node2 = this.startNode();
    node2.body = [];
    this.expect(types$1.braceL);
    if (createNewLexicalScope) {
      this.enterScope(0);
    }
    while (this.type !== types$1.braceR) {
      var stmt = this.parseStatement(null);
      node2.body.push(stmt);
    }
    if (exitStrict) {
      this.strict = false;
    }
    this.next();
    if (createNewLexicalScope) {
      this.exitScope();
    }
    return this.finishNode(node2, "BlockStatement");
  };
  pp$8.parseFor = function(node2, init) {
    node2.init = init;
    this.expect(types$1.semi);
    node2.test = this.type === types$1.semi ? null : this.parseExpression();
    this.expect(types$1.semi);
    node2.update = this.type === types$1.parenR ? null : this.parseExpression();
    this.expect(types$1.parenR);
    node2.body = this.parseStatement("for");
    this.exitScope();
    this.labels.pop();
    return this.finishNode(node2, "ForStatement");
  };
  pp$8.parseForIn = function(node2, init) {
    var isForIn = this.type === types$1._in;
    this.next();
    if (init.type === "VariableDeclaration" && init.declarations[0].init != null && (!isForIn || this.options.ecmaVersion < 8 || this.strict || init.kind !== "var" || init.declarations[0].id.type !== "Identifier")) {
      this.raise(
        init.start,
        (isForIn ? "for-in" : "for-of") + " loop variable declaration may not have an initializer"
      );
    }
    node2.left = init;
    node2.right = isForIn ? this.parseExpression() : this.parseMaybeAssign();
    this.expect(types$1.parenR);
    node2.body = this.parseStatement("for");
    this.exitScope();
    this.labels.pop();
    return this.finishNode(node2, isForIn ? "ForInStatement" : "ForOfStatement");
  };
  pp$8.parseVar = function(node2, isFor, kind, allowMissingInitializer) {
    node2.declarations = [];
    node2.kind = kind;
    for (; ; ) {
      var decl = this.startNode();
      this.parseVarId(decl, kind);
      if (this.eat(types$1.eq)) {
        decl.init = this.parseMaybeAssign(isFor);
      } else if (!allowMissingInitializer && kind === "const" && !(this.type === types$1._in || this.options.ecmaVersion >= 6 && this.isContextual("of"))) {
        this.unexpected();
      } else if (!allowMissingInitializer && (kind === "using" || kind === "await using") && this.options.ecmaVersion >= 17 && this.type !== types$1._in && !this.isContextual("of")) {
        this.raise(this.lastTokEnd, "Missing initializer in " + kind + " declaration");
      } else if (!allowMissingInitializer && decl.id.type !== "Identifier" && !(isFor && (this.type === types$1._in || this.isContextual("of")))) {
        this.raise(this.lastTokEnd, "Complex binding patterns require an initialization value");
      } else {
        decl.init = null;
      }
      node2.declarations.push(this.finishNode(decl, "VariableDeclarator"));
      if (!this.eat(types$1.comma)) {
        break;
      }
    }
    return node2;
  };
  pp$8.parseVarId = function(decl, kind) {
    decl.id = kind === "using" || kind === "await using" ? this.parseIdent() : this.parseBindingAtom();
    this.checkLValPattern(decl.id, kind === "var" ? BIND_VAR : BIND_LEXICAL, false);
  };
  var FUNC_STATEMENT = 1;
  var FUNC_HANGING_STATEMENT = 2;
  var FUNC_NULLABLE_ID = 4;
  pp$8.parseFunction = function(node2, statement, allowExpressionBody, isAsync, forInit) {
    this.initFunction(node2);
    if (this.options.ecmaVersion >= 9 || this.options.ecmaVersion >= 6 && !isAsync) {
      if (this.type === types$1.star && statement & FUNC_HANGING_STATEMENT) {
        this.unexpected();
      }
      node2.generator = this.eat(types$1.star);
    }
    if (this.options.ecmaVersion >= 8) {
      node2.async = !!isAsync;
    }
    if (statement & FUNC_STATEMENT) {
      node2.id = statement & FUNC_NULLABLE_ID && this.type !== types$1.name ? null : this.parseIdent();
      if (node2.id && !(statement & FUNC_HANGING_STATEMENT)) {
        this.checkLValSimple(node2.id, this.strict || node2.generator || node2.async ? this.treatFunctionsAsVar ? BIND_VAR : BIND_LEXICAL : BIND_FUNCTION);
      }
    }
    var oldYieldPos = this.yieldPos, oldAwaitPos = this.awaitPos, oldAwaitIdentPos = this.awaitIdentPos;
    this.yieldPos = 0;
    this.awaitPos = 0;
    this.awaitIdentPos = 0;
    this.enterScope(functionFlags(node2.async, node2.generator));
    if (!(statement & FUNC_STATEMENT)) {
      node2.id = this.type === types$1.name ? this.parseIdent() : null;
    }
    this.parseFunctionParams(node2);
    this.parseFunctionBody(node2, allowExpressionBody, false, forInit);
    this.yieldPos = oldYieldPos;
    this.awaitPos = oldAwaitPos;
    this.awaitIdentPos = oldAwaitIdentPos;
    return this.finishNode(node2, statement & FUNC_STATEMENT ? "FunctionDeclaration" : "FunctionExpression");
  };
  pp$8.parseFunctionParams = function(node2) {
    this.expect(types$1.parenL);
    node2.params = this.parseBindingList(types$1.parenR, false, this.options.ecmaVersion >= 8);
    this.checkYieldAwaitInDefaultParams();
  };
  pp$8.parseClass = function(node2, isStatement) {
    this.next();
    var oldStrict = this.strict;
    this.strict = true;
    this.parseClassId(node2, isStatement);
    this.parseClassSuper(node2);
    var privateNameMap = this.enterClassBody();
    var classBody = this.startNode();
    var hadConstructor = false;
    classBody.body = [];
    this.expect(types$1.braceL);
    while (this.type !== types$1.braceR) {
      var element = this.parseClassElement(node2.superClass !== null);
      if (element) {
        classBody.body.push(element);
        if (element.type === "MethodDefinition" && element.kind === "constructor") {
          if (hadConstructor) {
            this.raiseRecoverable(element.start, "Duplicate constructor in the same class");
          }
          hadConstructor = true;
        } else if (element.key && element.key.type === "PrivateIdentifier" && isPrivateNameConflicted(privateNameMap, element)) {
          this.raiseRecoverable(element.key.start, "Identifier '#" + element.key.name + "' has already been declared");
        }
      }
    }
    this.strict = oldStrict;
    this.next();
    node2.body = this.finishNode(classBody, "ClassBody");
    this.exitClassBody();
    return this.finishNode(node2, isStatement ? "ClassDeclaration" : "ClassExpression");
  };
  pp$8.parseClassElement = function(constructorAllowsSuper) {
    if (this.eat(types$1.semi)) {
      return null;
    }
    var ecmaVersion2 = this.options.ecmaVersion;
    var node2 = this.startNode();
    var keyName = "";
    var isGenerator = false;
    var isAsync = false;
    var kind = "method";
    var isStatic = false;
    if (this.eatContextual("static")) {
      if (ecmaVersion2 >= 13 && this.eat(types$1.braceL)) {
        this.parseClassStaticBlock(node2);
        return node2;
      }
      if (this.isClassElementNameStart() || this.type === types$1.star) {
        isStatic = true;
      } else {
        keyName = "static";
      }
    }
    node2.static = isStatic;
    if (!keyName && ecmaVersion2 >= 8 && this.eatContextual("async")) {
      if ((this.isClassElementNameStart() || this.type === types$1.star) && !this.canInsertSemicolon()) {
        isAsync = true;
      } else {
        keyName = "async";
      }
    }
    if (!keyName && (ecmaVersion2 >= 9 || !isAsync) && this.eat(types$1.star)) {
      isGenerator = true;
    }
    if (!keyName && !isAsync && !isGenerator) {
      var lastValue = this.value;
      if (this.eatContextual("get") || this.eatContextual("set")) {
        if (this.isClassElementNameStart()) {
          kind = lastValue;
        } else {
          keyName = lastValue;
        }
      }
    }
    if (keyName) {
      node2.computed = false;
      node2.key = this.startNodeAt(this.lastTokStart, this.lastTokStartLoc);
      node2.key.name = keyName;
      this.finishNode(node2.key, "Identifier");
    } else {
      this.parseClassElementName(node2);
    }
    if (ecmaVersion2 < 13 || this.type === types$1.parenL || kind !== "method" || isGenerator || isAsync) {
      var isConstructor = !node2.static && checkKeyName(node2, "constructor");
      var allowsDirectSuper = isConstructor && constructorAllowsSuper;
      if (isConstructor && kind !== "method") {
        this.raise(node2.key.start, "Constructor can't have get/set modifier");
      }
      node2.kind = isConstructor ? "constructor" : kind;
      this.parseClassMethod(node2, isGenerator, isAsync, allowsDirectSuper);
    } else {
      this.parseClassField(node2);
    }
    return node2;
  };
  pp$8.isClassElementNameStart = function() {
    return this.type === types$1.name || this.type === types$1.privateId || this.type === types$1.num || this.type === types$1.string || this.type === types$1.bracketL || this.type.keyword;
  };
  pp$8.parseClassElementName = function(element) {
    if (this.type === types$1.privateId) {
      if (this.value === "constructor") {
        this.raise(this.start, "Classes can't have an element named '#constructor'");
      }
      element.computed = false;
      element.key = this.parsePrivateIdent();
    } else {
      this.parsePropertyName(element);
    }
  };
  pp$8.parseClassMethod = function(method, isGenerator, isAsync, allowsDirectSuper) {
    var key = method.key;
    if (method.kind === "constructor") {
      if (isGenerator) {
        this.raise(key.start, "Constructor can't be a generator");
      }
      if (isAsync) {
        this.raise(key.start, "Constructor can't be an async method");
      }
    } else if (method.static && checkKeyName(method, "prototype")) {
      this.raise(key.start, "Classes may not have a static property named prototype");
    }
    var value = method.value = this.parseMethod(isGenerator, isAsync, allowsDirectSuper);
    if (method.kind === "get" && value.params.length !== 0) {
      this.raiseRecoverable(value.start, "getter should have no params");
    }
    if (method.kind === "set" && value.params.length !== 1) {
      this.raiseRecoverable(value.start, "setter should have exactly one param");
    }
    if (method.kind === "set" && value.params[0].type === "RestElement") {
      this.raiseRecoverable(value.params[0].start, "Setter cannot use rest params");
    }
    return this.finishNode(method, "MethodDefinition");
  };
  pp$8.parseClassField = function(field2) {
    if (checkKeyName(field2, "constructor")) {
      this.raise(field2.key.start, "Classes can't have a field named 'constructor'");
    } else if (field2.static && checkKeyName(field2, "prototype")) {
      this.raise(field2.key.start, "Classes can't have a static field named 'prototype'");
    }
    if (this.eat(types$1.eq)) {
      this.enterScope(SCOPE_CLASS_FIELD_INIT | SCOPE_SUPER);
      field2.value = this.parseMaybeAssign();
      this.exitScope();
    } else {
      field2.value = null;
    }
    this.semicolon();
    return this.finishNode(field2, "PropertyDefinition");
  };
  pp$8.parseClassStaticBlock = function(node2) {
    node2.body = [];
    var oldLabels = this.labels;
    this.labels = [];
    this.enterScope(SCOPE_CLASS_STATIC_BLOCK | SCOPE_SUPER);
    while (this.type !== types$1.braceR) {
      var stmt = this.parseStatement(null);
      node2.body.push(stmt);
    }
    this.next();
    this.exitScope();
    this.labels = oldLabels;
    return this.finishNode(node2, "StaticBlock");
  };
  pp$8.parseClassId = function(node2, isStatement) {
    if (this.type === types$1.name) {
      node2.id = this.parseIdent();
      if (isStatement) {
        this.checkLValSimple(node2.id, BIND_LEXICAL, false);
      }
    } else {
      if (isStatement === true) {
        this.unexpected();
      }
      node2.id = null;
    }
  };
  pp$8.parseClassSuper = function(node2) {
    node2.superClass = this.eat(types$1._extends) ? this.parseExprSubscripts(null, false) : null;
  };
  pp$8.enterClassBody = function() {
    var element = { declared: /* @__PURE__ */ Object.create(null), used: [] };
    this.privateNameStack.push(element);
    return element.declared;
  };
  pp$8.exitClassBody = function() {
    var ref2 = this.privateNameStack.pop();
    var declared = ref2.declared;
    var used = ref2.used;
    if (!this.options.checkPrivateFields) {
      return;
    }
    var len = this.privateNameStack.length;
    var parent = len === 0 ? null : this.privateNameStack[len - 1];
    for (var i2 = 0; i2 < used.length; ++i2) {
      var id = used[i2];
      if (!hasOwn(declared, id.name)) {
        if (parent) {
          parent.used.push(id);
        } else {
          this.raiseRecoverable(id.start, "Private field '#" + id.name + "' must be declared in an enclosing class");
        }
      }
    }
  };
  function isPrivateNameConflicted(privateNameMap, element) {
    var name3 = element.key.name;
    var curr = privateNameMap[name3];
    var next = "true";
    if (element.type === "MethodDefinition" && (element.kind === "get" || element.kind === "set")) {
      next = (element.static ? "s" : "i") + element.kind;
    }
    if (curr === "iget" && next === "iset" || curr === "iset" && next === "iget" || curr === "sget" && next === "sset" || curr === "sset" && next === "sget") {
      privateNameMap[name3] = "true";
      return false;
    } else if (!curr) {
      privateNameMap[name3] = next;
      return false;
    } else {
      return true;
    }
  }
  function checkKeyName(node2, name3) {
    var computed = node2.computed;
    var key = node2.key;
    return !computed && (key.type === "Identifier" && key.name === name3 || key.type === "Literal" && key.value === name3);
  }
  pp$8.parseExportAllDeclaration = function(node2, exports) {
    if (this.options.ecmaVersion >= 11) {
      if (this.eatContextual("as")) {
        node2.exported = this.parseModuleExportName();
        this.checkExport(exports, node2.exported, this.lastTokStart);
      } else {
        node2.exported = null;
      }
    }
    this.expectContextual("from");
    if (this.type !== types$1.string) {
      this.unexpected();
    }
    node2.source = this.parseExprAtom();
    if (this.options.ecmaVersion >= 16) {
      node2.attributes = this.parseWithClause();
    }
    this.semicolon();
    return this.finishNode(node2, "ExportAllDeclaration");
  };
  pp$8.parseExport = function(node2, exports) {
    this.next();
    if (this.eat(types$1.star)) {
      return this.parseExportAllDeclaration(node2, exports);
    }
    if (this.eat(types$1._default)) {
      this.checkExport(exports, "default", this.lastTokStart);
      node2.declaration = this.parseExportDefaultDeclaration();
      return this.finishNode(node2, "ExportDefaultDeclaration");
    }
    if (this.shouldParseExportStatement()) {
      node2.declaration = this.parseExportDeclaration(node2);
      if (node2.declaration.type === "VariableDeclaration") {
        this.checkVariableExport(exports, node2.declaration.declarations);
      } else {
        this.checkExport(exports, node2.declaration.id, node2.declaration.id.start);
      }
      node2.specifiers = [];
      node2.source = null;
      if (this.options.ecmaVersion >= 16) {
        node2.attributes = [];
      }
    } else {
      node2.declaration = null;
      node2.specifiers = this.parseExportSpecifiers(exports);
      if (this.eatContextual("from")) {
        if (this.type !== types$1.string) {
          this.unexpected();
        }
        node2.source = this.parseExprAtom();
        if (this.options.ecmaVersion >= 16) {
          node2.attributes = this.parseWithClause();
        }
      } else {
        for (var i2 = 0, list2 = node2.specifiers; i2 < list2.length; i2 += 1) {
          var spec = list2[i2];
          this.checkUnreserved(spec.local);
          this.checkLocalExport(spec.local);
          if (spec.local.type === "Literal") {
            this.raise(spec.local.start, "A string literal cannot be used as an exported binding without `from`.");
          }
        }
        node2.source = null;
        if (this.options.ecmaVersion >= 16) {
          node2.attributes = [];
        }
      }
      this.semicolon();
    }
    return this.finishNode(node2, "ExportNamedDeclaration");
  };
  pp$8.parseExportDeclaration = function(node2) {
    return this.parseStatement(null);
  };
  pp$8.parseExportDefaultDeclaration = function() {
    var isAsync;
    if (this.type === types$1._function || (isAsync = this.isAsyncFunction())) {
      var fNode = this.startNode();
      this.next();
      if (isAsync) {
        this.next();
      }
      return this.parseFunction(fNode, FUNC_STATEMENT | FUNC_NULLABLE_ID, false, isAsync);
    } else if (this.type === types$1._class) {
      var cNode = this.startNode();
      return this.parseClass(cNode, "nullableID");
    } else {
      var declaration = this.parseMaybeAssign();
      this.semicolon();
      return declaration;
    }
  };
  pp$8.checkExport = function(exports, name3, pos) {
    if (!exports) {
      return;
    }
    if (typeof name3 !== "string") {
      name3 = name3.type === "Identifier" ? name3.name : name3.value;
    }
    if (hasOwn(exports, name3)) {
      this.raiseRecoverable(pos, "Duplicate export '" + name3 + "'");
    }
    exports[name3] = true;
  };
  pp$8.checkPatternExport = function(exports, pat) {
    var type = pat.type;
    if (type === "Identifier") {
      this.checkExport(exports, pat, pat.start);
    } else if (type === "ObjectPattern") {
      for (var i2 = 0, list2 = pat.properties; i2 < list2.length; i2 += 1) {
        var prop = list2[i2];
        this.checkPatternExport(exports, prop);
      }
    } else if (type === "ArrayPattern") {
      for (var i$1 = 0, list$1 = pat.elements; i$1 < list$1.length; i$1 += 1) {
        var elt = list$1[i$1];
        if (elt) {
          this.checkPatternExport(exports, elt);
        }
      }
    } else if (type === "Property") {
      this.checkPatternExport(exports, pat.value);
    } else if (type === "AssignmentPattern") {
      this.checkPatternExport(exports, pat.left);
    } else if (type === "RestElement") {
      this.checkPatternExport(exports, pat.argument);
    }
  };
  pp$8.checkVariableExport = function(exports, decls) {
    if (!exports) {
      return;
    }
    for (var i2 = 0, list2 = decls; i2 < list2.length; i2 += 1) {
      var decl = list2[i2];
      this.checkPatternExport(exports, decl.id);
    }
  };
  pp$8.shouldParseExportStatement = function() {
    return this.type.keyword === "var" || this.type.keyword === "const" || this.type.keyword === "class" || this.type.keyword === "function" || this.isLet() || this.isAsyncFunction();
  };
  pp$8.parseExportSpecifier = function(exports) {
    var node2 = this.startNode();
    node2.local = this.parseModuleExportName();
    node2.exported = this.eatContextual("as") ? this.parseModuleExportName() : node2.local;
    this.checkExport(
      exports,
      node2.exported,
      node2.exported.start
    );
    return this.finishNode(node2, "ExportSpecifier");
  };
  pp$8.parseExportSpecifiers = function(exports) {
    var nodes = [], first = true;
    this.expect(types$1.braceL);
    while (!this.eat(types$1.braceR)) {
      if (!first) {
        this.expect(types$1.comma);
        if (this.afterTrailingComma(types$1.braceR)) {
          break;
        }
      } else {
        first = false;
      }
      nodes.push(this.parseExportSpecifier(exports));
    }
    return nodes;
  };
  pp$8.parseImport = function(node2) {
    this.next();
    if (this.type === types$1.string) {
      node2.specifiers = empty$1;
      node2.source = this.parseExprAtom();
    } else {
      node2.specifiers = this.parseImportSpecifiers();
      this.expectContextual("from");
      node2.source = this.type === types$1.string ? this.parseExprAtom() : this.unexpected();
    }
    if (this.options.ecmaVersion >= 16) {
      node2.attributes = this.parseWithClause();
    }
    this.semicolon();
    return this.finishNode(node2, "ImportDeclaration");
  };
  pp$8.parseImportSpecifier = function() {
    var node2 = this.startNode();
    node2.imported = this.parseModuleExportName();
    if (this.eatContextual("as")) {
      node2.local = this.parseIdent();
    } else {
      this.checkUnreserved(node2.imported);
      node2.local = node2.imported;
    }
    this.checkLValSimple(node2.local, BIND_LEXICAL);
    return this.finishNode(node2, "ImportSpecifier");
  };
  pp$8.parseImportDefaultSpecifier = function() {
    var node2 = this.startNode();
    node2.local = this.parseIdent();
    this.checkLValSimple(node2.local, BIND_LEXICAL);
    return this.finishNode(node2, "ImportDefaultSpecifier");
  };
  pp$8.parseImportNamespaceSpecifier = function() {
    var node2 = this.startNode();
    this.next();
    this.expectContextual("as");
    node2.local = this.parseIdent();
    this.checkLValSimple(node2.local, BIND_LEXICAL);
    return this.finishNode(node2, "ImportNamespaceSpecifier");
  };
  pp$8.parseImportSpecifiers = function() {
    var nodes = [], first = true;
    if (this.type === types$1.name) {
      nodes.push(this.parseImportDefaultSpecifier());
      if (!this.eat(types$1.comma)) {
        return nodes;
      }
    }
    if (this.type === types$1.star) {
      nodes.push(this.parseImportNamespaceSpecifier());
      return nodes;
    }
    this.expect(types$1.braceL);
    while (!this.eat(types$1.braceR)) {
      if (!first) {
        this.expect(types$1.comma);
        if (this.afterTrailingComma(types$1.braceR)) {
          break;
        }
      } else {
        first = false;
      }
      nodes.push(this.parseImportSpecifier());
    }
    return nodes;
  };
  pp$8.parseWithClause = function() {
    var nodes = [];
    if (!this.eat(types$1._with)) {
      return nodes;
    }
    this.expect(types$1.braceL);
    var attributeKeys = {};
    var first = true;
    while (!this.eat(types$1.braceR)) {
      if (!first) {
        this.expect(types$1.comma);
        if (this.afterTrailingComma(types$1.braceR)) {
          break;
        }
      } else {
        first = false;
      }
      var attr = this.parseImportAttribute();
      var keyName = attr.key.type === "Identifier" ? attr.key.name : attr.key.value;
      if (hasOwn(attributeKeys, keyName)) {
        this.raiseRecoverable(attr.key.start, "Duplicate attribute key '" + keyName + "'");
      }
      attributeKeys[keyName] = true;
      nodes.push(attr);
    }
    return nodes;
  };
  pp$8.parseImportAttribute = function() {
    var node2 = this.startNode();
    node2.key = this.type === types$1.string ? this.parseExprAtom() : this.parseIdent(this.options.allowReserved !== "never");
    this.expect(types$1.colon);
    if (this.type !== types$1.string) {
      this.unexpected();
    }
    node2.value = this.parseExprAtom();
    return this.finishNode(node2, "ImportAttribute");
  };
  pp$8.parseModuleExportName = function() {
    if (this.options.ecmaVersion >= 13 && this.type === types$1.string) {
      var stringLiteral = this.parseLiteral(this.value);
      if (loneSurrogate.test(stringLiteral.value)) {
        this.raise(stringLiteral.start, "An export name cannot include a lone surrogate.");
      }
      return stringLiteral;
    }
    return this.parseIdent(true);
  };
  pp$8.adaptDirectivePrologue = function(statements2) {
    for (var i2 = 0; i2 < statements2.length && this.isDirectiveCandidate(statements2[i2]); ++i2) {
      statements2[i2].directive = statements2[i2].expression.raw.slice(1, -1);
    }
  };
  pp$8.isDirectiveCandidate = function(statement) {
    return this.options.ecmaVersion >= 5 && statement.type === "ExpressionStatement" && statement.expression.type === "Literal" && typeof statement.expression.value === "string" && // Reject parenthesized strings.
    (this.input[statement.start] === '"' || this.input[statement.start] === "'");
  };
  var pp$7 = Parser.prototype;
  pp$7.toAssignable = function(node2, isBinding, refDestructuringErrors) {
    if (this.options.ecmaVersion >= 6 && node2) {
      switch (node2.type) {
        case "Identifier":
          if (this.inAsync && node2.name === "await") {
            this.raise(node2.start, "Cannot use 'await' as identifier inside an async function");
          }
          break;
        case "ObjectPattern":
        case "ArrayPattern":
        case "AssignmentPattern":
        case "RestElement":
          break;
        case "ObjectExpression":
          node2.type = "ObjectPattern";
          if (refDestructuringErrors) {
            this.checkPatternErrors(refDestructuringErrors, true);
          }
          for (var i2 = 0, list2 = node2.properties; i2 < list2.length; i2 += 1) {
            var prop = list2[i2];
            this.toAssignable(prop, isBinding);
            if (prop.type === "RestElement" && (prop.argument.type === "ArrayPattern" || prop.argument.type === "ObjectPattern")) {
              this.raise(prop.argument.start, "Unexpected token");
            }
          }
          break;
        case "Property":
          if (node2.kind !== "init") {
            this.raise(node2.key.start, "Object pattern can't contain getter or setter");
          }
          this.toAssignable(node2.value, isBinding);
          break;
        case "ArrayExpression":
          node2.type = "ArrayPattern";
          if (refDestructuringErrors) {
            this.checkPatternErrors(refDestructuringErrors, true);
          }
          this.toAssignableList(node2.elements, isBinding);
          break;
        case "SpreadElement":
          node2.type = "RestElement";
          this.toAssignable(node2.argument, isBinding);
          if (node2.argument.type === "AssignmentPattern") {
            this.raise(node2.argument.start, "Rest elements cannot have a default value");
          }
          break;
        case "AssignmentExpression":
          if (node2.operator !== "=") {
            this.raise(node2.left.end, "Only '=' operator can be used for specifying default value.");
          }
          node2.type = "AssignmentPattern";
          delete node2.operator;
          this.toAssignable(node2.left, isBinding);
          break;
        case "ParenthesizedExpression":
          this.toAssignable(node2.expression, isBinding, refDestructuringErrors);
          break;
        case "ChainExpression":
          this.raiseRecoverable(node2.start, "Optional chaining cannot appear in left-hand side");
          break;
        case "MemberExpression":
          if (!isBinding) {
            break;
          }
        default:
          this.raise(node2.start, "Assigning to rvalue");
      }
    } else if (refDestructuringErrors) {
      this.checkPatternErrors(refDestructuringErrors, true);
    }
    return node2;
  };
  pp$7.toAssignableList = function(exprList, isBinding) {
    var end = exprList.length;
    for (var i2 = 0; i2 < end; i2++) {
      var elt = exprList[i2];
      if (elt) {
        this.toAssignable(elt, isBinding);
      }
    }
    if (end) {
      var last = exprList[end - 1];
      if (this.options.ecmaVersion === 6 && isBinding && last && last.type === "RestElement" && last.argument.type !== "Identifier") {
        this.unexpected(last.argument.start);
      }
    }
    return exprList;
  };
  pp$7.parseSpread = function(refDestructuringErrors) {
    var node2 = this.startNode();
    this.next();
    node2.argument = this.parseMaybeAssign(false, refDestructuringErrors);
    return this.finishNode(node2, "SpreadElement");
  };
  pp$7.parseRestBinding = function() {
    var node2 = this.startNode();
    this.next();
    if (this.options.ecmaVersion === 6 && this.type !== types$1.name) {
      this.unexpected();
    }
    node2.argument = this.parseBindingAtom();
    return this.finishNode(node2, "RestElement");
  };
  pp$7.parseBindingAtom = function() {
    if (this.options.ecmaVersion >= 6) {
      switch (this.type) {
        case types$1.bracketL:
          var node2 = this.startNode();
          this.next();
          node2.elements = this.parseBindingList(types$1.bracketR, true, true);
          return this.finishNode(node2, "ArrayPattern");
        case types$1.braceL:
          return this.parseObj(true);
      }
    }
    return this.parseIdent();
  };
  pp$7.parseBindingList = function(close, allowEmpty, allowTrailingComma, allowModifiers) {
    var elts = [], first = true;
    while (!this.eat(close)) {
      if (first) {
        first = false;
      } else {
        this.expect(types$1.comma);
      }
      if (allowEmpty && this.type === types$1.comma) {
        elts.push(null);
      } else if (allowTrailingComma && this.afterTrailingComma(close)) {
        break;
      } else if (this.type === types$1.ellipsis) {
        var rest = this.parseRestBinding();
        this.parseBindingListItem(rest);
        elts.push(rest);
        if (this.type === types$1.comma) {
          this.raiseRecoverable(this.start, "Comma is not permitted after the rest element");
        }
        this.expect(close);
        break;
      } else {
        elts.push(this.parseAssignableListItem(allowModifiers));
      }
    }
    return elts;
  };
  pp$7.parseAssignableListItem = function(allowModifiers) {
    var elem = this.parseMaybeDefault(this.start, this.startLoc);
    this.parseBindingListItem(elem);
    return elem;
  };
  pp$7.parseBindingListItem = function(param) {
    return param;
  };
  pp$7.parseMaybeDefault = function(startPos, startLoc, left) {
    left = left || this.parseBindingAtom();
    if (this.options.ecmaVersion < 6 || !this.eat(types$1.eq)) {
      return left;
    }
    var node2 = this.startNodeAt(startPos, startLoc);
    node2.left = left;
    node2.right = this.parseMaybeAssign();
    return this.finishNode(node2, "AssignmentPattern");
  };
  pp$7.checkLValSimple = function(expr, bindingType, checkClashes) {
    if (bindingType === void 0) bindingType = BIND_NONE;
    var isBind = bindingType !== BIND_NONE;
    switch (expr.type) {
      case "Identifier":
        if (this.strict && this.reservedWordsStrictBind.test(expr.name)) {
          this.raiseRecoverable(expr.start, (isBind ? "Binding " : "Assigning to ") + expr.name + " in strict mode");
        }
        if (isBind) {
          if (bindingType === BIND_LEXICAL && expr.name === "let") {
            this.raiseRecoverable(expr.start, "let is disallowed as a lexically bound name");
          }
          if (checkClashes) {
            if (hasOwn(checkClashes, expr.name)) {
              this.raiseRecoverable(expr.start, "Argument name clash");
            }
            checkClashes[expr.name] = true;
          }
          if (bindingType !== BIND_OUTSIDE) {
            this.declareName(expr.name, bindingType, expr.start);
          }
        }
        break;
      case "ChainExpression":
        this.raiseRecoverable(expr.start, "Optional chaining cannot appear in left-hand side");
        break;
      case "MemberExpression":
        if (isBind) {
          this.raiseRecoverable(expr.start, "Binding member expression");
        }
        break;
      case "ParenthesizedExpression":
        if (isBind) {
          this.raiseRecoverable(expr.start, "Binding parenthesized expression");
        }
        return this.checkLValSimple(expr.expression, bindingType, checkClashes);
      default:
        this.raise(expr.start, (isBind ? "Binding" : "Assigning to") + " rvalue");
    }
  };
  pp$7.checkLValPattern = function(expr, bindingType, checkClashes) {
    if (bindingType === void 0) bindingType = BIND_NONE;
    switch (expr.type) {
      case "ObjectPattern":
        for (var i2 = 0, list2 = expr.properties; i2 < list2.length; i2 += 1) {
          var prop = list2[i2];
          this.checkLValInnerPattern(prop, bindingType, checkClashes);
        }
        break;
      case "ArrayPattern":
        for (var i$1 = 0, list$1 = expr.elements; i$1 < list$1.length; i$1 += 1) {
          var elem = list$1[i$1];
          if (elem) {
            this.checkLValInnerPattern(elem, bindingType, checkClashes);
          }
        }
        break;
      default:
        this.checkLValSimple(expr, bindingType, checkClashes);
    }
  };
  pp$7.checkLValInnerPattern = function(expr, bindingType, checkClashes) {
    if (bindingType === void 0) bindingType = BIND_NONE;
    switch (expr.type) {
      case "Property":
        this.checkLValInnerPattern(expr.value, bindingType, checkClashes);
        break;
      case "AssignmentPattern":
        this.checkLValPattern(expr.left, bindingType, checkClashes);
        break;
      case "RestElement":
        this.checkLValPattern(expr.argument, bindingType, checkClashes);
        break;
      default:
        this.checkLValPattern(expr, bindingType, checkClashes);
    }
  };
  var TokContext = function TokContext2(token, isExpr, preserveSpace, override, generator) {
    this.token = token;
    this.isExpr = !!isExpr;
    this.preserveSpace = !!preserveSpace;
    this.override = override;
    this.generator = !!generator;
  };
  var types = {
    b_stat: new TokContext("{", false),
    b_expr: new TokContext("{", true),
    b_tmpl: new TokContext("${", false),
    p_stat: new TokContext("(", false),
    p_expr: new TokContext("(", true),
    q_tmpl: new TokContext("`", true, true, function(p) {
      return p.tryReadTemplateToken();
    }),
    f_stat: new TokContext("function", false),
    f_expr: new TokContext("function", true),
    f_expr_gen: new TokContext("function", true, false, null, true),
    f_gen: new TokContext("function", false, false, null, true)
  };
  var pp$6 = Parser.prototype;
  pp$6.initialContext = function() {
    return [types.b_stat];
  };
  pp$6.curContext = function() {
    return this.context[this.context.length - 1];
  };
  pp$6.braceIsBlock = function(prevType) {
    var parent = this.curContext();
    if (parent === types.f_expr || parent === types.f_stat) {
      return true;
    }
    if (prevType === types$1.colon && (parent === types.b_stat || parent === types.b_expr)) {
      return !parent.isExpr;
    }
    if (prevType === types$1._return || prevType === types$1.name && this.exprAllowed) {
      return lineBreak.test(this.input.slice(this.lastTokEnd, this.start));
    }
    if (prevType === types$1._else || prevType === types$1.semi || prevType === types$1.eof || prevType === types$1.parenR || prevType === types$1.arrow) {
      return true;
    }
    if (prevType === types$1.braceL) {
      return parent === types.b_stat;
    }
    if (prevType === types$1._var || prevType === types$1._const || prevType === types$1.name) {
      return false;
    }
    return !this.exprAllowed;
  };
  pp$6.inGeneratorContext = function() {
    for (var i2 = this.context.length - 1; i2 >= 1; i2--) {
      var context = this.context[i2];
      if (context.token === "function") {
        return context.generator;
      }
    }
    return false;
  };
  pp$6.updateContext = function(prevType) {
    var update, type = this.type;
    if (type.keyword && prevType === types$1.dot) {
      this.exprAllowed = false;
    } else if (update = type.updateContext) {
      update.call(this, prevType);
    } else {
      this.exprAllowed = type.beforeExpr;
    }
  };
  pp$6.overrideContext = function(tokenCtx) {
    if (this.curContext() !== tokenCtx) {
      this.context[this.context.length - 1] = tokenCtx;
    }
  };
  types$1.parenR.updateContext = types$1.braceR.updateContext = function() {
    if (this.context.length === 1) {
      this.exprAllowed = true;
      return;
    }
    var out = this.context.pop();
    if (out === types.b_stat && this.curContext().token === "function") {
      out = this.context.pop();
    }
    this.exprAllowed = !out.isExpr;
  };
  types$1.braceL.updateContext = function(prevType) {
    this.context.push(this.braceIsBlock(prevType) ? types.b_stat : types.b_expr);
    this.exprAllowed = true;
  };
  types$1.dollarBraceL.updateContext = function() {
    this.context.push(types.b_tmpl);
    this.exprAllowed = true;
  };
  types$1.parenL.updateContext = function(prevType) {
    var statementParens = prevType === types$1._if || prevType === types$1._for || prevType === types$1._with || prevType === types$1._while;
    this.context.push(statementParens ? types.p_stat : types.p_expr);
    this.exprAllowed = true;
  };
  types$1.incDec.updateContext = function() {
  };
  types$1._function.updateContext = types$1._class.updateContext = function(prevType) {
    if (prevType.beforeExpr && prevType !== types$1._else && !(prevType === types$1.semi && this.curContext() !== types.p_stat) && !(prevType === types$1._return && lineBreak.test(this.input.slice(this.lastTokEnd, this.start))) && !((prevType === types$1.colon || prevType === types$1.braceL) && this.curContext() === types.b_stat)) {
      this.context.push(types.f_expr);
    } else {
      this.context.push(types.f_stat);
    }
    this.exprAllowed = false;
  };
  types$1.colon.updateContext = function() {
    if (this.curContext().token === "function") {
      this.context.pop();
    }
    this.exprAllowed = true;
  };
  types$1.backQuote.updateContext = function() {
    if (this.curContext() === types.q_tmpl) {
      this.context.pop();
    } else {
      this.context.push(types.q_tmpl);
    }
    this.exprAllowed = false;
  };
  types$1.star.updateContext = function(prevType) {
    if (prevType === types$1._function) {
      var index = this.context.length - 1;
      if (this.context[index] === types.f_expr) {
        this.context[index] = types.f_expr_gen;
      } else {
        this.context[index] = types.f_gen;
      }
    }
    this.exprAllowed = true;
  };
  types$1.name.updateContext = function(prevType) {
    var allowed = false;
    if (this.options.ecmaVersion >= 6 && prevType !== types$1.dot) {
      if (this.value === "of" && !this.exprAllowed || this.value === "yield" && this.inGeneratorContext()) {
        allowed = true;
      }
    }
    this.exprAllowed = allowed;
  };
  var pp$5 = Parser.prototype;
  pp$5.checkPropClash = function(prop, propHash, refDestructuringErrors) {
    if (this.options.ecmaVersion >= 9 && prop.type === "SpreadElement") {
      return;
    }
    if (this.options.ecmaVersion >= 6 && (prop.computed || prop.method || prop.shorthand)) {
      return;
    }
    var key = prop.key;
    var name3;
    switch (key.type) {
      case "Identifier":
        name3 = key.name;
        break;
      case "Literal":
        name3 = String(key.value);
        break;
      default:
        return;
    }
    var kind = prop.kind;
    if (this.options.ecmaVersion >= 6) {
      if (name3 === "__proto__" && kind === "init") {
        if (propHash.proto) {
          if (refDestructuringErrors) {
            if (refDestructuringErrors.doubleProto < 0) {
              refDestructuringErrors.doubleProto = key.start;
            }
          } else {
            this.raiseRecoverable(key.start, "Redefinition of __proto__ property");
          }
        }
        propHash.proto = true;
      }
      return;
    }
    name3 = "$" + name3;
    var other = propHash[name3];
    if (other) {
      var redefinition;
      if (kind === "init") {
        redefinition = this.strict && other.init || other.get || other.set;
      } else {
        redefinition = other.init || other[kind];
      }
      if (redefinition) {
        this.raiseRecoverable(key.start, "Redefinition of property");
      }
    } else {
      other = propHash[name3] = {
        init: false,
        get: false,
        set: false
      };
    }
    other[kind] = true;
  };
  pp$5.parseExpression = function(forInit, refDestructuringErrors) {
    var startPos = this.start, startLoc = this.startLoc;
    var expr = this.parseMaybeAssign(forInit, refDestructuringErrors);
    if (this.type === types$1.comma) {
      var node2 = this.startNodeAt(startPos, startLoc);
      node2.expressions = [expr];
      while (this.eat(types$1.comma)) {
        node2.expressions.push(this.parseMaybeAssign(forInit, refDestructuringErrors));
      }
      return this.finishNode(node2, "SequenceExpression");
    }
    return expr;
  };
  pp$5.parseMaybeAssign = function(forInit, refDestructuringErrors, afterLeftParse) {
    if (this.isContextual("yield")) {
      if (this.inGenerator) {
        return this.parseYield(forInit);
      } else {
        this.exprAllowed = false;
      }
    }
    var ownDestructuringErrors = false, oldParenAssign = -1, oldTrailingComma = -1, oldDoubleProto = -1;
    if (refDestructuringErrors) {
      oldParenAssign = refDestructuringErrors.parenthesizedAssign;
      oldTrailingComma = refDestructuringErrors.trailingComma;
      oldDoubleProto = refDestructuringErrors.doubleProto;
      refDestructuringErrors.parenthesizedAssign = refDestructuringErrors.trailingComma = -1;
    } else {
      refDestructuringErrors = new DestructuringErrors();
      ownDestructuringErrors = true;
    }
    var startPos = this.start, startLoc = this.startLoc;
    if (this.type === types$1.parenL || this.type === types$1.name) {
      this.potentialArrowAt = this.start;
      this.potentialArrowInForAwait = forInit === "await";
    }
    var left = this.parseMaybeConditional(forInit, refDestructuringErrors);
    if (afterLeftParse) {
      left = afterLeftParse.call(this, left, startPos, startLoc);
    }
    if (this.type.isAssign) {
      var node2 = this.startNodeAt(startPos, startLoc);
      node2.operator = this.value;
      if (this.type === types$1.eq) {
        left = this.toAssignable(left, false, refDestructuringErrors);
      }
      if (!ownDestructuringErrors) {
        refDestructuringErrors.parenthesizedAssign = refDestructuringErrors.trailingComma = refDestructuringErrors.doubleProto = -1;
      }
      if (refDestructuringErrors.shorthandAssign >= left.start) {
        refDestructuringErrors.shorthandAssign = -1;
      }
      if (this.type === types$1.eq) {
        this.checkLValPattern(left);
      } else {
        this.checkLValSimple(left);
      }
      node2.left = left;
      this.next();
      node2.right = this.parseMaybeAssign(forInit);
      if (oldDoubleProto > -1) {
        refDestructuringErrors.doubleProto = oldDoubleProto;
      }
      return this.finishNode(node2, "AssignmentExpression");
    } else {
      if (ownDestructuringErrors) {
        this.checkExpressionErrors(refDestructuringErrors, true);
      }
    }
    if (oldParenAssign > -1) {
      refDestructuringErrors.parenthesizedAssign = oldParenAssign;
    }
    if (oldTrailingComma > -1) {
      refDestructuringErrors.trailingComma = oldTrailingComma;
    }
    return left;
  };
  pp$5.parseMaybeConditional = function(forInit, refDestructuringErrors) {
    var startPos = this.start, startLoc = this.startLoc;
    var expr = this.parseExprOps(forInit, refDestructuringErrors);
    if (this.checkExpressionErrors(refDestructuringErrors)) {
      return expr;
    }
    if (this.eat(types$1.question)) {
      var node2 = this.startNodeAt(startPos, startLoc);
      node2.test = expr;
      node2.consequent = this.parseMaybeAssign();
      this.expect(types$1.colon);
      node2.alternate = this.parseMaybeAssign(forInit);
      return this.finishNode(node2, "ConditionalExpression");
    }
    return expr;
  };
  pp$5.parseExprOps = function(forInit, refDestructuringErrors) {
    var startPos = this.start, startLoc = this.startLoc;
    var expr = this.parseMaybeUnary(refDestructuringErrors, false, false, forInit);
    if (this.checkExpressionErrors(refDestructuringErrors)) {
      return expr;
    }
    return expr.start === startPos && expr.type === "ArrowFunctionExpression" ? expr : this.parseExprOp(expr, startPos, startLoc, -1, forInit);
  };
  pp$5.parseExprOp = function(left, leftStartPos, leftStartLoc, minPrec, forInit) {
    var prec = this.type.binop;
    if (prec != null && (!forInit || this.type !== types$1._in)) {
      if (prec > minPrec) {
        var logical = this.type === types$1.logicalOR || this.type === types$1.logicalAND;
        var coalesce = this.type === types$1.coalesce;
        if (coalesce) {
          prec = types$1.logicalAND.binop;
        }
        var op = this.value;
        this.next();
        var startPos = this.start, startLoc = this.startLoc;
        var right = this.parseExprOp(this.parseMaybeUnary(null, false, false, forInit), startPos, startLoc, prec, forInit);
        var node2 = this.buildBinary(leftStartPos, leftStartLoc, left, right, op, logical || coalesce);
        if (logical && this.type === types$1.coalesce || coalesce && (this.type === types$1.logicalOR || this.type === types$1.logicalAND)) {
          this.raiseRecoverable(this.start, "Logical expressions and coalesce expressions cannot be mixed. Wrap either by parentheses");
        }
        return this.parseExprOp(node2, leftStartPos, leftStartLoc, minPrec, forInit);
      }
    }
    return left;
  };
  pp$5.buildBinary = function(startPos, startLoc, left, right, op, logical) {
    if (right.type === "PrivateIdentifier") {
      this.raise(right.start, "Private identifier can only be left side of binary expression");
    }
    var node2 = this.startNodeAt(startPos, startLoc);
    node2.left = left;
    node2.operator = op;
    node2.right = right;
    return this.finishNode(node2, logical ? "LogicalExpression" : "BinaryExpression");
  };
  pp$5.parseMaybeUnary = function(refDestructuringErrors, sawUnary, incDec, forInit) {
    var startPos = this.start, startLoc = this.startLoc, expr;
    if (this.isContextual("await") && this.canAwait) {
      expr = this.parseAwait(forInit);
      sawUnary = true;
    } else if (this.type.prefix) {
      var node2 = this.startNode(), update = this.type === types$1.incDec;
      node2.operator = this.value;
      node2.prefix = true;
      this.next();
      node2.argument = this.parseMaybeUnary(null, true, update, forInit);
      this.checkExpressionErrors(refDestructuringErrors, true);
      if (update) {
        this.checkLValSimple(node2.argument);
      } else if (this.strict && node2.operator === "delete" && isLocalVariableAccess(node2.argument)) {
        this.raiseRecoverable(node2.start, "Deleting local variable in strict mode");
      } else if (node2.operator === "delete" && isPrivateFieldAccess(node2.argument)) {
        this.raiseRecoverable(node2.start, "Private fields can not be deleted");
      } else {
        sawUnary = true;
      }
      expr = this.finishNode(node2, update ? "UpdateExpression" : "UnaryExpression");
    } else if (!sawUnary && this.type === types$1.privateId) {
      if ((forInit || this.privateNameStack.length === 0) && this.options.checkPrivateFields) {
        this.unexpected();
      }
      expr = this.parsePrivateIdent();
      if (this.type !== types$1._in) {
        this.unexpected();
      }
    } else {
      expr = this.parseExprSubscripts(refDestructuringErrors, forInit);
      if (this.checkExpressionErrors(refDestructuringErrors)) {
        return expr;
      }
      while (this.type.postfix && !this.canInsertSemicolon()) {
        var node$1 = this.startNodeAt(startPos, startLoc);
        node$1.operator = this.value;
        node$1.prefix = false;
        node$1.argument = expr;
        this.checkLValSimple(expr);
        this.next();
        expr = this.finishNode(node$1, "UpdateExpression");
      }
    }
    if (!incDec && this.eat(types$1.starstar)) {
      if (sawUnary) {
        this.unexpected(this.lastTokStart);
      } else {
        return this.buildBinary(startPos, startLoc, expr, this.parseMaybeUnary(null, false, false, forInit), "**", false);
      }
    } else {
      return expr;
    }
  };
  function isLocalVariableAccess(node2) {
    return node2.type === "Identifier" || node2.type === "ParenthesizedExpression" && isLocalVariableAccess(node2.expression);
  }
  function isPrivateFieldAccess(node2) {
    return node2.type === "MemberExpression" && node2.property.type === "PrivateIdentifier" || node2.type === "ChainExpression" && isPrivateFieldAccess(node2.expression) || node2.type === "ParenthesizedExpression" && isPrivateFieldAccess(node2.expression);
  }
  pp$5.parseExprSubscripts = function(refDestructuringErrors, forInit) {
    var startPos = this.start, startLoc = this.startLoc;
    var expr = this.parseExprAtom(refDestructuringErrors, forInit);
    if (expr.type === "ArrowFunctionExpression" && this.input.slice(this.lastTokStart, this.lastTokEnd) !== ")") {
      return expr;
    }
    var result = this.parseSubscripts(expr, startPos, startLoc, false, forInit);
    if (refDestructuringErrors && result.type === "MemberExpression") {
      if (refDestructuringErrors.parenthesizedAssign >= result.start) {
        refDestructuringErrors.parenthesizedAssign = -1;
      }
      if (refDestructuringErrors.parenthesizedBind >= result.start) {
        refDestructuringErrors.parenthesizedBind = -1;
      }
      if (refDestructuringErrors.trailingComma >= result.start) {
        refDestructuringErrors.trailingComma = -1;
      }
    }
    return result;
  };
  pp$5.parseSubscripts = function(base, startPos, startLoc, noCalls, forInit) {
    var maybeAsyncArrow = this.options.ecmaVersion >= 8 && base.type === "Identifier" && base.name === "async" && this.lastTokEnd === base.end && !this.canInsertSemicolon() && base.end - base.start === 5 && this.potentialArrowAt === base.start;
    var optionalChained = false;
    while (true) {
      var element = this.parseSubscript(base, startPos, startLoc, noCalls, maybeAsyncArrow, optionalChained, forInit);
      if (element.optional) {
        optionalChained = true;
      }
      if (element === base || element.type === "ArrowFunctionExpression") {
        if (optionalChained) {
          var chainNode = this.startNodeAt(startPos, startLoc);
          chainNode.expression = element;
          element = this.finishNode(chainNode, "ChainExpression");
        }
        return element;
      }
      base = element;
    }
  };
  pp$5.shouldParseAsyncArrow = function() {
    return !this.canInsertSemicolon() && this.eat(types$1.arrow);
  };
  pp$5.parseSubscriptAsyncArrow = function(startPos, startLoc, exprList, forInit) {
    return this.parseArrowExpression(this.startNodeAt(startPos, startLoc), exprList, true, forInit);
  };
  pp$5.parseSubscript = function(base, startPos, startLoc, noCalls, maybeAsyncArrow, optionalChained, forInit) {
    var optionalSupported = this.options.ecmaVersion >= 11;
    var optional = optionalSupported && this.eat(types$1.questionDot);
    if (noCalls && optional) {
      this.raise(this.lastTokStart, "Optional chaining cannot appear in the callee of new expressions");
    }
    var computed = this.eat(types$1.bracketL);
    if (computed || optional && this.type !== types$1.parenL && this.type !== types$1.backQuote || this.eat(types$1.dot)) {
      var node2 = this.startNodeAt(startPos, startLoc);
      node2.object = base;
      if (computed) {
        node2.property = this.parseExpression();
        this.expect(types$1.bracketR);
      } else if (this.type === types$1.privateId && base.type !== "Super") {
        node2.property = this.parsePrivateIdent();
      } else {
        node2.property = this.parseIdent(this.options.allowReserved !== "never");
      }
      node2.computed = !!computed;
      if (optionalSupported) {
        node2.optional = optional;
      }
      base = this.finishNode(node2, "MemberExpression");
    } else if (!noCalls && this.eat(types$1.parenL)) {
      var refDestructuringErrors = new DestructuringErrors(), oldYieldPos = this.yieldPos, oldAwaitPos = this.awaitPos, oldAwaitIdentPos = this.awaitIdentPos;
      this.yieldPos = 0;
      this.awaitPos = 0;
      this.awaitIdentPos = 0;
      var exprList = this.parseExprList(types$1.parenR, this.options.ecmaVersion >= 8, false, refDestructuringErrors);
      if (maybeAsyncArrow && !optional && this.shouldParseAsyncArrow()) {
        this.checkPatternErrors(refDestructuringErrors, false);
        this.checkYieldAwaitInDefaultParams();
        if (this.awaitIdentPos > 0) {
          this.raise(this.awaitIdentPos, "Cannot use 'await' as identifier inside an async function");
        }
        this.yieldPos = oldYieldPos;
        this.awaitPos = oldAwaitPos;
        this.awaitIdentPos = oldAwaitIdentPos;
        return this.parseSubscriptAsyncArrow(startPos, startLoc, exprList, forInit);
      }
      this.checkExpressionErrors(refDestructuringErrors, true);
      this.yieldPos = oldYieldPos || this.yieldPos;
      this.awaitPos = oldAwaitPos || this.awaitPos;
      this.awaitIdentPos = oldAwaitIdentPos || this.awaitIdentPos;
      var node$1 = this.startNodeAt(startPos, startLoc);
      node$1.callee = base;
      node$1.arguments = exprList;
      if (optionalSupported) {
        node$1.optional = optional;
      }
      base = this.finishNode(node$1, "CallExpression");
    } else if (this.type === types$1.backQuote) {
      if (optional || optionalChained) {
        this.raise(this.start, "Optional chaining cannot appear in the tag of tagged template expressions");
      }
      var node$2 = this.startNodeAt(startPos, startLoc);
      node$2.tag = base;
      node$2.quasi = this.parseTemplate({ isTagged: true });
      base = this.finishNode(node$2, "TaggedTemplateExpression");
    }
    return base;
  };
  pp$5.parseExprAtom = function(refDestructuringErrors, forInit, forNew) {
    if (this.type === types$1.slash) {
      this.readRegexp();
    }
    var node2, canBeArrow = this.potentialArrowAt === this.start;
    switch (this.type) {
      case types$1._super:
        if (!this.allowSuper) {
          this.raise(this.start, "'super' keyword outside a method");
        }
        node2 = this.startNode();
        this.next();
        if (this.type === types$1.parenL && !this.allowDirectSuper) {
          this.raise(node2.start, "super() call outside constructor of a subclass");
        }
        if (this.type !== types$1.dot && this.type !== types$1.bracketL && this.type !== types$1.parenL) {
          this.unexpected();
        }
        return this.finishNode(node2, "Super");
      case types$1._this:
        node2 = this.startNode();
        this.next();
        return this.finishNode(node2, "ThisExpression");
      case types$1.name:
        var startPos = this.start, startLoc = this.startLoc, containsEsc = this.containsEsc;
        var id = this.parseIdent(false);
        if (this.options.ecmaVersion >= 8 && !containsEsc && id.name === "async" && !this.canInsertSemicolon() && this.eat(types$1._function)) {
          this.overrideContext(types.f_expr);
          return this.parseFunction(this.startNodeAt(startPos, startLoc), 0, false, true, forInit);
        }
        if (canBeArrow && !this.canInsertSemicolon()) {
          if (this.eat(types$1.arrow)) {
            return this.parseArrowExpression(this.startNodeAt(startPos, startLoc), [id], false, forInit);
          }
          if (this.options.ecmaVersion >= 8 && id.name === "async" && this.type === types$1.name && !containsEsc && (!this.potentialArrowInForAwait || this.value !== "of" || this.containsEsc)) {
            id = this.parseIdent(false);
            if (this.canInsertSemicolon() || !this.eat(types$1.arrow)) {
              this.unexpected();
            }
            return this.parseArrowExpression(this.startNodeAt(startPos, startLoc), [id], true, forInit);
          }
        }
        return id;
      case types$1.regexp:
        var value = this.value;
        node2 = this.parseLiteral(value.value);
        node2.regex = { pattern: value.pattern, flags: value.flags };
        return node2;
      case types$1.num:
      case types$1.string:
        return this.parseLiteral(this.value);
      case types$1._null:
      case types$1._true:
      case types$1._false:
        node2 = this.startNode();
        node2.value = this.type === types$1._null ? null : this.type === types$1._true;
        node2.raw = this.type.keyword;
        this.next();
        return this.finishNode(node2, "Literal");
      case types$1.parenL:
        var start = this.start, expr = this.parseParenAndDistinguishExpression(canBeArrow, forInit);
        if (refDestructuringErrors) {
          if (refDestructuringErrors.parenthesizedAssign < 0 && !this.isSimpleAssignTarget(expr)) {
            refDestructuringErrors.parenthesizedAssign = start;
          }
          if (refDestructuringErrors.parenthesizedBind < 0) {
            refDestructuringErrors.parenthesizedBind = start;
          }
        }
        return expr;
      case types$1.bracketL:
        node2 = this.startNode();
        this.next();
        node2.elements = this.parseExprList(types$1.bracketR, true, true, refDestructuringErrors);
        return this.finishNode(node2, "ArrayExpression");
      case types$1.braceL:
        this.overrideContext(types.b_expr);
        return this.parseObj(false, refDestructuringErrors);
      case types$1._function:
        node2 = this.startNode();
        this.next();
        return this.parseFunction(node2, 0);
      case types$1._class:
        return this.parseClass(this.startNode(), false);
      case types$1._new:
        return this.parseNew();
      case types$1.backQuote:
        return this.parseTemplate();
      case types$1._import:
        if (this.options.ecmaVersion >= 11) {
          return this.parseExprImport(forNew);
        } else {
          return this.unexpected();
        }
      default:
        return this.parseExprAtomDefault();
    }
  };
  pp$5.parseExprAtomDefault = function() {
    this.unexpected();
  };
  pp$5.parseExprImport = function(forNew) {
    var node2 = this.startNode();
    if (this.containsEsc) {
      this.raiseRecoverable(this.start, "Escape sequence in keyword import");
    }
    this.next();
    if (this.type === types$1.parenL && !forNew) {
      return this.parseDynamicImport(node2);
    } else if (this.type === types$1.dot) {
      var meta = this.startNodeAt(node2.start, node2.loc && node2.loc.start);
      meta.name = "import";
      node2.meta = this.finishNode(meta, "Identifier");
      return this.parseImportMeta(node2);
    } else {
      this.unexpected();
    }
  };
  pp$5.parseDynamicImport = function(node2) {
    this.next();
    node2.source = this.parseMaybeAssign();
    if (this.options.ecmaVersion >= 16) {
      if (!this.eat(types$1.parenR)) {
        this.expect(types$1.comma);
        if (!this.afterTrailingComma(types$1.parenR)) {
          node2.options = this.parseMaybeAssign();
          if (!this.eat(types$1.parenR)) {
            this.expect(types$1.comma);
            if (!this.afterTrailingComma(types$1.parenR)) {
              this.unexpected();
            }
          }
        } else {
          node2.options = null;
        }
      } else {
        node2.options = null;
      }
    } else {
      if (!this.eat(types$1.parenR)) {
        var errorPos = this.start;
        if (this.eat(types$1.comma) && this.eat(types$1.parenR)) {
          this.raiseRecoverable(errorPos, "Trailing comma is not allowed in import()");
        } else {
          this.unexpected(errorPos);
        }
      }
    }
    return this.finishNode(node2, "ImportExpression");
  };
  pp$5.parseImportMeta = function(node2) {
    this.next();
    var containsEsc = this.containsEsc;
    node2.property = this.parseIdent(true);
    if (node2.property.name !== "meta") {
      this.raiseRecoverable(node2.property.start, "The only valid meta property for import is 'import.meta'");
    }
    if (containsEsc) {
      this.raiseRecoverable(node2.start, "'import.meta' must not contain escaped characters");
    }
    if (this.options.sourceType !== "module" && !this.options.allowImportExportEverywhere) {
      this.raiseRecoverable(node2.start, "Cannot use 'import.meta' outside a module");
    }
    return this.finishNode(node2, "MetaProperty");
  };
  pp$5.parseLiteral = function(value) {
    var node2 = this.startNode();
    node2.value = value;
    node2.raw = this.input.slice(this.start, this.end);
    if (node2.raw.charCodeAt(node2.raw.length - 1) === 110) {
      node2.bigint = node2.value != null ? node2.value.toString() : node2.raw.slice(0, -1).replace(/_/g, "");
    }
    this.next();
    return this.finishNode(node2, "Literal");
  };
  pp$5.parseParenExpression = function() {
    this.expect(types$1.parenL);
    var val = this.parseExpression();
    this.expect(types$1.parenR);
    return val;
  };
  pp$5.shouldParseArrow = function(exprList) {
    return !this.canInsertSemicolon();
  };
  pp$5.parseParenAndDistinguishExpression = function(canBeArrow, forInit) {
    var startPos = this.start, startLoc = this.startLoc, val, allowTrailingComma = this.options.ecmaVersion >= 8;
    if (this.options.ecmaVersion >= 6) {
      this.next();
      var innerStartPos = this.start, innerStartLoc = this.startLoc;
      var exprList = [], first = true, lastIsComma = false;
      var refDestructuringErrors = new DestructuringErrors(), oldYieldPos = this.yieldPos, oldAwaitPos = this.awaitPos, spreadStart;
      this.yieldPos = 0;
      this.awaitPos = 0;
      while (this.type !== types$1.parenR) {
        first ? first = false : this.expect(types$1.comma);
        if (allowTrailingComma && this.afterTrailingComma(types$1.parenR, true)) {
          lastIsComma = true;
          break;
        } else if (this.type === types$1.ellipsis) {
          spreadStart = this.start;
          exprList.push(this.parseParenItem(this.parseRestBinding()));
          if (this.type === types$1.comma) {
            this.raiseRecoverable(
              this.start,
              "Comma is not permitted after the rest element"
            );
          }
          break;
        } else {
          exprList.push(this.parseMaybeAssign(false, refDestructuringErrors, this.parseParenItem));
        }
      }
      var innerEndPos = this.lastTokEnd, innerEndLoc = this.lastTokEndLoc;
      this.expect(types$1.parenR);
      if (canBeArrow && this.shouldParseArrow(exprList) && this.eat(types$1.arrow)) {
        this.checkPatternErrors(refDestructuringErrors, false);
        this.checkYieldAwaitInDefaultParams();
        this.yieldPos = oldYieldPos;
        this.awaitPos = oldAwaitPos;
        return this.parseParenArrowList(startPos, startLoc, exprList, forInit);
      }
      if (!exprList.length || lastIsComma) {
        this.unexpected(this.lastTokStart);
      }
      if (spreadStart) {
        this.unexpected(spreadStart);
      }
      this.checkExpressionErrors(refDestructuringErrors, true);
      this.yieldPos = oldYieldPos || this.yieldPos;
      this.awaitPos = oldAwaitPos || this.awaitPos;
      if (exprList.length > 1) {
        val = this.startNodeAt(innerStartPos, innerStartLoc);
        val.expressions = exprList;
        this.finishNodeAt(val, "SequenceExpression", innerEndPos, innerEndLoc);
      } else {
        val = exprList[0];
      }
    } else {
      val = this.parseParenExpression();
    }
    if (this.options.preserveParens) {
      var par = this.startNodeAt(startPos, startLoc);
      par.expression = val;
      return this.finishNode(par, "ParenthesizedExpression");
    } else {
      return val;
    }
  };
  pp$5.parseParenItem = function(item) {
    return item;
  };
  pp$5.parseParenArrowList = function(startPos, startLoc, exprList, forInit) {
    return this.parseArrowExpression(this.startNodeAt(startPos, startLoc), exprList, false, forInit);
  };
  var empty = [];
  pp$5.parseNew = function() {
    if (this.containsEsc) {
      this.raiseRecoverable(this.start, "Escape sequence in keyword new");
    }
    var node2 = this.startNode();
    this.next();
    if (this.options.ecmaVersion >= 6 && this.type === types$1.dot) {
      var meta = this.startNodeAt(node2.start, node2.loc && node2.loc.start);
      meta.name = "new";
      node2.meta = this.finishNode(meta, "Identifier");
      this.next();
      var containsEsc = this.containsEsc;
      node2.property = this.parseIdent(true);
      if (node2.property.name !== "target") {
        this.raiseRecoverable(node2.property.start, "The only valid meta property for new is 'new.target'");
      }
      if (containsEsc) {
        this.raiseRecoverable(node2.start, "'new.target' must not contain escaped characters");
      }
      if (!this.allowNewDotTarget) {
        this.raiseRecoverable(node2.start, "'new.target' can only be used in functions and class static block");
      }
      return this.finishNode(node2, "MetaProperty");
    }
    var startPos = this.start, startLoc = this.startLoc;
    node2.callee = this.parseSubscripts(this.parseExprAtom(null, false, true), startPos, startLoc, true, false);
    if (this.eat(types$1.parenL)) {
      node2.arguments = this.parseExprList(types$1.parenR, this.options.ecmaVersion >= 8, false);
    } else {
      node2.arguments = empty;
    }
    return this.finishNode(node2, "NewExpression");
  };
  pp$5.parseTemplateElement = function(ref2) {
    var isTagged = ref2.isTagged;
    var elem = this.startNode();
    if (this.type === types$1.invalidTemplate) {
      if (!isTagged) {
        this.raiseRecoverable(this.start, "Bad escape sequence in untagged template literal");
      }
      elem.value = {
        raw: this.value.replace(/\r\n?/g, "\n"),
        cooked: null
      };
    } else {
      elem.value = {
        raw: this.input.slice(this.start, this.end).replace(/\r\n?/g, "\n"),
        cooked: this.value
      };
    }
    this.next();
    elem.tail = this.type === types$1.backQuote;
    return this.finishNode(elem, "TemplateElement");
  };
  pp$5.parseTemplate = function(ref2) {
    if (ref2 === void 0) ref2 = {};
    var isTagged = ref2.isTagged;
    if (isTagged === void 0) isTagged = false;
    var node2 = this.startNode();
    this.next();
    node2.expressions = [];
    var curElt = this.parseTemplateElement({ isTagged });
    node2.quasis = [curElt];
    while (!curElt.tail) {
      if (this.type === types$1.eof) {
        this.raise(this.pos, "Unterminated template literal");
      }
      this.expect(types$1.dollarBraceL);
      node2.expressions.push(this.parseExpression());
      this.expect(types$1.braceR);
      node2.quasis.push(curElt = this.parseTemplateElement({ isTagged }));
    }
    this.next();
    return this.finishNode(node2, "TemplateLiteral");
  };
  pp$5.isAsyncProp = function(prop) {
    return !prop.computed && prop.key.type === "Identifier" && prop.key.name === "async" && (this.type === types$1.name || this.type === types$1.num || this.type === types$1.string || this.type === types$1.bracketL || this.type.keyword || this.options.ecmaVersion >= 9 && this.type === types$1.star) && !lineBreak.test(this.input.slice(this.lastTokEnd, this.start));
  };
  pp$5.parseObj = function(isPattern, refDestructuringErrors) {
    var node2 = this.startNode(), first = true, propHash = {};
    node2.properties = [];
    this.next();
    while (!this.eat(types$1.braceR)) {
      if (!first) {
        this.expect(types$1.comma);
        if (this.options.ecmaVersion >= 5 && this.afterTrailingComma(types$1.braceR)) {
          break;
        }
      } else {
        first = false;
      }
      var prop = this.parseProperty(isPattern, refDestructuringErrors);
      if (!isPattern) {
        this.checkPropClash(prop, propHash, refDestructuringErrors);
      }
      node2.properties.push(prop);
    }
    return this.finishNode(node2, isPattern ? "ObjectPattern" : "ObjectExpression");
  };
  pp$5.parseProperty = function(isPattern, refDestructuringErrors) {
    var prop = this.startNode(), isGenerator, isAsync, startPos, startLoc;
    if (this.options.ecmaVersion >= 9 && this.eat(types$1.ellipsis)) {
      if (isPattern) {
        prop.argument = this.parseIdent(false);
        if (this.type === types$1.comma) {
          this.raiseRecoverable(this.start, "Comma is not permitted after the rest element");
        }
        return this.finishNode(prop, "RestElement");
      }
      prop.argument = this.parseMaybeAssign(false, refDestructuringErrors);
      if (this.type === types$1.comma && refDestructuringErrors && refDestructuringErrors.trailingComma < 0) {
        refDestructuringErrors.trailingComma = this.start;
      }
      return this.finishNode(prop, "SpreadElement");
    }
    if (this.options.ecmaVersion >= 6) {
      prop.method = false;
      prop.shorthand = false;
      if (isPattern || refDestructuringErrors) {
        startPos = this.start;
        startLoc = this.startLoc;
      }
      if (!isPattern) {
        isGenerator = this.eat(types$1.star);
      }
    }
    var containsEsc = this.containsEsc;
    this.parsePropertyName(prop);
    if (!isPattern && !containsEsc && this.options.ecmaVersion >= 8 && !isGenerator && this.isAsyncProp(prop)) {
      isAsync = true;
      isGenerator = this.options.ecmaVersion >= 9 && this.eat(types$1.star);
      this.parsePropertyName(prop);
    } else {
      isAsync = false;
    }
    this.parsePropertyValue(prop, isPattern, isGenerator, isAsync, startPos, startLoc, refDestructuringErrors, containsEsc);
    return this.finishNode(prop, "Property");
  };
  pp$5.parseGetterSetter = function(prop) {
    var kind = prop.key.name;
    this.parsePropertyName(prop);
    prop.value = this.parseMethod(false);
    prop.kind = kind;
    var paramCount = prop.kind === "get" ? 0 : 1;
    if (prop.value.params.length !== paramCount) {
      var start = prop.value.start;
      if (prop.kind === "get") {
        this.raiseRecoverable(start, "getter should have no params");
      } else {
        this.raiseRecoverable(start, "setter should have exactly one param");
      }
    } else {
      if (prop.kind === "set" && prop.value.params[0].type === "RestElement") {
        this.raiseRecoverable(prop.value.params[0].start, "Setter cannot use rest params");
      }
    }
  };
  pp$5.parsePropertyValue = function(prop, isPattern, isGenerator, isAsync, startPos, startLoc, refDestructuringErrors, containsEsc) {
    if ((isGenerator || isAsync) && this.type === types$1.colon) {
      this.unexpected();
    }
    if (this.eat(types$1.colon)) {
      prop.value = isPattern ? this.parseMaybeDefault(this.start, this.startLoc) : this.parseMaybeAssign(false, refDestructuringErrors);
      prop.kind = "init";
    } else if (this.options.ecmaVersion >= 6 && this.type === types$1.parenL) {
      if (isPattern) {
        this.unexpected();
      }
      prop.method = true;
      prop.value = this.parseMethod(isGenerator, isAsync);
      prop.kind = "init";
    } else if (!isPattern && !containsEsc && this.options.ecmaVersion >= 5 && !prop.computed && prop.key.type === "Identifier" && (prop.key.name === "get" || prop.key.name === "set") && (this.type !== types$1.comma && this.type !== types$1.braceR && this.type !== types$1.eq)) {
      if (isGenerator || isAsync) {
        this.unexpected();
      }
      this.parseGetterSetter(prop);
    } else if (this.options.ecmaVersion >= 6 && !prop.computed && prop.key.type === "Identifier") {
      if (isGenerator || isAsync) {
        this.unexpected();
      }
      this.checkUnreserved(prop.key);
      if (prop.key.name === "await" && !this.awaitIdentPos) {
        this.awaitIdentPos = startPos;
      }
      if (isPattern) {
        prop.value = this.parseMaybeDefault(startPos, startLoc, this.copyNode(prop.key));
      } else if (this.type === types$1.eq && refDestructuringErrors) {
        if (refDestructuringErrors.shorthandAssign < 0) {
          refDestructuringErrors.shorthandAssign = this.start;
        }
        prop.value = this.parseMaybeDefault(startPos, startLoc, this.copyNode(prop.key));
      } else {
        prop.value = this.copyNode(prop.key);
      }
      prop.kind = "init";
      prop.shorthand = true;
    } else {
      this.unexpected();
    }
  };
  pp$5.parsePropertyName = function(prop) {
    if (this.options.ecmaVersion >= 6) {
      if (this.eat(types$1.bracketL)) {
        prop.computed = true;
        prop.key = this.parseMaybeAssign();
        this.expect(types$1.bracketR);
        return prop.key;
      } else {
        prop.computed = false;
      }
    }
    return prop.key = this.type === types$1.num || this.type === types$1.string ? this.parseExprAtom() : this.parseIdent(this.options.allowReserved !== "never");
  };
  pp$5.initFunction = function(node2) {
    node2.id = null;
    if (this.options.ecmaVersion >= 6) {
      node2.generator = node2.expression = false;
    }
    if (this.options.ecmaVersion >= 8) {
      node2.async = false;
    }
  };
  pp$5.parseMethod = function(isGenerator, isAsync, allowDirectSuper) {
    var node2 = this.startNode(), oldYieldPos = this.yieldPos, oldAwaitPos = this.awaitPos, oldAwaitIdentPos = this.awaitIdentPos;
    this.initFunction(node2);
    if (this.options.ecmaVersion >= 6) {
      node2.generator = isGenerator;
    }
    if (this.options.ecmaVersion >= 8) {
      node2.async = !!isAsync;
    }
    this.yieldPos = 0;
    this.awaitPos = 0;
    this.awaitIdentPos = 0;
    this.enterScope(functionFlags(isAsync, node2.generator) | SCOPE_SUPER | (allowDirectSuper ? SCOPE_DIRECT_SUPER : 0));
    this.expect(types$1.parenL);
    node2.params = this.parseBindingList(types$1.parenR, false, this.options.ecmaVersion >= 8);
    this.checkYieldAwaitInDefaultParams();
    this.parseFunctionBody(node2, false, true, false);
    this.yieldPos = oldYieldPos;
    this.awaitPos = oldAwaitPos;
    this.awaitIdentPos = oldAwaitIdentPos;
    return this.finishNode(node2, "FunctionExpression");
  };
  pp$5.parseArrowExpression = function(node2, params, isAsync, forInit) {
    var oldYieldPos = this.yieldPos, oldAwaitPos = this.awaitPos, oldAwaitIdentPos = this.awaitIdentPos;
    this.enterScope(functionFlags(isAsync, false) | SCOPE_ARROW);
    this.initFunction(node2);
    if (this.options.ecmaVersion >= 8) {
      node2.async = !!isAsync;
    }
    this.yieldPos = 0;
    this.awaitPos = 0;
    this.awaitIdentPos = 0;
    node2.params = this.toAssignableList(params, true);
    this.parseFunctionBody(node2, true, false, forInit);
    this.yieldPos = oldYieldPos;
    this.awaitPos = oldAwaitPos;
    this.awaitIdentPos = oldAwaitIdentPos;
    return this.finishNode(node2, "ArrowFunctionExpression");
  };
  pp$5.parseFunctionBody = function(node2, isArrowFunction, isMethod, forInit) {
    var isExpression = isArrowFunction && this.type !== types$1.braceL;
    var oldStrict = this.strict, useStrict = false;
    if (isExpression) {
      node2.body = this.parseMaybeAssign(forInit);
      node2.expression = true;
      this.checkParams(node2, false);
    } else {
      var nonSimple = this.options.ecmaVersion >= 7 && !this.isSimpleParamList(node2.params);
      if (!oldStrict || nonSimple) {
        useStrict = this.strictDirective(this.end);
        if (useStrict && nonSimple) {
          this.raiseRecoverable(node2.start, "Illegal 'use strict' directive in function with non-simple parameter list");
        }
      }
      var oldLabels = this.labels;
      this.labels = [];
      if (useStrict) {
        this.strict = true;
      }
      this.checkParams(node2, !oldStrict && !useStrict && !isArrowFunction && !isMethod && this.isSimpleParamList(node2.params));
      if (this.strict && node2.id) {
        this.checkLValSimple(node2.id, BIND_OUTSIDE);
      }
      node2.body = this.parseBlock(false, void 0, useStrict && !oldStrict);
      node2.expression = false;
      this.adaptDirectivePrologue(node2.body.body);
      this.labels = oldLabels;
    }
    this.exitScope();
  };
  pp$5.isSimpleParamList = function(params) {
    for (var i2 = 0, list2 = params; i2 < list2.length; i2 += 1) {
      var param = list2[i2];
      if (param.type !== "Identifier") {
        return false;
      }
    }
    return true;
  };
  pp$5.checkParams = function(node2, allowDuplicates) {
    var nameHash = /* @__PURE__ */ Object.create(null);
    for (var i2 = 0, list2 = node2.params; i2 < list2.length; i2 += 1) {
      var param = list2[i2];
      this.checkLValInnerPattern(param, BIND_VAR, allowDuplicates ? null : nameHash);
    }
  };
  pp$5.parseExprList = function(close, allowTrailingComma, allowEmpty, refDestructuringErrors) {
    var elts = [], first = true;
    while (!this.eat(close)) {
      if (!first) {
        this.expect(types$1.comma);
        if (allowTrailingComma && this.afterTrailingComma(close)) {
          break;
        }
      } else {
        first = false;
      }
      var elt = void 0;
      if (allowEmpty && this.type === types$1.comma) {
        elt = null;
      } else if (this.type === types$1.ellipsis) {
        elt = this.parseSpread(refDestructuringErrors);
        if (refDestructuringErrors && this.type === types$1.comma && refDestructuringErrors.trailingComma < 0) {
          refDestructuringErrors.trailingComma = this.start;
        }
      } else {
        elt = this.parseMaybeAssign(false, refDestructuringErrors);
      }
      elts.push(elt);
    }
    return elts;
  };
  pp$5.checkUnreserved = function(ref2) {
    var start = ref2.start;
    var end = ref2.end;
    var name3 = ref2.name;
    if (this.inGenerator && name3 === "yield") {
      this.raiseRecoverable(start, "Cannot use 'yield' as identifier inside a generator");
    }
    if (this.inAsync && name3 === "await") {
      this.raiseRecoverable(start, "Cannot use 'await' as identifier inside an async function");
    }
    if (!(this.currentThisScope().flags & SCOPE_VAR) && name3 === "arguments") {
      this.raiseRecoverable(start, "Cannot use 'arguments' in class field initializer");
    }
    if (this.inClassStaticBlock && (name3 === "arguments" || name3 === "await")) {
      this.raise(start, "Cannot use " + name3 + " in class static initialization block");
    }
    if (this.keywords.test(name3)) {
      this.raise(start, "Unexpected keyword '" + name3 + "'");
    }
    if (this.options.ecmaVersion < 6 && this.input.slice(start, end).indexOf("\\") !== -1) {
      return;
    }
    var re = this.strict ? this.reservedWordsStrict : this.reservedWords;
    if (re.test(name3)) {
      if (!this.inAsync && name3 === "await") {
        this.raiseRecoverable(start, "Cannot use keyword 'await' outside an async function");
      }
      this.raiseRecoverable(start, "The keyword '" + name3 + "' is reserved");
    }
  };
  pp$5.parseIdent = function(liberal) {
    var node2 = this.parseIdentNode();
    this.next(!!liberal);
    this.finishNode(node2, "Identifier");
    if (!liberal) {
      this.checkUnreserved(node2);
      if (node2.name === "await" && !this.awaitIdentPos) {
        this.awaitIdentPos = node2.start;
      }
    }
    return node2;
  };
  pp$5.parseIdentNode = function() {
    var node2 = this.startNode();
    if (this.type === types$1.name) {
      node2.name = this.value;
    } else if (this.type.keyword) {
      node2.name = this.type.keyword;
      if ((node2.name === "class" || node2.name === "function") && (this.lastTokEnd !== this.lastTokStart + 1 || this.input.charCodeAt(this.lastTokStart) !== 46)) {
        this.context.pop();
      }
      this.type = types$1.name;
    } else {
      this.unexpected();
    }
    return node2;
  };
  pp$5.parsePrivateIdent = function() {
    var node2 = this.startNode();
    if (this.type === types$1.privateId) {
      node2.name = this.value;
    } else {
      this.unexpected();
    }
    this.next();
    this.finishNode(node2, "PrivateIdentifier");
    if (this.options.checkPrivateFields) {
      if (this.privateNameStack.length === 0) {
        this.raise(node2.start, "Private field '#" + node2.name + "' must be declared in an enclosing class");
      } else {
        this.privateNameStack[this.privateNameStack.length - 1].used.push(node2);
      }
    }
    return node2;
  };
  pp$5.parseYield = function(forInit) {
    if (!this.yieldPos) {
      this.yieldPos = this.start;
    }
    var node2 = this.startNode();
    this.next();
    if (this.type === types$1.semi || this.canInsertSemicolon() || this.type !== types$1.star && !this.type.startsExpr) {
      node2.delegate = false;
      node2.argument = null;
    } else {
      node2.delegate = this.eat(types$1.star);
      node2.argument = this.parseMaybeAssign(forInit);
    }
    return this.finishNode(node2, "YieldExpression");
  };
  pp$5.parseAwait = function(forInit) {
    if (!this.awaitPos) {
      this.awaitPos = this.start;
    }
    var node2 = this.startNode();
    this.next();
    node2.argument = this.parseMaybeUnary(null, true, false, forInit);
    return this.finishNode(node2, "AwaitExpression");
  };
  var pp$4 = Parser.prototype;
  pp$4.raise = function(pos, message) {
    var loc = getLineInfo(this.input, pos);
    message += " (" + loc.line + ":" + loc.column + ")";
    if (this.sourceFile) {
      message += " in " + this.sourceFile;
    }
    var err = new SyntaxError(message);
    err.pos = pos;
    err.loc = loc;
    err.raisedAt = this.pos;
    throw err;
  };
  pp$4.raiseRecoverable = pp$4.raise;
  pp$4.curPosition = function() {
    if (this.options.locations) {
      return new Position(this.curLine, this.pos - this.lineStart);
    }
  };
  var pp$3 = Parser.prototype;
  var Scope = function Scope2(flags) {
    this.flags = flags;
    this.var = [];
    this.lexical = [];
    this.functions = [];
  };
  pp$3.enterScope = function(flags) {
    this.scopeStack.push(new Scope(flags));
  };
  pp$3.exitScope = function() {
    this.scopeStack.pop();
  };
  pp$3.treatFunctionsAsVarInScope = function(scope) {
    return scope.flags & SCOPE_FUNCTION || !this.inModule && scope.flags & SCOPE_TOP;
  };
  pp$3.declareName = function(name3, bindingType, pos) {
    var redeclared = false;
    if (bindingType === BIND_LEXICAL) {
      var scope = this.currentScope();
      redeclared = scope.lexical.indexOf(name3) > -1 || scope.functions.indexOf(name3) > -1 || scope.var.indexOf(name3) > -1;
      scope.lexical.push(name3);
      if (this.inModule && scope.flags & SCOPE_TOP) {
        delete this.undefinedExports[name3];
      }
    } else if (bindingType === BIND_SIMPLE_CATCH) {
      var scope$1 = this.currentScope();
      scope$1.lexical.push(name3);
    } else if (bindingType === BIND_FUNCTION) {
      var scope$2 = this.currentScope();
      if (this.treatFunctionsAsVar) {
        redeclared = scope$2.lexical.indexOf(name3) > -1;
      } else {
        redeclared = scope$2.lexical.indexOf(name3) > -1 || scope$2.var.indexOf(name3) > -1;
      }
      scope$2.functions.push(name3);
    } else {
      for (var i2 = this.scopeStack.length - 1; i2 >= 0; --i2) {
        var scope$3 = this.scopeStack[i2];
        if (scope$3.lexical.indexOf(name3) > -1 && !(scope$3.flags & SCOPE_SIMPLE_CATCH && scope$3.lexical[0] === name3) || !this.treatFunctionsAsVarInScope(scope$3) && scope$3.functions.indexOf(name3) > -1) {
          redeclared = true;
          break;
        }
        scope$3.var.push(name3);
        if (this.inModule && scope$3.flags & SCOPE_TOP) {
          delete this.undefinedExports[name3];
        }
        if (scope$3.flags & SCOPE_VAR) {
          break;
        }
      }
    }
    if (redeclared) {
      this.raiseRecoverable(pos, "Identifier '" + name3 + "' has already been declared");
    }
  };
  pp$3.checkLocalExport = function(id) {
    if (this.scopeStack[0].lexical.indexOf(id.name) === -1 && this.scopeStack[0].var.indexOf(id.name) === -1) {
      this.undefinedExports[id.name] = id;
    }
  };
  pp$3.currentScope = function() {
    return this.scopeStack[this.scopeStack.length - 1];
  };
  pp$3.currentVarScope = function() {
    for (var i2 = this.scopeStack.length - 1; ; i2--) {
      var scope = this.scopeStack[i2];
      if (scope.flags & (SCOPE_VAR | SCOPE_CLASS_FIELD_INIT | SCOPE_CLASS_STATIC_BLOCK)) {
        return scope;
      }
    }
  };
  pp$3.currentThisScope = function() {
    for (var i2 = this.scopeStack.length - 1; ; i2--) {
      var scope = this.scopeStack[i2];
      if (scope.flags & (SCOPE_VAR | SCOPE_CLASS_FIELD_INIT | SCOPE_CLASS_STATIC_BLOCK) && !(scope.flags & SCOPE_ARROW)) {
        return scope;
      }
    }
  };
  var Node = function Node2(parser, pos, loc) {
    this.type = "";
    this.start = pos;
    this.end = 0;
    if (parser.options.locations) {
      this.loc = new SourceLocation(parser, loc);
    }
    if (parser.options.directSourceFile) {
      this.sourceFile = parser.options.directSourceFile;
    }
    if (parser.options.ranges) {
      this.range = [pos, 0];
    }
  };
  var pp$2 = Parser.prototype;
  pp$2.startNode = function() {
    return new Node(this, this.start, this.startLoc);
  };
  pp$2.startNodeAt = function(pos, loc) {
    return new Node(this, pos, loc);
  };
  function finishNodeAt(node2, type, pos, loc) {
    node2.type = type;
    node2.end = pos;
    if (this.options.locations) {
      node2.loc.end = loc;
    }
    if (this.options.ranges) {
      node2.range[1] = pos;
    }
    return node2;
  }
  pp$2.finishNode = function(node2, type) {
    return finishNodeAt.call(this, node2, type, this.lastTokEnd, this.lastTokEndLoc);
  };
  pp$2.finishNodeAt = function(node2, type, pos, loc) {
    return finishNodeAt.call(this, node2, type, pos, loc);
  };
  pp$2.copyNode = function(node2) {
    var newNode = new Node(this, node2.start, this.startLoc);
    for (var prop in node2) {
      newNode[prop] = node2[prop];
    }
    return newNode;
  };
  var scriptValuesAddedInUnicode = "Gara Garay Gukh Gurung_Khema Hrkt Katakana_Or_Hiragana Kawi Kirat_Rai Krai Nag_Mundari Nagm Ol_Onal Onao Sunu Sunuwar Todhri Todr Tulu_Tigalari Tutg Unknown Zzzz";
  var ecma9BinaryProperties = "ASCII ASCII_Hex_Digit AHex Alphabetic Alpha Any Assigned Bidi_Control Bidi_C Bidi_Mirrored Bidi_M Case_Ignorable CI Cased Changes_When_Casefolded CWCF Changes_When_Casemapped CWCM Changes_When_Lowercased CWL Changes_When_NFKC_Casefolded CWKCF Changes_When_Titlecased CWT Changes_When_Uppercased CWU Dash Default_Ignorable_Code_Point DI Deprecated Dep Diacritic Dia Emoji Emoji_Component Emoji_Modifier Emoji_Modifier_Base Emoji_Presentation Extender Ext Grapheme_Base Gr_Base Grapheme_Extend Gr_Ext Hex_Digit Hex IDS_Binary_Operator IDSB IDS_Trinary_Operator IDST ID_Continue IDC ID_Start IDS Ideographic Ideo Join_Control Join_C Logical_Order_Exception LOE Lowercase Lower Math Noncharacter_Code_Point NChar Pattern_Syntax Pat_Syn Pattern_White_Space Pat_WS Quotation_Mark QMark Radical Regional_Indicator RI Sentence_Terminal STerm Soft_Dotted SD Terminal_Punctuation Term Unified_Ideograph UIdeo Uppercase Upper Variation_Selector VS White_Space space XID_Continue XIDC XID_Start XIDS";
  var ecma10BinaryProperties = ecma9BinaryProperties + " Extended_Pictographic";
  var ecma11BinaryProperties = ecma10BinaryProperties;
  var ecma12BinaryProperties = ecma11BinaryProperties + " EBase EComp EMod EPres ExtPict";
  var ecma13BinaryProperties = ecma12BinaryProperties;
  var ecma14BinaryProperties = ecma13BinaryProperties;
  var unicodeBinaryProperties = {
    9: ecma9BinaryProperties,
    10: ecma10BinaryProperties,
    11: ecma11BinaryProperties,
    12: ecma12BinaryProperties,
    13: ecma13BinaryProperties,
    14: ecma14BinaryProperties
  };
  var ecma14BinaryPropertiesOfStrings = "Basic_Emoji Emoji_Keycap_Sequence RGI_Emoji_Modifier_Sequence RGI_Emoji_Flag_Sequence RGI_Emoji_Tag_Sequence RGI_Emoji_ZWJ_Sequence RGI_Emoji";
  var unicodeBinaryPropertiesOfStrings = {
    9: "",
    10: "",
    11: "",
    12: "",
    13: "",
    14: ecma14BinaryPropertiesOfStrings
  };
  var unicodeGeneralCategoryValues = "Cased_Letter LC Close_Punctuation Pe Connector_Punctuation Pc Control Cc cntrl Currency_Symbol Sc Dash_Punctuation Pd Decimal_Number Nd digit Enclosing_Mark Me Final_Punctuation Pf Format Cf Initial_Punctuation Pi Letter L Letter_Number Nl Line_Separator Zl Lowercase_Letter Ll Mark M Combining_Mark Math_Symbol Sm Modifier_Letter Lm Modifier_Symbol Sk Nonspacing_Mark Mn Number N Open_Punctuation Ps Other C Other_Letter Lo Other_Number No Other_Punctuation Po Other_Symbol So Paragraph_Separator Zp Private_Use Co Punctuation P punct Separator Z Space_Separator Zs Spacing_Mark Mc Surrogate Cs Symbol S Titlecase_Letter Lt Unassigned Cn Uppercase_Letter Lu";
  var ecma9ScriptValues = "Adlam Adlm Ahom Anatolian_Hieroglyphs Hluw Arabic Arab Armenian Armn Avestan Avst Balinese Bali Bamum Bamu Bassa_Vah Bass Batak Batk Bengali Beng Bhaiksuki Bhks Bopomofo Bopo Brahmi Brah Braille Brai Buginese Bugi Buhid Buhd Canadian_Aboriginal Cans Carian Cari Caucasian_Albanian Aghb Chakma Cakm Cham Cham Cherokee Cher Common Zyyy Coptic Copt Qaac Cuneiform Xsux Cypriot Cprt Cyrillic Cyrl Deseret Dsrt Devanagari Deva Duployan Dupl Egyptian_Hieroglyphs Egyp Elbasan Elba Ethiopic Ethi Georgian Geor Glagolitic Glag Gothic Goth Grantha Gran Greek Grek Gujarati Gujr Gurmukhi Guru Han Hani Hangul Hang Hanunoo Hano Hatran Hatr Hebrew Hebr Hiragana Hira Imperial_Aramaic Armi Inherited Zinh Qaai Inscriptional_Pahlavi Phli Inscriptional_Parthian Prti Javanese Java Kaithi Kthi Kannada Knda Katakana Kana Kayah_Li Kali Kharoshthi Khar Khmer Khmr Khojki Khoj Khudawadi Sind Lao Laoo Latin Latn Lepcha Lepc Limbu Limb Linear_A Lina Linear_B Linb Lisu Lisu Lycian Lyci Lydian Lydi Mahajani Mahj Malayalam Mlym Mandaic Mand Manichaean Mani Marchen Marc Masaram_Gondi Gonm Meetei_Mayek Mtei Mende_Kikakui Mend Meroitic_Cursive Merc Meroitic_Hieroglyphs Mero Miao Plrd Modi Mongolian Mong Mro Mroo Multani Mult Myanmar Mymr Nabataean Nbat New_Tai_Lue Talu Newa Newa Nko Nkoo Nushu Nshu Ogham Ogam Ol_Chiki Olck Old_Hungarian Hung Old_Italic Ital Old_North_Arabian Narb Old_Permic Perm Old_Persian Xpeo Old_South_Arabian Sarb Old_Turkic Orkh Oriya Orya Osage Osge Osmanya Osma Pahawh_Hmong Hmng Palmyrene Palm Pau_Cin_Hau Pauc Phags_Pa Phag Phoenician Phnx Psalter_Pahlavi Phlp Rejang Rjng Runic Runr Samaritan Samr Saurashtra Saur Sharada Shrd Shavian Shaw Siddham Sidd SignWriting Sgnw Sinhala Sinh Sora_Sompeng Sora Soyombo Soyo Sundanese Sund Syloti_Nagri Sylo Syriac Syrc Tagalog Tglg Tagbanwa Tagb Tai_Le Tale Tai_Tham Lana Tai_Viet Tavt Takri Takr Tamil Taml Tangut Tang Telugu Telu Thaana Thaa Thai Thai Tibetan Tibt Tifinagh Tfng Tirhuta Tirh Ugaritic Ugar Vai Vaii Warang_Citi Wara Yi Yiii Zanabazar_Square Zanb";
  var ecma10ScriptValues = ecma9ScriptValues + " Dogra Dogr Gunjala_Gondi Gong Hanifi_Rohingya Rohg Makasar Maka Medefaidrin Medf Old_Sogdian Sogo Sogdian Sogd";
  var ecma11ScriptValues = ecma10ScriptValues + " Elymaic Elym Nandinagari Nand Nyiakeng_Puachue_Hmong Hmnp Wancho Wcho";
  var ecma12ScriptValues = ecma11ScriptValues + " Chorasmian Chrs Diak Dives_Akuru Khitan_Small_Script Kits Yezi Yezidi";
  var ecma13ScriptValues = ecma12ScriptValues + " Cypro_Minoan Cpmn Old_Uyghur Ougr Tangsa Tnsa Toto Vithkuqi Vith";
  var ecma14ScriptValues = ecma13ScriptValues + " " + scriptValuesAddedInUnicode;
  var unicodeScriptValues = {
    9: ecma9ScriptValues,
    10: ecma10ScriptValues,
    11: ecma11ScriptValues,
    12: ecma12ScriptValues,
    13: ecma13ScriptValues,
    14: ecma14ScriptValues
  };
  var data = {};
  function buildUnicodeData(ecmaVersion2) {
    var d = data[ecmaVersion2] = {
      binary: wordsRegexp(unicodeBinaryProperties[ecmaVersion2] + " " + unicodeGeneralCategoryValues),
      binaryOfStrings: wordsRegexp(unicodeBinaryPropertiesOfStrings[ecmaVersion2]),
      nonBinary: {
        General_Category: wordsRegexp(unicodeGeneralCategoryValues),
        Script: wordsRegexp(unicodeScriptValues[ecmaVersion2])
      }
    };
    d.nonBinary.Script_Extensions = d.nonBinary.Script;
    d.nonBinary.gc = d.nonBinary.General_Category;
    d.nonBinary.sc = d.nonBinary.Script;
    d.nonBinary.scx = d.nonBinary.Script_Extensions;
  }
  for (i = 0, list = [9, 10, 11, 12, 13, 14]; i < list.length; i += 1) {
    ecmaVersion = list[i];
    buildUnicodeData(ecmaVersion);
  }
  var ecmaVersion;
  var i;
  var list;
  var pp$1 = Parser.prototype;
  var BranchID = function BranchID2(parent, base) {
    this.parent = parent;
    this.base = base || this;
  };
  BranchID.prototype.separatedFrom = function separatedFrom(alt) {
    for (var self = this; self; self = self.parent) {
      for (var other = alt; other; other = other.parent) {
        if (self.base === other.base && self !== other) {
          return true;
        }
      }
    }
    return false;
  };
  BranchID.prototype.sibling = function sibling() {
    return new BranchID(this.parent, this.base);
  };
  var RegExpValidationState = function RegExpValidationState2(parser) {
    this.parser = parser;
    this.validFlags = "gim" + (parser.options.ecmaVersion >= 6 ? "uy" : "") + (parser.options.ecmaVersion >= 9 ? "s" : "") + (parser.options.ecmaVersion >= 13 ? "d" : "") + (parser.options.ecmaVersion >= 15 ? "v" : "");
    this.unicodeProperties = data[parser.options.ecmaVersion >= 14 ? 14 : parser.options.ecmaVersion];
    this.source = "";
    this.flags = "";
    this.start = 0;
    this.switchU = false;
    this.switchV = false;
    this.switchN = false;
    this.pos = 0;
    this.lastIntValue = 0;
    this.lastStringValue = "";
    this.lastAssertionIsQuantifiable = false;
    this.numCapturingParens = 0;
    this.maxBackReference = 0;
    this.groupNames = /* @__PURE__ */ Object.create(null);
    this.backReferenceNames = [];
    this.branchID = null;
  };
  RegExpValidationState.prototype.reset = function reset(start, pattern, flags) {
    var unicodeSets = flags.indexOf("v") !== -1;
    var unicode = flags.indexOf("u") !== -1;
    this.start = start | 0;
    this.source = pattern + "";
    this.flags = flags;
    if (unicodeSets && this.parser.options.ecmaVersion >= 15) {
      this.switchU = true;
      this.switchV = true;
      this.switchN = true;
    } else {
      this.switchU = unicode && this.parser.options.ecmaVersion >= 6;
      this.switchV = false;
      this.switchN = unicode && this.parser.options.ecmaVersion >= 9;
    }
  };
  RegExpValidationState.prototype.raise = function raise(message) {
    this.parser.raiseRecoverable(this.start, "Invalid regular expression: /" + this.source + "/: " + message);
  };
  RegExpValidationState.prototype.at = function at(i2, forceU) {
    if (forceU === void 0) forceU = false;
    var s = this.source;
    var l = s.length;
    if (i2 >= l) {
      return -1;
    }
    var c = s.charCodeAt(i2);
    if (!(forceU || this.switchU) || c <= 55295 || c >= 57344 || i2 + 1 >= l) {
      return c;
    }
    var next = s.charCodeAt(i2 + 1);
    return next >= 56320 && next <= 57343 ? (c << 10) + next - 56613888 : c;
  };
  RegExpValidationState.prototype.nextIndex = function nextIndex(i2, forceU) {
    if (forceU === void 0) forceU = false;
    var s = this.source;
    var l = s.length;
    if (i2 >= l) {
      return l;
    }
    var c = s.charCodeAt(i2), next;
    if (!(forceU || this.switchU) || c <= 55295 || c >= 57344 || i2 + 1 >= l || (next = s.charCodeAt(i2 + 1)) < 56320 || next > 57343) {
      return i2 + 1;
    }
    return i2 + 2;
  };
  RegExpValidationState.prototype.current = function current(forceU) {
    if (forceU === void 0) forceU = false;
    return this.at(this.pos, forceU);
  };
  RegExpValidationState.prototype.lookahead = function lookahead(forceU) {
    if (forceU === void 0) forceU = false;
    return this.at(this.nextIndex(this.pos, forceU), forceU);
  };
  RegExpValidationState.prototype.advance = function advance(forceU) {
    if (forceU === void 0) forceU = false;
    this.pos = this.nextIndex(this.pos, forceU);
  };
  RegExpValidationState.prototype.eat = function eat(ch, forceU) {
    if (forceU === void 0) forceU = false;
    if (this.current(forceU) === ch) {
      this.advance(forceU);
      return true;
    }
    return false;
  };
  RegExpValidationState.prototype.eatChars = function eatChars(chs, forceU) {
    if (forceU === void 0) forceU = false;
    var pos = this.pos;
    for (var i2 = 0, list2 = chs; i2 < list2.length; i2 += 1) {
      var ch = list2[i2];
      var current2 = this.at(pos, forceU);
      if (current2 === -1 || current2 !== ch) {
        return false;
      }
      pos = this.nextIndex(pos, forceU);
    }
    this.pos = pos;
    return true;
  };
  pp$1.validateRegExpFlags = function(state) {
    var validFlags = state.validFlags;
    var flags = state.flags;
    var u = false;
    var v = false;
    for (var i2 = 0; i2 < flags.length; i2++) {
      var flag = flags.charAt(i2);
      if (validFlags.indexOf(flag) === -1) {
        this.raise(state.start, "Invalid regular expression flag");
      }
      if (flags.indexOf(flag, i2 + 1) > -1) {
        this.raise(state.start, "Duplicate regular expression flag");
      }
      if (flag === "u") {
        u = true;
      }
      if (flag === "v") {
        v = true;
      }
    }
    if (this.options.ecmaVersion >= 15 && u && v) {
      this.raise(state.start, "Invalid regular expression flag");
    }
  };
  function hasProp(obj) {
    for (var _ in obj) {
      return true;
    }
    return false;
  }
  pp$1.validateRegExpPattern = function(state) {
    this.regexp_pattern(state);
    if (!state.switchN && this.options.ecmaVersion >= 9 && hasProp(state.groupNames)) {
      state.switchN = true;
      this.regexp_pattern(state);
    }
  };
  pp$1.regexp_pattern = function(state) {
    state.pos = 0;
    state.lastIntValue = 0;
    state.lastStringValue = "";
    state.lastAssertionIsQuantifiable = false;
    state.numCapturingParens = 0;
    state.maxBackReference = 0;
    state.groupNames = /* @__PURE__ */ Object.create(null);
    state.backReferenceNames.length = 0;
    state.branchID = null;
    this.regexp_disjunction(state);
    if (state.pos !== state.source.length) {
      if (state.eat(
        41
        /* ) */
      )) {
        state.raise("Unmatched ')'");
      }
      if (state.eat(
        93
        /* ] */
      ) || state.eat(
        125
        /* } */
      )) {
        state.raise("Lone quantifier brackets");
      }
    }
    if (state.maxBackReference > state.numCapturingParens) {
      state.raise("Invalid escape");
    }
    for (var i2 = 0, list2 = state.backReferenceNames; i2 < list2.length; i2 += 1) {
      var name3 = list2[i2];
      if (!state.groupNames[name3]) {
        state.raise("Invalid named capture referenced");
      }
    }
  };
  pp$1.regexp_disjunction = function(state) {
    var trackDisjunction = this.options.ecmaVersion >= 16;
    if (trackDisjunction) {
      state.branchID = new BranchID(state.branchID, null);
    }
    this.regexp_alternative(state);
    while (state.eat(
      124
      /* | */
    )) {
      if (trackDisjunction) {
        state.branchID = state.branchID.sibling();
      }
      this.regexp_alternative(state);
    }
    if (trackDisjunction) {
      state.branchID = state.branchID.parent;
    }
    if (this.regexp_eatQuantifier(state, true)) {
      state.raise("Nothing to repeat");
    }
    if (state.eat(
      123
      /* { */
    )) {
      state.raise("Lone quantifier brackets");
    }
  };
  pp$1.regexp_alternative = function(state) {
    while (state.pos < state.source.length && this.regexp_eatTerm(state)) {
    }
  };
  pp$1.regexp_eatTerm = function(state) {
    if (this.regexp_eatAssertion(state)) {
      if (state.lastAssertionIsQuantifiable && this.regexp_eatQuantifier(state)) {
        if (state.switchU) {
          state.raise("Invalid quantifier");
        }
      }
      return true;
    }
    if (state.switchU ? this.regexp_eatAtom(state) : this.regexp_eatExtendedAtom(state)) {
      this.regexp_eatQuantifier(state);
      return true;
    }
    return false;
  };
  pp$1.regexp_eatAssertion = function(state) {
    var start = state.pos;
    state.lastAssertionIsQuantifiable = false;
    if (state.eat(
      94
      /* ^ */
    ) || state.eat(
      36
      /* $ */
    )) {
      return true;
    }
    if (state.eat(
      92
      /* \ */
    )) {
      if (state.eat(
        66
        /* B */
      ) || state.eat(
        98
        /* b */
      )) {
        return true;
      }
      state.pos = start;
    }
    if (state.eat(
      40
      /* ( */
    ) && state.eat(
      63
      /* ? */
    )) {
      var lookbehind = false;
      if (this.options.ecmaVersion >= 9) {
        lookbehind = state.eat(
          60
          /* < */
        );
      }
      if (state.eat(
        61
        /* = */
      ) || state.eat(
        33
        /* ! */
      )) {
        this.regexp_disjunction(state);
        if (!state.eat(
          41
          /* ) */
        )) {
          state.raise("Unterminated group");
        }
        state.lastAssertionIsQuantifiable = !lookbehind;
        return true;
      }
    }
    state.pos = start;
    return false;
  };
  pp$1.regexp_eatQuantifier = function(state, noError) {
    if (noError === void 0) noError = false;
    if (this.regexp_eatQuantifierPrefix(state, noError)) {
      state.eat(
        63
        /* ? */
      );
      return true;
    }
    return false;
  };
  pp$1.regexp_eatQuantifierPrefix = function(state, noError) {
    return state.eat(
      42
      /* * */
    ) || state.eat(
      43
      /* + */
    ) || state.eat(
      63
      /* ? */
    ) || this.regexp_eatBracedQuantifier(state, noError);
  };
  pp$1.regexp_eatBracedQuantifier = function(state, noError) {
    var start = state.pos;
    if (state.eat(
      123
      /* { */
    )) {
      var min = 0, max = -1;
      if (this.regexp_eatDecimalDigits(state)) {
        min = state.lastIntValue;
        if (state.eat(
          44
          /* , */
        ) && this.regexp_eatDecimalDigits(state)) {
          max = state.lastIntValue;
        }
        if (state.eat(
          125
          /* } */
        )) {
          if (max !== -1 && max < min && !noError) {
            state.raise("numbers out of order in {} quantifier");
          }
          return true;
        }
      }
      if (state.switchU && !noError) {
        state.raise("Incomplete quantifier");
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatAtom = function(state) {
    return this.regexp_eatPatternCharacters(state) || state.eat(
      46
      /* . */
    ) || this.regexp_eatReverseSolidusAtomEscape(state) || this.regexp_eatCharacterClass(state) || this.regexp_eatUncapturingGroup(state) || this.regexp_eatCapturingGroup(state);
  };
  pp$1.regexp_eatReverseSolidusAtomEscape = function(state) {
    var start = state.pos;
    if (state.eat(
      92
      /* \ */
    )) {
      if (this.regexp_eatAtomEscape(state)) {
        return true;
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatUncapturingGroup = function(state) {
    var start = state.pos;
    if (state.eat(
      40
      /* ( */
    )) {
      if (state.eat(
        63
        /* ? */
      )) {
        if (this.options.ecmaVersion >= 16) {
          var addModifiers = this.regexp_eatModifiers(state);
          var hasHyphen = state.eat(
            45
            /* - */
          );
          if (addModifiers || hasHyphen) {
            for (var i2 = 0; i2 < addModifiers.length; i2++) {
              var modifier = addModifiers.charAt(i2);
              if (addModifiers.indexOf(modifier, i2 + 1) > -1) {
                state.raise("Duplicate regular expression modifiers");
              }
            }
            if (hasHyphen) {
              var removeModifiers = this.regexp_eatModifiers(state);
              if (!addModifiers && !removeModifiers && state.current() === 58) {
                state.raise("Invalid regular expression modifiers");
              }
              for (var i$1 = 0; i$1 < removeModifiers.length; i$1++) {
                var modifier$1 = removeModifiers.charAt(i$1);
                if (removeModifiers.indexOf(modifier$1, i$1 + 1) > -1 || addModifiers.indexOf(modifier$1) > -1) {
                  state.raise("Duplicate regular expression modifiers");
                }
              }
            }
          }
        }
        if (state.eat(
          58
          /* : */
        )) {
          this.regexp_disjunction(state);
          if (state.eat(
            41
            /* ) */
          )) {
            return true;
          }
          state.raise("Unterminated group");
        }
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatCapturingGroup = function(state) {
    if (state.eat(
      40
      /* ( */
    )) {
      if (this.options.ecmaVersion >= 9) {
        this.regexp_groupSpecifier(state);
      } else if (state.current() === 63) {
        state.raise("Invalid group");
      }
      this.regexp_disjunction(state);
      if (state.eat(
        41
        /* ) */
      )) {
        state.numCapturingParens += 1;
        return true;
      }
      state.raise("Unterminated group");
    }
    return false;
  };
  pp$1.regexp_eatModifiers = function(state) {
    var modifiers = "";
    var ch = 0;
    while ((ch = state.current()) !== -1 && isRegularExpressionModifier(ch)) {
      modifiers += codePointToString(ch);
      state.advance();
    }
    return modifiers;
  };
  function isRegularExpressionModifier(ch) {
    return ch === 105 || ch === 109 || ch === 115;
  }
  pp$1.regexp_eatExtendedAtom = function(state) {
    return state.eat(
      46
      /* . */
    ) || this.regexp_eatReverseSolidusAtomEscape(state) || this.regexp_eatCharacterClass(state) || this.regexp_eatUncapturingGroup(state) || this.regexp_eatCapturingGroup(state) || this.regexp_eatInvalidBracedQuantifier(state) || this.regexp_eatExtendedPatternCharacter(state);
  };
  pp$1.regexp_eatInvalidBracedQuantifier = function(state) {
    if (this.regexp_eatBracedQuantifier(state, true)) {
      state.raise("Nothing to repeat");
    }
    return false;
  };
  pp$1.regexp_eatSyntaxCharacter = function(state) {
    var ch = state.current();
    if (isSyntaxCharacter(ch)) {
      state.lastIntValue = ch;
      state.advance();
      return true;
    }
    return false;
  };
  function isSyntaxCharacter(ch) {
    return ch === 36 || ch >= 40 && ch <= 43 || ch === 46 || ch === 63 || ch >= 91 && ch <= 94 || ch >= 123 && ch <= 125;
  }
  pp$1.regexp_eatPatternCharacters = function(state) {
    var start = state.pos;
    var ch = 0;
    while ((ch = state.current()) !== -1 && !isSyntaxCharacter(ch)) {
      state.advance();
    }
    return state.pos !== start;
  };
  pp$1.regexp_eatExtendedPatternCharacter = function(state) {
    var ch = state.current();
    if (ch !== -1 && ch !== 36 && !(ch >= 40 && ch <= 43) && ch !== 46 && ch !== 63 && ch !== 91 && ch !== 94 && ch !== 124) {
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_groupSpecifier = function(state) {
    if (state.eat(
      63
      /* ? */
    )) {
      if (!this.regexp_eatGroupName(state)) {
        state.raise("Invalid group");
      }
      var trackDisjunction = this.options.ecmaVersion >= 16;
      var known = state.groupNames[state.lastStringValue];
      if (known) {
        if (trackDisjunction) {
          for (var i2 = 0, list2 = known; i2 < list2.length; i2 += 1) {
            var altID = list2[i2];
            if (!altID.separatedFrom(state.branchID)) {
              state.raise("Duplicate capture group name");
            }
          }
        } else {
          state.raise("Duplicate capture group name");
        }
      }
      if (trackDisjunction) {
        (known || (state.groupNames[state.lastStringValue] = [])).push(state.branchID);
      } else {
        state.groupNames[state.lastStringValue] = true;
      }
    }
  };
  pp$1.regexp_eatGroupName = function(state) {
    state.lastStringValue = "";
    if (state.eat(
      60
      /* < */
    )) {
      if (this.regexp_eatRegExpIdentifierName(state) && state.eat(
        62
        /* > */
      )) {
        return true;
      }
      state.raise("Invalid capture group name");
    }
    return false;
  };
  pp$1.regexp_eatRegExpIdentifierName = function(state) {
    state.lastStringValue = "";
    if (this.regexp_eatRegExpIdentifierStart(state)) {
      state.lastStringValue += codePointToString(state.lastIntValue);
      while (this.regexp_eatRegExpIdentifierPart(state)) {
        state.lastStringValue += codePointToString(state.lastIntValue);
      }
      return true;
    }
    return false;
  };
  pp$1.regexp_eatRegExpIdentifierStart = function(state) {
    var start = state.pos;
    var forceU = this.options.ecmaVersion >= 11;
    var ch = state.current(forceU);
    state.advance(forceU);
    if (ch === 92 && this.regexp_eatRegExpUnicodeEscapeSequence(state, forceU)) {
      ch = state.lastIntValue;
    }
    if (isRegExpIdentifierStart(ch)) {
      state.lastIntValue = ch;
      return true;
    }
    state.pos = start;
    return false;
  };
  function isRegExpIdentifierStart(ch) {
    return isIdentifierStart(ch, true) || ch === 36 || ch === 95;
  }
  pp$1.regexp_eatRegExpIdentifierPart = function(state) {
    var start = state.pos;
    var forceU = this.options.ecmaVersion >= 11;
    var ch = state.current(forceU);
    state.advance(forceU);
    if (ch === 92 && this.regexp_eatRegExpUnicodeEscapeSequence(state, forceU)) {
      ch = state.lastIntValue;
    }
    if (isRegExpIdentifierPart(ch)) {
      state.lastIntValue = ch;
      return true;
    }
    state.pos = start;
    return false;
  };
  function isRegExpIdentifierPart(ch) {
    return isIdentifierChar(ch, true) || ch === 36 || ch === 95 || ch === 8204 || ch === 8205;
  }
  pp$1.regexp_eatAtomEscape = function(state) {
    if (this.regexp_eatBackReference(state) || this.regexp_eatCharacterClassEscape(state) || this.regexp_eatCharacterEscape(state) || state.switchN && this.regexp_eatKGroupName(state)) {
      return true;
    }
    if (state.switchU) {
      if (state.current() === 99) {
        state.raise("Invalid unicode escape");
      }
      state.raise("Invalid escape");
    }
    return false;
  };
  pp$1.regexp_eatBackReference = function(state) {
    var start = state.pos;
    if (this.regexp_eatDecimalEscape(state)) {
      var n = state.lastIntValue;
      if (state.switchU) {
        if (n > state.maxBackReference) {
          state.maxBackReference = n;
        }
        return true;
      }
      if (n <= state.numCapturingParens) {
        return true;
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatKGroupName = function(state) {
    if (state.eat(
      107
      /* k */
    )) {
      if (this.regexp_eatGroupName(state)) {
        state.backReferenceNames.push(state.lastStringValue);
        return true;
      }
      state.raise("Invalid named reference");
    }
    return false;
  };
  pp$1.regexp_eatCharacterEscape = function(state) {
    return this.regexp_eatControlEscape(state) || this.regexp_eatCControlLetter(state) || this.regexp_eatZero(state) || this.regexp_eatHexEscapeSequence(state) || this.regexp_eatRegExpUnicodeEscapeSequence(state, false) || !state.switchU && this.regexp_eatLegacyOctalEscapeSequence(state) || this.regexp_eatIdentityEscape(state);
  };
  pp$1.regexp_eatCControlLetter = function(state) {
    var start = state.pos;
    if (state.eat(
      99
      /* c */
    )) {
      if (this.regexp_eatControlLetter(state)) {
        return true;
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatZero = function(state) {
    if (state.current() === 48 && !isDecimalDigit(state.lookahead())) {
      state.lastIntValue = 0;
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_eatControlEscape = function(state) {
    var ch = state.current();
    if (ch === 116) {
      state.lastIntValue = 9;
      state.advance();
      return true;
    }
    if (ch === 110) {
      state.lastIntValue = 10;
      state.advance();
      return true;
    }
    if (ch === 118) {
      state.lastIntValue = 11;
      state.advance();
      return true;
    }
    if (ch === 102) {
      state.lastIntValue = 12;
      state.advance();
      return true;
    }
    if (ch === 114) {
      state.lastIntValue = 13;
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_eatControlLetter = function(state) {
    var ch = state.current();
    if (isControlLetter(ch)) {
      state.lastIntValue = ch % 32;
      state.advance();
      return true;
    }
    return false;
  };
  function isControlLetter(ch) {
    return ch >= 65 && ch <= 90 || ch >= 97 && ch <= 122;
  }
  pp$1.regexp_eatRegExpUnicodeEscapeSequence = function(state, forceU) {
    if (forceU === void 0) forceU = false;
    var start = state.pos;
    var switchU = forceU || state.switchU;
    if (state.eat(
      117
      /* u */
    )) {
      if (this.regexp_eatFixedHexDigits(state, 4)) {
        var lead = state.lastIntValue;
        if (switchU && lead >= 55296 && lead <= 56319) {
          var leadSurrogateEnd = state.pos;
          if (state.eat(
            92
            /* \ */
          ) && state.eat(
            117
            /* u */
          ) && this.regexp_eatFixedHexDigits(state, 4)) {
            var trail = state.lastIntValue;
            if (trail >= 56320 && trail <= 57343) {
              state.lastIntValue = (lead - 55296) * 1024 + (trail - 56320) + 65536;
              return true;
            }
          }
          state.pos = leadSurrogateEnd;
          state.lastIntValue = lead;
        }
        return true;
      }
      if (switchU && state.eat(
        123
        /* { */
      ) && this.regexp_eatHexDigits(state) && state.eat(
        125
        /* } */
      ) && isValidUnicode(state.lastIntValue)) {
        return true;
      }
      if (switchU) {
        state.raise("Invalid unicode escape");
      }
      state.pos = start;
    }
    return false;
  };
  function isValidUnicode(ch) {
    return ch >= 0 && ch <= 1114111;
  }
  pp$1.regexp_eatIdentityEscape = function(state) {
    if (state.switchU) {
      if (this.regexp_eatSyntaxCharacter(state)) {
        return true;
      }
      if (state.eat(
        47
        /* / */
      )) {
        state.lastIntValue = 47;
        return true;
      }
      return false;
    }
    var ch = state.current();
    if (ch !== 99 && (!state.switchN || ch !== 107)) {
      state.lastIntValue = ch;
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_eatDecimalEscape = function(state) {
    state.lastIntValue = 0;
    var ch = state.current();
    if (ch >= 49 && ch <= 57) {
      do {
        state.lastIntValue = 10 * state.lastIntValue + (ch - 48);
        state.advance();
      } while ((ch = state.current()) >= 48 && ch <= 57);
      return true;
    }
    return false;
  };
  var CharSetNone = 0;
  var CharSetOk = 1;
  var CharSetString = 2;
  pp$1.regexp_eatCharacterClassEscape = function(state) {
    var ch = state.current();
    if (isCharacterClassEscape(ch)) {
      state.lastIntValue = -1;
      state.advance();
      return CharSetOk;
    }
    var negate = false;
    if (state.switchU && this.options.ecmaVersion >= 9 && ((negate = ch === 80) || ch === 112)) {
      state.lastIntValue = -1;
      state.advance();
      var result;
      if (state.eat(
        123
        /* { */
      ) && (result = this.regexp_eatUnicodePropertyValueExpression(state)) && state.eat(
        125
        /* } */
      )) {
        if (negate && result === CharSetString) {
          state.raise("Invalid property name");
        }
        return result;
      }
      state.raise("Invalid property name");
    }
    return CharSetNone;
  };
  function isCharacterClassEscape(ch) {
    return ch === 100 || ch === 68 || ch === 115 || ch === 83 || ch === 119 || ch === 87;
  }
  pp$1.regexp_eatUnicodePropertyValueExpression = function(state) {
    var start = state.pos;
    if (this.regexp_eatUnicodePropertyName(state) && state.eat(
      61
      /* = */
    )) {
      var name3 = state.lastStringValue;
      if (this.regexp_eatUnicodePropertyValue(state)) {
        var value = state.lastStringValue;
        this.regexp_validateUnicodePropertyNameAndValue(state, name3, value);
        return CharSetOk;
      }
    }
    state.pos = start;
    if (this.regexp_eatLoneUnicodePropertyNameOrValue(state)) {
      var nameOrValue = state.lastStringValue;
      return this.regexp_validateUnicodePropertyNameOrValue(state, nameOrValue);
    }
    return CharSetNone;
  };
  pp$1.regexp_validateUnicodePropertyNameAndValue = function(state, name3, value) {
    if (!hasOwn(state.unicodeProperties.nonBinary, name3)) {
      state.raise("Invalid property name");
    }
    if (!state.unicodeProperties.nonBinary[name3].test(value)) {
      state.raise("Invalid property value");
    }
  };
  pp$1.regexp_validateUnicodePropertyNameOrValue = function(state, nameOrValue) {
    if (state.unicodeProperties.binary.test(nameOrValue)) {
      return CharSetOk;
    }
    if (state.switchV && state.unicodeProperties.binaryOfStrings.test(nameOrValue)) {
      return CharSetString;
    }
    state.raise("Invalid property name");
  };
  pp$1.regexp_eatUnicodePropertyName = function(state) {
    var ch = 0;
    state.lastStringValue = "";
    while (isUnicodePropertyNameCharacter(ch = state.current())) {
      state.lastStringValue += codePointToString(ch);
      state.advance();
    }
    return state.lastStringValue !== "";
  };
  function isUnicodePropertyNameCharacter(ch) {
    return isControlLetter(ch) || ch === 95;
  }
  pp$1.regexp_eatUnicodePropertyValue = function(state) {
    var ch = 0;
    state.lastStringValue = "";
    while (isUnicodePropertyValueCharacter(ch = state.current())) {
      state.lastStringValue += codePointToString(ch);
      state.advance();
    }
    return state.lastStringValue !== "";
  };
  function isUnicodePropertyValueCharacter(ch) {
    return isUnicodePropertyNameCharacter(ch) || isDecimalDigit(ch);
  }
  pp$1.regexp_eatLoneUnicodePropertyNameOrValue = function(state) {
    return this.regexp_eatUnicodePropertyValue(state);
  };
  pp$1.regexp_eatCharacterClass = function(state) {
    if (state.eat(
      91
      /* [ */
    )) {
      var negate = state.eat(
        94
        /* ^ */
      );
      var result = this.regexp_classContents(state);
      if (!state.eat(
        93
        /* ] */
      )) {
        state.raise("Unterminated character class");
      }
      if (negate && result === CharSetString) {
        state.raise("Negated character class may contain strings");
      }
      return true;
    }
    return false;
  };
  pp$1.regexp_classContents = function(state) {
    if (state.current() === 93) {
      return CharSetOk;
    }
    if (state.switchV) {
      return this.regexp_classSetExpression(state);
    }
    this.regexp_nonEmptyClassRanges(state);
    return CharSetOk;
  };
  pp$1.regexp_nonEmptyClassRanges = function(state) {
    while (this.regexp_eatClassAtom(state)) {
      var left = state.lastIntValue;
      if (state.eat(
        45
        /* - */
      ) && this.regexp_eatClassAtom(state)) {
        var right = state.lastIntValue;
        if (state.switchU && (left === -1 || right === -1)) {
          state.raise("Invalid character class");
        }
        if (left !== -1 && right !== -1 && left > right) {
          state.raise("Range out of order in character class");
        }
      }
    }
  };
  pp$1.regexp_eatClassAtom = function(state) {
    var start = state.pos;
    if (state.eat(
      92
      /* \ */
    )) {
      if (this.regexp_eatClassEscape(state)) {
        return true;
      }
      if (state.switchU) {
        var ch$1 = state.current();
        if (ch$1 === 99 || isOctalDigit(ch$1)) {
          state.raise("Invalid class escape");
        }
        state.raise("Invalid escape");
      }
      state.pos = start;
    }
    var ch = state.current();
    if (ch !== 93) {
      state.lastIntValue = ch;
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_eatClassEscape = function(state) {
    var start = state.pos;
    if (state.eat(
      98
      /* b */
    )) {
      state.lastIntValue = 8;
      return true;
    }
    if (state.switchU && state.eat(
      45
      /* - */
    )) {
      state.lastIntValue = 45;
      return true;
    }
    if (!state.switchU && state.eat(
      99
      /* c */
    )) {
      if (this.regexp_eatClassControlLetter(state)) {
        return true;
      }
      state.pos = start;
    }
    return this.regexp_eatCharacterClassEscape(state) || this.regexp_eatCharacterEscape(state);
  };
  pp$1.regexp_classSetExpression = function(state) {
    var result = CharSetOk, subResult;
    if (this.regexp_eatClassSetRange(state)) ;
    else if (subResult = this.regexp_eatClassSetOperand(state)) {
      if (subResult === CharSetString) {
        result = CharSetString;
      }
      var start = state.pos;
      while (state.eatChars(
        [38, 38]
        /* && */
      )) {
        if (state.current() !== 38 && (subResult = this.regexp_eatClassSetOperand(state))) {
          if (subResult !== CharSetString) {
            result = CharSetOk;
          }
          continue;
        }
        state.raise("Invalid character in character class");
      }
      if (start !== state.pos) {
        return result;
      }
      while (state.eatChars(
        [45, 45]
        /* -- */
      )) {
        if (this.regexp_eatClassSetOperand(state)) {
          continue;
        }
        state.raise("Invalid character in character class");
      }
      if (start !== state.pos) {
        return result;
      }
    } else {
      state.raise("Invalid character in character class");
    }
    for (; ; ) {
      if (this.regexp_eatClassSetRange(state)) {
        continue;
      }
      subResult = this.regexp_eatClassSetOperand(state);
      if (!subResult) {
        return result;
      }
      if (subResult === CharSetString) {
        result = CharSetString;
      }
    }
  };
  pp$1.regexp_eatClassSetRange = function(state) {
    var start = state.pos;
    if (this.regexp_eatClassSetCharacter(state)) {
      var left = state.lastIntValue;
      if (state.eat(
        45
        /* - */
      ) && this.regexp_eatClassSetCharacter(state)) {
        var right = state.lastIntValue;
        if (left !== -1 && right !== -1 && left > right) {
          state.raise("Range out of order in character class");
        }
        return true;
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatClassSetOperand = function(state) {
    if (this.regexp_eatClassSetCharacter(state)) {
      return CharSetOk;
    }
    return this.regexp_eatClassStringDisjunction(state) || this.regexp_eatNestedClass(state);
  };
  pp$1.regexp_eatNestedClass = function(state) {
    var start = state.pos;
    if (state.eat(
      91
      /* [ */
    )) {
      var negate = state.eat(
        94
        /* ^ */
      );
      var result = this.regexp_classContents(state);
      if (state.eat(
        93
        /* ] */
      )) {
        if (negate && result === CharSetString) {
          state.raise("Negated character class may contain strings");
        }
        return result;
      }
      state.pos = start;
    }
    if (state.eat(
      92
      /* \ */
    )) {
      var result$1 = this.regexp_eatCharacterClassEscape(state);
      if (result$1) {
        return result$1;
      }
      state.pos = start;
    }
    return null;
  };
  pp$1.regexp_eatClassStringDisjunction = function(state) {
    var start = state.pos;
    if (state.eatChars(
      [92, 113]
      /* \q */
    )) {
      if (state.eat(
        123
        /* { */
      )) {
        var result = this.regexp_classStringDisjunctionContents(state);
        if (state.eat(
          125
          /* } */
        )) {
          return result;
        }
      } else {
        state.raise("Invalid escape");
      }
      state.pos = start;
    }
    return null;
  };
  pp$1.regexp_classStringDisjunctionContents = function(state) {
    var result = this.regexp_classString(state);
    while (state.eat(
      124
      /* | */
    )) {
      if (this.regexp_classString(state) === CharSetString) {
        result = CharSetString;
      }
    }
    return result;
  };
  pp$1.regexp_classString = function(state) {
    var count = 0;
    while (this.regexp_eatClassSetCharacter(state)) {
      count++;
    }
    return count === 1 ? CharSetOk : CharSetString;
  };
  pp$1.regexp_eatClassSetCharacter = function(state) {
    var start = state.pos;
    if (state.eat(
      92
      /* \ */
    )) {
      if (this.regexp_eatCharacterEscape(state) || this.regexp_eatClassSetReservedPunctuator(state)) {
        return true;
      }
      if (state.eat(
        98
        /* b */
      )) {
        state.lastIntValue = 8;
        return true;
      }
      state.pos = start;
      return false;
    }
    var ch = state.current();
    if (ch < 0 || ch === state.lookahead() && isClassSetReservedDoublePunctuatorCharacter(ch)) {
      return false;
    }
    if (isClassSetSyntaxCharacter(ch)) {
      return false;
    }
    state.advance();
    state.lastIntValue = ch;
    return true;
  };
  function isClassSetReservedDoublePunctuatorCharacter(ch) {
    return ch === 33 || ch >= 35 && ch <= 38 || ch >= 42 && ch <= 44 || ch === 46 || ch >= 58 && ch <= 64 || ch === 94 || ch === 96 || ch === 126;
  }
  function isClassSetSyntaxCharacter(ch) {
    return ch === 40 || ch === 41 || ch === 45 || ch === 47 || ch >= 91 && ch <= 93 || ch >= 123 && ch <= 125;
  }
  pp$1.regexp_eatClassSetReservedPunctuator = function(state) {
    var ch = state.current();
    if (isClassSetReservedPunctuator(ch)) {
      state.lastIntValue = ch;
      state.advance();
      return true;
    }
    return false;
  };
  function isClassSetReservedPunctuator(ch) {
    return ch === 33 || ch === 35 || ch === 37 || ch === 38 || ch === 44 || ch === 45 || ch >= 58 && ch <= 62 || ch === 64 || ch === 96 || ch === 126;
  }
  pp$1.regexp_eatClassControlLetter = function(state) {
    var ch = state.current();
    if (isDecimalDigit(ch) || ch === 95) {
      state.lastIntValue = ch % 32;
      state.advance();
      return true;
    }
    return false;
  };
  pp$1.regexp_eatHexEscapeSequence = function(state) {
    var start = state.pos;
    if (state.eat(
      120
      /* x */
    )) {
      if (this.regexp_eatFixedHexDigits(state, 2)) {
        return true;
      }
      if (state.switchU) {
        state.raise("Invalid escape");
      }
      state.pos = start;
    }
    return false;
  };
  pp$1.regexp_eatDecimalDigits = function(state) {
    var start = state.pos;
    var ch = 0;
    state.lastIntValue = 0;
    while (isDecimalDigit(ch = state.current())) {
      state.lastIntValue = 10 * state.lastIntValue + (ch - 48);
      state.advance();
    }
    return state.pos !== start;
  };
  function isDecimalDigit(ch) {
    return ch >= 48 && ch <= 57;
  }
  pp$1.regexp_eatHexDigits = function(state) {
    var start = state.pos;
    var ch = 0;
    state.lastIntValue = 0;
    while (isHexDigit(ch = state.current())) {
      state.lastIntValue = 16 * state.lastIntValue + hexToInt(ch);
      state.advance();
    }
    return state.pos !== start;
  };
  function isHexDigit(ch) {
    return ch >= 48 && ch <= 57 || ch >= 65 && ch <= 70 || ch >= 97 && ch <= 102;
  }
  function hexToInt(ch) {
    if (ch >= 65 && ch <= 70) {
      return 10 + (ch - 65);
    }
    if (ch >= 97 && ch <= 102) {
      return 10 + (ch - 97);
    }
    return ch - 48;
  }
  pp$1.regexp_eatLegacyOctalEscapeSequence = function(state) {
    if (this.regexp_eatOctalDigit(state)) {
      var n1 = state.lastIntValue;
      if (this.regexp_eatOctalDigit(state)) {
        var n2 = state.lastIntValue;
        if (n1 <= 3 && this.regexp_eatOctalDigit(state)) {
          state.lastIntValue = n1 * 64 + n2 * 8 + state.lastIntValue;
        } else {
          state.lastIntValue = n1 * 8 + n2;
        }
      } else {
        state.lastIntValue = n1;
      }
      return true;
    }
    return false;
  };
  pp$1.regexp_eatOctalDigit = function(state) {
    var ch = state.current();
    if (isOctalDigit(ch)) {
      state.lastIntValue = ch - 48;
      state.advance();
      return true;
    }
    state.lastIntValue = 0;
    return false;
  };
  function isOctalDigit(ch) {
    return ch >= 48 && ch <= 55;
  }
  pp$1.regexp_eatFixedHexDigits = function(state, length) {
    var start = state.pos;
    state.lastIntValue = 0;
    for (var i2 = 0; i2 < length; ++i2) {
      var ch = state.current();
      if (!isHexDigit(ch)) {
        state.pos = start;
        return false;
      }
      state.lastIntValue = 16 * state.lastIntValue + hexToInt(ch);
      state.advance();
    }
    return true;
  };
  var Token = function Token2(p) {
    this.type = p.type;
    this.value = p.value;
    this.start = p.start;
    this.end = p.end;
    if (p.options.locations) {
      this.loc = new SourceLocation(p, p.startLoc, p.endLoc);
    }
    if (p.options.ranges) {
      this.range = [p.start, p.end];
    }
  };
  var pp = Parser.prototype;
  pp.next = function(ignoreEscapeSequenceInKeyword) {
    if (!ignoreEscapeSequenceInKeyword && this.type.keyword && this.containsEsc) {
      this.raiseRecoverable(this.start, "Escape sequence in keyword " + this.type.keyword);
    }
    if (this.options.onToken) {
      this.options.onToken(new Token(this));
    }
    this.lastTokEnd = this.end;
    this.lastTokStart = this.start;
    this.lastTokEndLoc = this.endLoc;
    this.lastTokStartLoc = this.startLoc;
    this.nextToken();
  };
  pp.getToken = function() {
    this.next();
    return new Token(this);
  };
  if (typeof Symbol !== "undefined") {
    pp[Symbol.iterator] = function() {
      var this$1$1 = this;
      return {
        next: function() {
          var token = this$1$1.getToken();
          return {
            done: token.type === types$1.eof,
            value: token
          };
        }
      };
    };
  }
  pp.nextToken = function() {
    var curContext = this.curContext();
    if (!curContext || !curContext.preserveSpace) {
      this.skipSpace();
    }
    this.start = this.pos;
    if (this.options.locations) {
      this.startLoc = this.curPosition();
    }
    if (this.pos >= this.input.length) {
      return this.finishToken(types$1.eof);
    }
    if (curContext.override) {
      return curContext.override(this);
    } else {
      this.readToken(this.fullCharCodeAtPos());
    }
  };
  pp.readToken = function(code) {
    if (isIdentifierStart(code, this.options.ecmaVersion >= 6) || code === 92) {
      return this.readWord();
    }
    return this.getTokenFromCode(code);
  };
  pp.fullCharCodeAtPos = function() {
    var code = this.input.charCodeAt(this.pos);
    if (code <= 55295 || code >= 56320) {
      return code;
    }
    var next = this.input.charCodeAt(this.pos + 1);
    return next <= 56319 || next >= 57344 ? code : (code << 10) + next - 56613888;
  };
  pp.skipBlockComment = function() {
    var startLoc = this.options.onComment && this.curPosition();
    var start = this.pos, end = this.input.indexOf("*/", this.pos += 2);
    if (end === -1) {
      this.raise(this.pos - 2, "Unterminated comment");
    }
    this.pos = end + 2;
    if (this.options.locations) {
      for (var nextBreak = void 0, pos = start; (nextBreak = nextLineBreak(this.input, pos, this.pos)) > -1; ) {
        ++this.curLine;
        pos = this.lineStart = nextBreak;
      }
    }
    if (this.options.onComment) {
      this.options.onComment(
        true,
        this.input.slice(start + 2, end),
        start,
        this.pos,
        startLoc,
        this.curPosition()
      );
    }
  };
  pp.skipLineComment = function(startSkip) {
    var start = this.pos;
    var startLoc = this.options.onComment && this.curPosition();
    var ch = this.input.charCodeAt(this.pos += startSkip);
    while (this.pos < this.input.length && !isNewLine(ch)) {
      ch = this.input.charCodeAt(++this.pos);
    }
    if (this.options.onComment) {
      this.options.onComment(
        false,
        this.input.slice(start + startSkip, this.pos),
        start,
        this.pos,
        startLoc,
        this.curPosition()
      );
    }
  };
  pp.skipSpace = function() {
    loop: while (this.pos < this.input.length) {
      var ch = this.input.charCodeAt(this.pos);
      switch (ch) {
        case 32:
        case 160:
          ++this.pos;
          break;
        case 13:
          if (this.input.charCodeAt(this.pos + 1) === 10) {
            ++this.pos;
          }
        case 10:
        case 8232:
        case 8233:
          ++this.pos;
          if (this.options.locations) {
            ++this.curLine;
            this.lineStart = this.pos;
          }
          break;
        case 47:
          switch (this.input.charCodeAt(this.pos + 1)) {
            case 42:
              this.skipBlockComment();
              break;
            case 47:
              this.skipLineComment(2);
              break;
            default:
              break loop;
          }
          break;
        default:
          if (ch > 8 && ch < 14 || ch >= 5760 && nonASCIIwhitespace.test(String.fromCharCode(ch))) {
            ++this.pos;
          } else {
            break loop;
          }
      }
    }
  };
  pp.finishToken = function(type, val) {
    this.end = this.pos;
    if (this.options.locations) {
      this.endLoc = this.curPosition();
    }
    var prevType = this.type;
    this.type = type;
    this.value = val;
    this.updateContext(prevType);
  };
  pp.readToken_dot = function() {
    var next = this.input.charCodeAt(this.pos + 1);
    if (next >= 48 && next <= 57) {
      return this.readNumber(true);
    }
    var next2 = this.input.charCodeAt(this.pos + 2);
    if (this.options.ecmaVersion >= 6 && next === 46 && next2 === 46) {
      this.pos += 3;
      return this.finishToken(types$1.ellipsis);
    } else {
      ++this.pos;
      return this.finishToken(types$1.dot);
    }
  };
  pp.readToken_slash = function() {
    var next = this.input.charCodeAt(this.pos + 1);
    if (this.exprAllowed) {
      ++this.pos;
      return this.readRegexp();
    }
    if (next === 61) {
      return this.finishOp(types$1.assign, 2);
    }
    return this.finishOp(types$1.slash, 1);
  };
  pp.readToken_mult_modulo_exp = function(code) {
    var next = this.input.charCodeAt(this.pos + 1);
    var size = 1;
    var tokentype = code === 42 ? types$1.star : types$1.modulo;
    if (this.options.ecmaVersion >= 7 && code === 42 && next === 42) {
      ++size;
      tokentype = types$1.starstar;
      next = this.input.charCodeAt(this.pos + 2);
    }
    if (next === 61) {
      return this.finishOp(types$1.assign, size + 1);
    }
    return this.finishOp(tokentype, size);
  };
  pp.readToken_pipe_amp = function(code) {
    var next = this.input.charCodeAt(this.pos + 1);
    if (next === code) {
      if (this.options.ecmaVersion >= 12) {
        var next2 = this.input.charCodeAt(this.pos + 2);
        if (next2 === 61) {
          return this.finishOp(types$1.assign, 3);
        }
      }
      return this.finishOp(code === 124 ? types$1.logicalOR : types$1.logicalAND, 2);
    }
    if (next === 61) {
      return this.finishOp(types$1.assign, 2);
    }
    return this.finishOp(code === 124 ? types$1.bitwiseOR : types$1.bitwiseAND, 1);
  };
  pp.readToken_caret = function() {
    var next = this.input.charCodeAt(this.pos + 1);
    if (next === 61) {
      return this.finishOp(types$1.assign, 2);
    }
    return this.finishOp(types$1.bitwiseXOR, 1);
  };
  pp.readToken_plus_min = function(code) {
    var next = this.input.charCodeAt(this.pos + 1);
    if (next === code) {
      if (next === 45 && !this.inModule && this.input.charCodeAt(this.pos + 2) === 62 && (this.lastTokEnd === 0 || lineBreak.test(this.input.slice(this.lastTokEnd, this.pos)))) {
        this.skipLineComment(3);
        this.skipSpace();
        return this.nextToken();
      }
      return this.finishOp(types$1.incDec, 2);
    }
    if (next === 61) {
      return this.finishOp(types$1.assign, 2);
    }
    return this.finishOp(types$1.plusMin, 1);
  };
  pp.readToken_lt_gt = function(code) {
    var next = this.input.charCodeAt(this.pos + 1);
    var size = 1;
    if (next === code) {
      size = code === 62 && this.input.charCodeAt(this.pos + 2) === 62 ? 3 : 2;
      if (this.input.charCodeAt(this.pos + size) === 61) {
        return this.finishOp(types$1.assign, size + 1);
      }
      return this.finishOp(types$1.bitShift, size);
    }
    if (next === 33 && code === 60 && !this.inModule && this.input.charCodeAt(this.pos + 2) === 45 && this.input.charCodeAt(this.pos + 3) === 45) {
      this.skipLineComment(4);
      this.skipSpace();
      return this.nextToken();
    }
    if (next === 61) {
      size = 2;
    }
    return this.finishOp(types$1.relational, size);
  };
  pp.readToken_eq_excl = function(code) {
    var next = this.input.charCodeAt(this.pos + 1);
    if (next === 61) {
      return this.finishOp(types$1.equality, this.input.charCodeAt(this.pos + 2) === 61 ? 3 : 2);
    }
    if (code === 61 && next === 62 && this.options.ecmaVersion >= 6) {
      this.pos += 2;
      return this.finishToken(types$1.arrow);
    }
    return this.finishOp(code === 61 ? types$1.eq : types$1.prefix, 1);
  };
  pp.readToken_question = function() {
    var ecmaVersion2 = this.options.ecmaVersion;
    if (ecmaVersion2 >= 11) {
      var next = this.input.charCodeAt(this.pos + 1);
      if (next === 46) {
        var next2 = this.input.charCodeAt(this.pos + 2);
        if (next2 < 48 || next2 > 57) {
          return this.finishOp(types$1.questionDot, 2);
        }
      }
      if (next === 63) {
        if (ecmaVersion2 >= 12) {
          var next2$1 = this.input.charCodeAt(this.pos + 2);
          if (next2$1 === 61) {
            return this.finishOp(types$1.assign, 3);
          }
        }
        return this.finishOp(types$1.coalesce, 2);
      }
    }
    return this.finishOp(types$1.question, 1);
  };
  pp.readToken_numberSign = function() {
    var ecmaVersion2 = this.options.ecmaVersion;
    var code = 35;
    if (ecmaVersion2 >= 13) {
      ++this.pos;
      code = this.fullCharCodeAtPos();
      if (isIdentifierStart(code, true) || code === 92) {
        return this.finishToken(types$1.privateId, this.readWord1());
      }
    }
    this.raise(this.pos, "Unexpected character '" + codePointToString(code) + "'");
  };
  pp.getTokenFromCode = function(code) {
    switch (code) {
      // The interpretation of a dot depends on whether it is followed
      // by a digit or another two dots.
      case 46:
        return this.readToken_dot();
      // Punctuation tokens.
      case 40:
        ++this.pos;
        return this.finishToken(types$1.parenL);
      case 41:
        ++this.pos;
        return this.finishToken(types$1.parenR);
      case 59:
        ++this.pos;
        return this.finishToken(types$1.semi);
      case 44:
        ++this.pos;
        return this.finishToken(types$1.comma);
      case 91:
        ++this.pos;
        return this.finishToken(types$1.bracketL);
      case 93:
        ++this.pos;
        return this.finishToken(types$1.bracketR);
      case 123:
        ++this.pos;
        return this.finishToken(types$1.braceL);
      case 125:
        ++this.pos;
        return this.finishToken(types$1.braceR);
      case 58:
        ++this.pos;
        return this.finishToken(types$1.colon);
      case 96:
        if (this.options.ecmaVersion < 6) {
          break;
        }
        ++this.pos;
        return this.finishToken(types$1.backQuote);
      case 48:
        var next = this.input.charCodeAt(this.pos + 1);
        if (next === 120 || next === 88) {
          return this.readRadixNumber(16);
        }
        if (this.options.ecmaVersion >= 6) {
          if (next === 111 || next === 79) {
            return this.readRadixNumber(8);
          }
          if (next === 98 || next === 66) {
            return this.readRadixNumber(2);
          }
        }
      // Anything else beginning with a digit is an integer, octal
      // number, or float.
      case 49:
      case 50:
      case 51:
      case 52:
      case 53:
      case 54:
      case 55:
      case 56:
      case 57:
        return this.readNumber(false);
      // Quotes produce strings.
      case 34:
      case 39:
        return this.readString(code);
      // Operators are parsed inline in tiny state machines. '=' (61) is
      // often referred to. `finishOp` simply skips the amount of
      // characters it is given as second argument, and returns a token
      // of the type given by its first argument.
      case 47:
        return this.readToken_slash();
      case 37:
      case 42:
        return this.readToken_mult_modulo_exp(code);
      case 124:
      case 38:
        return this.readToken_pipe_amp(code);
      case 94:
        return this.readToken_caret();
      case 43:
      case 45:
        return this.readToken_plus_min(code);
      case 60:
      case 62:
        return this.readToken_lt_gt(code);
      case 61:
      case 33:
        return this.readToken_eq_excl(code);
      case 63:
        return this.readToken_question();
      case 126:
        return this.finishOp(types$1.prefix, 1);
      case 35:
        return this.readToken_numberSign();
    }
    this.raise(this.pos, "Unexpected character '" + codePointToString(code) + "'");
  };
  pp.finishOp = function(type, size) {
    var str = this.input.slice(this.pos, this.pos + size);
    this.pos += size;
    return this.finishToken(type, str);
  };
  pp.readRegexp = function() {
    var escaped, inClass, start = this.pos;
    for (; ; ) {
      if (this.pos >= this.input.length) {
        this.raise(start, "Unterminated regular expression");
      }
      var ch = this.input.charAt(this.pos);
      if (lineBreak.test(ch)) {
        this.raise(start, "Unterminated regular expression");
      }
      if (!escaped) {
        if (ch === "[") {
          inClass = true;
        } else if (ch === "]" && inClass) {
          inClass = false;
        } else if (ch === "/" && !inClass) {
          break;
        }
        escaped = ch === "\\";
      } else {
        escaped = false;
      }
      ++this.pos;
    }
    var pattern = this.input.slice(start, this.pos);
    ++this.pos;
    var flagsStart = this.pos;
    var flags = this.readWord1();
    if (this.containsEsc) {
      this.unexpected(flagsStart);
    }
    var state = this.regexpState || (this.regexpState = new RegExpValidationState(this));
    state.reset(start, pattern, flags);
    this.validateRegExpFlags(state);
    this.validateRegExpPattern(state);
    var value = null;
    try {
      value = new RegExp(pattern, flags);
    } catch (e) {
    }
    return this.finishToken(types$1.regexp, { pattern, flags, value });
  };
  pp.readInt = function(radix, len, maybeLegacyOctalNumericLiteral) {
    var allowSeparators = this.options.ecmaVersion >= 12 && len === void 0;
    var isLegacyOctalNumericLiteral = maybeLegacyOctalNumericLiteral && this.input.charCodeAt(this.pos) === 48;
    var start = this.pos, total = 0, lastCode = 0;
    for (var i2 = 0, e = len == null ? Infinity : len; i2 < e; ++i2, ++this.pos) {
      var code = this.input.charCodeAt(this.pos), val = void 0;
      if (allowSeparators && code === 95) {
        if (isLegacyOctalNumericLiteral) {
          this.raiseRecoverable(this.pos, "Numeric separator is not allowed in legacy octal numeric literals");
        }
        if (lastCode === 95) {
          this.raiseRecoverable(this.pos, "Numeric separator must be exactly one underscore");
        }
        if (i2 === 0) {
          this.raiseRecoverable(this.pos, "Numeric separator is not allowed at the first of digits");
        }
        lastCode = code;
        continue;
      }
      if (code >= 97) {
        val = code - 97 + 10;
      } else if (code >= 65) {
        val = code - 65 + 10;
      } else if (code >= 48 && code <= 57) {
        val = code - 48;
      } else {
        val = Infinity;
      }
      if (val >= radix) {
        break;
      }
      lastCode = code;
      total = total * radix + val;
    }
    if (allowSeparators && lastCode === 95) {
      this.raiseRecoverable(this.pos - 1, "Numeric separator is not allowed at the last of digits");
    }
    if (this.pos === start || len != null && this.pos - start !== len) {
      return null;
    }
    return total;
  };
  function stringToNumber(str, isLegacyOctalNumericLiteral) {
    if (isLegacyOctalNumericLiteral) {
      return parseInt(str, 8);
    }
    return parseFloat(str.replace(/_/g, ""));
  }
  function stringToBigInt(str) {
    if (typeof BigInt !== "function") {
      return null;
    }
    return BigInt(str.replace(/_/g, ""));
  }
  pp.readRadixNumber = function(radix) {
    var start = this.pos;
    this.pos += 2;
    var val = this.readInt(radix);
    if (val == null) {
      this.raise(this.start + 2, "Expected number in radix " + radix);
    }
    if (this.options.ecmaVersion >= 11 && this.input.charCodeAt(this.pos) === 110) {
      val = stringToBigInt(this.input.slice(start, this.pos));
      ++this.pos;
    } else if (isIdentifierStart(this.fullCharCodeAtPos())) {
      this.raise(this.pos, "Identifier directly after number");
    }
    return this.finishToken(types$1.num, val);
  };
  pp.readNumber = function(startsWithDot) {
    var start = this.pos;
    if (!startsWithDot && this.readInt(10, void 0, true) === null) {
      this.raise(start, "Invalid number");
    }
    var octal = this.pos - start >= 2 && this.input.charCodeAt(start) === 48;
    if (octal && this.strict) {
      this.raise(start, "Invalid number");
    }
    var next = this.input.charCodeAt(this.pos);
    if (!octal && !startsWithDot && this.options.ecmaVersion >= 11 && next === 110) {
      var val$1 = stringToBigInt(this.input.slice(start, this.pos));
      ++this.pos;
      if (isIdentifierStart(this.fullCharCodeAtPos())) {
        this.raise(this.pos, "Identifier directly after number");
      }
      return this.finishToken(types$1.num, val$1);
    }
    if (octal && /[89]/.test(this.input.slice(start, this.pos))) {
      octal = false;
    }
    if (next === 46 && !octal) {
      ++this.pos;
      this.readInt(10);
      next = this.input.charCodeAt(this.pos);
    }
    if ((next === 69 || next === 101) && !octal) {
      next = this.input.charCodeAt(++this.pos);
      if (next === 43 || next === 45) {
        ++this.pos;
      }
      if (this.readInt(10) === null) {
        this.raise(start, "Invalid number");
      }
    }
    if (isIdentifierStart(this.fullCharCodeAtPos())) {
      this.raise(this.pos, "Identifier directly after number");
    }
    var val = stringToNumber(this.input.slice(start, this.pos), octal);
    return this.finishToken(types$1.num, val);
  };
  pp.readCodePoint = function() {
    var ch = this.input.charCodeAt(this.pos), code;
    if (ch === 123) {
      if (this.options.ecmaVersion < 6) {
        this.unexpected();
      }
      var codePos = ++this.pos;
      code = this.readHexChar(this.input.indexOf("}", this.pos) - this.pos);
      ++this.pos;
      if (code > 1114111) {
        this.invalidStringToken(codePos, "Code point out of bounds");
      }
    } else {
      code = this.readHexChar(4);
    }
    return code;
  };
  pp.readString = function(quote2) {
    var out = "", chunkStart = ++this.pos;
    for (; ; ) {
      if (this.pos >= this.input.length) {
        this.raise(this.start, "Unterminated string constant");
      }
      var ch = this.input.charCodeAt(this.pos);
      if (ch === quote2) {
        break;
      }
      if (ch === 92) {
        out += this.input.slice(chunkStart, this.pos);
        out += this.readEscapedChar(false);
        chunkStart = this.pos;
      } else if (ch === 8232 || ch === 8233) {
        if (this.options.ecmaVersion < 10) {
          this.raise(this.start, "Unterminated string constant");
        }
        ++this.pos;
        if (this.options.locations) {
          this.curLine++;
          this.lineStart = this.pos;
        }
      } else {
        if (isNewLine(ch)) {
          this.raise(this.start, "Unterminated string constant");
        }
        ++this.pos;
      }
    }
    out += this.input.slice(chunkStart, this.pos++);
    return this.finishToken(types$1.string, out);
  };
  var INVALID_TEMPLATE_ESCAPE_ERROR = {};
  pp.tryReadTemplateToken = function() {
    this.inTemplateElement = true;
    try {
      this.readTmplToken();
    } catch (err) {
      if (err === INVALID_TEMPLATE_ESCAPE_ERROR) {
        this.readInvalidTemplateToken();
      } else {
        throw err;
      }
    }
    this.inTemplateElement = false;
  };
  pp.invalidStringToken = function(position, message) {
    if (this.inTemplateElement && this.options.ecmaVersion >= 9) {
      throw INVALID_TEMPLATE_ESCAPE_ERROR;
    } else {
      this.raise(position, message);
    }
  };
  pp.readTmplToken = function() {
    var out = "", chunkStart = this.pos;
    for (; ; ) {
      if (this.pos >= this.input.length) {
        this.raise(this.start, "Unterminated template");
      }
      var ch = this.input.charCodeAt(this.pos);
      if (ch === 96 || ch === 36 && this.input.charCodeAt(this.pos + 1) === 123) {
        if (this.pos === this.start && (this.type === types$1.template || this.type === types$1.invalidTemplate)) {
          if (ch === 36) {
            this.pos += 2;
            return this.finishToken(types$1.dollarBraceL);
          } else {
            ++this.pos;
            return this.finishToken(types$1.backQuote);
          }
        }
        out += this.input.slice(chunkStart, this.pos);
        return this.finishToken(types$1.template, out);
      }
      if (ch === 92) {
        out += this.input.slice(chunkStart, this.pos);
        out += this.readEscapedChar(true);
        chunkStart = this.pos;
      } else if (isNewLine(ch)) {
        out += this.input.slice(chunkStart, this.pos);
        ++this.pos;
        switch (ch) {
          case 13:
            if (this.input.charCodeAt(this.pos) === 10) {
              ++this.pos;
            }
          case 10:
            out += "\n";
            break;
          default:
            out += String.fromCharCode(ch);
            break;
        }
        if (this.options.locations) {
          ++this.curLine;
          this.lineStart = this.pos;
        }
        chunkStart = this.pos;
      } else {
        ++this.pos;
      }
    }
  };
  pp.readInvalidTemplateToken = function() {
    for (; this.pos < this.input.length; this.pos++) {
      switch (this.input[this.pos]) {
        case "\\":
          ++this.pos;
          break;
        case "$":
          if (this.input[this.pos + 1] !== "{") {
            break;
          }
        // fall through
        case "`":
          return this.finishToken(types$1.invalidTemplate, this.input.slice(this.start, this.pos));
        case "\r":
          if (this.input[this.pos + 1] === "\n") {
            ++this.pos;
          }
        // fall through
        case "\n":
        case "\u2028":
        case "\u2029":
          ++this.curLine;
          this.lineStart = this.pos + 1;
          break;
      }
    }
    this.raise(this.start, "Unterminated template");
  };
  pp.readEscapedChar = function(inTemplate) {
    var ch = this.input.charCodeAt(++this.pos);
    ++this.pos;
    switch (ch) {
      case 110:
        return "\n";
      // 'n' -> '\n'
      case 114:
        return "\r";
      // 'r' -> '\r'
      case 120:
        return String.fromCharCode(this.readHexChar(2));
      // 'x'
      case 117:
        return codePointToString(this.readCodePoint());
      // 'u'
      case 116:
        return "	";
      // 't' -> '\t'
      case 98:
        return "\b";
      // 'b' -> '\b'
      case 118:
        return "\v";
      // 'v' -> '\u000b'
      case 102:
        return "\f";
      // 'f' -> '\f'
      case 13:
        if (this.input.charCodeAt(this.pos) === 10) {
          ++this.pos;
        }
      // '\r\n'
      case 10:
        if (this.options.locations) {
          this.lineStart = this.pos;
          ++this.curLine;
        }
        return "";
      case 56:
      case 57:
        if (this.strict) {
          this.invalidStringToken(
            this.pos - 1,
            "Invalid escape sequence"
          );
        }
        if (inTemplate) {
          var codePos = this.pos - 1;
          this.invalidStringToken(
            codePos,
            "Invalid escape sequence in template string"
          );
        }
      default:
        if (ch >= 48 && ch <= 55) {
          var octalStr = this.input.substr(this.pos - 1, 3).match(/^[0-7]+/)[0];
          var octal = parseInt(octalStr, 8);
          if (octal > 255) {
            octalStr = octalStr.slice(0, -1);
            octal = parseInt(octalStr, 8);
          }
          this.pos += octalStr.length - 1;
          ch = this.input.charCodeAt(this.pos);
          if ((octalStr !== "0" || ch === 56 || ch === 57) && (this.strict || inTemplate)) {
            this.invalidStringToken(
              this.pos - 1 - octalStr.length,
              inTemplate ? "Octal literal in template string" : "Octal literal in strict mode"
            );
          }
          return String.fromCharCode(octal);
        }
        if (isNewLine(ch)) {
          if (this.options.locations) {
            this.lineStart = this.pos;
            ++this.curLine;
          }
          return "";
        }
        return String.fromCharCode(ch);
    }
  };
  pp.readHexChar = function(len) {
    var codePos = this.pos;
    var n = this.readInt(16, len);
    if (n === null) {
      this.invalidStringToken(codePos, "Bad character escape sequence");
    }
    return n;
  };
  pp.readWord1 = function() {
    this.containsEsc = false;
    var word = "", first = true, chunkStart = this.pos;
    var astral = this.options.ecmaVersion >= 6;
    while (this.pos < this.input.length) {
      var ch = this.fullCharCodeAtPos();
      if (isIdentifierChar(ch, astral)) {
        this.pos += ch <= 65535 ? 1 : 2;
      } else if (ch === 92) {
        this.containsEsc = true;
        word += this.input.slice(chunkStart, this.pos);
        var escStart = this.pos;
        if (this.input.charCodeAt(++this.pos) !== 117) {
          this.invalidStringToken(this.pos, "Expecting Unicode escape sequence \\uXXXX");
        }
        ++this.pos;
        var esc = this.readCodePoint();
        if (!(first ? isIdentifierStart : isIdentifierChar)(esc, astral)) {
          this.invalidStringToken(escStart, "Invalid Unicode escape");
        }
        word += codePointToString(esc);
        chunkStart = this.pos;
      } else {
        break;
      }
      first = false;
    }
    return word + this.input.slice(chunkStart, this.pos);
  };
  pp.readWord = function() {
    var word = this.readWord1();
    var type = types$1.name;
    if (this.keywords.test(word)) {
      type = keywords[word];
    }
    return this.finishToken(type, word);
  };
  var version = "8.15.0";
  Parser.acorn = {
    Parser,
    version,
    defaultOptions,
    Position,
    SourceLocation,
    getLineInfo,
    Node,
    TokenType,
    tokTypes: types$1,
    keywordTypes: keywords,
    TokContext,
    tokContexts: types,
    isIdentifierChar,
    isIdentifierStart,
    Token,
    isNewLine,
    lineBreak,
    lineBreakG,
    nonASCIIwhitespace
  };
  function parse3(input, options) {
    return Parser.parse(input, options);
  }

  // packages/manifold/web-view.js
  function validateWebView(value) {
    if (value == null) return null;
    if (value.version !== 1 || typeof value.source !== "string")
      throw new Error("Expected a version 1 web view with source under 128 KB");
    const dependencies = value.dependencies ?? {};
    if (typeof dependencies !== "object" || Array.isArray(dependencies) || dependencies === null)
      throw new Error("Web view dependencies must map module names to exact versions");
    for (const [name3, version2] of Object.entries(dependencies)) {
      if (!name3 || typeof version2 !== "string" || !/^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(version2))
        throw new Error("Web view dependencies require exact versions");
    }
    const tree2 = parse3(value.source, { ecmaVersion: 2022, sourceType: "module" });
    if (!tree2.body.some((node2) => node2.type === "ExportDefaultDeclaration"))
      throw new Error("Web views export a default synchronous view factory");
    for (const node2 of tree2.body) {
      if (node2.type === "ImportDeclaration" && !Object.hasOwn(dependencies, node2.source.value))
        throw new Error(`Declare the web view dependency ${node2.source.value}`);
    }
    const height = value.height ?? 300;
    if (!Number.isFinite(height) || height < 160 || height > 800)
      throw new Error("Web view height must be between 160 and 800 pixels");
    const role = value.role ?? "visual";
    if (!["visual", "instrument"].includes(role)) throw new Error("Unknown web view role");
    const layout = value.layout ?? [];
    if (!Array.isArray(layout)) throw new Error("Expected presentation controls");
    const paths = /* @__PURE__ */ new Set();
    const ids = /* @__PURE__ */ new Set();
    for (const item of layout) {
      if (typeof item.path !== "string" || !item.path.startsWith("/") || paths.has(item.path))
        throw new Error("Layout controls need unique parameter paths");
      paths.add(item.path);
      if (item.id !== void 0 && (typeof item.id !== "string" || !item.id))
        throw new Error("Presentation component IDs must be unique nonempty strings");
      const identity = item.id ?? item.path;
      if (ids.has(identity)) throw new Error("Presentation component IDs must be unique");
      ids.add(identity);
      if (item.label !== void 0 && typeof item.label !== "string")
        throw new Error("Presentation labels must be strings under 96 characters");
      if (item.accent !== void 0 && !/^#[0-9a-f]{6}$/i.test(item.accent))
        throw new Error("Presentation accents must be six-digit hex colors");
      for (const key of ["x", "y", "width"])
        if (!Number.isFinite(item[key])) throw new Error("Layout coordinates must be finite");
      if (item.x < 0 || item.y < 0 || item.y > 80 || item.width < 8 || item.x + item.width > 100)
        throw new Error("Layout control is outside the presentation panel");
      if (item.compact !== void 0) {
        const c = item.compact;
        if (!c || !["x", "y", "width"].every((key) => Number.isFinite(c[key])) || c.x < 0 || c.y < 0 || c.y > 80 || c.width < 8 || c.x + c.width > 100)
          throw new Error("Compact layout control is outside the presentation panel");
      }
    }
    return {
      version: 1,
      source: value.source,
      dependencies: { ...dependencies },
      height,
      ...value.role ? { role } : {},
      ...value.layout ? { layout: layout.map(({ path, x, y, width, id, label: label2, accent, compact }) => ({
        path,
        x,
        y,
        width,
        ...id ? { id } : {},
        ...label2 !== void 0 ? { label: label2 } : {},
        ...accent ? { accent } : {},
        ...compact ? { compact: { x: compact.x, y: compact.y, width: compact.width } } : {}
      })) } : {}
    };
  }
  function replaceWebViewSource(projectSource, viewSource) {
    const tree2 = parse3(projectSource, { ecmaVersion: 2022, sourceType: "module" });
    const declaration = tree2.body.flatMap((node2) => node2.declarations ?? []).find((node2) => node2.id.name === "webViewSource");
    if (!declaration?.init) throw new Error("This sketch has no editable webViewSource declaration");
    return projectSource.slice(0, declaration.init.start) + JSON.stringify(viewSource) + projectSource.slice(declaration.init.end);
  }
  function replacePresentationLayout(projectSource, layout) {
    const tree2 = parse3(projectSource, { ecmaVersion: 2022, sourceType: "module" });
    const declaration = tree2.body.flatMap((node2) => node2.declarations ?? []).find((node2) => node2.id.name === "presentationLayout");
    if (!declaration?.init) throw new Error("Declare presentationLayout to arrange controls visually");
    return projectSource.slice(0, declaration.init.start) + JSON.stringify(layout, null, 2) + projectSource.slice(declaration.init.end);
  }

  // packages/manifold/project-files.js
  var TYPES = {
    mjs: "text/javascript",
    js: "text/javascript",
    ts: "text/typescript",
    json: "application/json",
    css: "text/css",
    txt: "text/plain",
    svg: "image/svg+xml",
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    webp: "image/webp",
    gif: "image/gif"
  };
  var BINARY = /* @__PURE__ */ new Set(["png", "jpg", "jpeg", "webp", "gif"]);
  function utf8Bytes(value) {
    let bytes = 0;
    for (const character of value) {
      const code = character.codePointAt(0);
      bytes += code < 128 ? 1 : code < 2048 ? 2 : code < 65536 ? 3 : 4;
    }
    return bytes;
  }
  function projectFilePath(path) {
    if (typeof path !== "string" || !/^\/(?:[A-Za-z0-9_-]+\/)*[A-Za-z0-9_.-]+$/.test(path) || path.includes("/./") || path.includes("/../") || path.split("/").slice(1).some((segment) => segment.startsWith(".") || segment.endsWith(".")))
      throw new Error("Use an absolute project path without traversal");
    return path;
  }
  function validateProjectFiles(entries = []) {
    if (!Array.isArray(entries)) throw new Error("Expected project files");
    const seen = /* @__PURE__ */ new Set();
    return entries.map((entry) => {
      const path = projectFilePath(entry?.path);
      if (path === "/project.mjs" || path === "/presentation.mjs" || path === "/composition.json" || seen.has(path))
        throw new Error(`Reserved or duplicate project file: ${path}`);
      seen.add(path);
      const extension = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
      const mediaType = TYPES[extension];
      if (!mediaType || entry.mediaType !== mediaType) throw new Error(`Unsupported project file type: ${path}`);
      const encoding = BINARY.has(extension) ? "base64" : "utf8";
      if (entry.encoding !== encoding || typeof entry.content !== "string") throw new Error(`Invalid file encoding: ${path}`);
      if (encoding === "base64" && !/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(entry.content))
        throw new Error(`Invalid base64 asset: ${path}`);
      return { path, mediaType, encoding, content: entry.content };
    });
  }
  function projectFileManifest(files, source14, presentation) {
    const size = utf8Bytes;
    return [
      { path: "/project.mjs", mediaType: "text/javascript", bytes: size(source14), virtual: true },
      ...presentation ? [{ path: "/presentation.mjs", mediaType: "text/javascript", bytes: size(presentation), virtual: true }] : [],
      ...files.map(({ path, mediaType, encoding, content }) => ({ path, mediaType, bytes: encoding === "base64" ? content.length * 3 / 4 - (content.endsWith("==") ? 2 : content.endsWith("=") ? 1 : 0) : size(content) }))
    ];
  }

  // packages/manifold/graph.js
  var graph_exports = {};
  __export(graph_exports, {
    GraphContractError: () => GraphContractError,
    GraphWorkspace: () => GraphWorkspace,
    LiveGraphSession: () => LiveGraphSession,
    MAX_PARTIALS: () => MAX_PARTIALS,
    MAX_TEMPORAL_FRAMES: () => MAX_TEMPORAL_FRAMES,
    NodeHandle: () => NodeHandle,
    PARTIAL_TARGET_TYPES: () => PARTIAL_TARGET_TYPES,
    ParameterRef: () => ParameterRef,
    adsr: () => adsr,
    allpass: () => allpass,
    attenuverterBias: () => attenuverterBias,
    audioFm: () => audioFm,
    audioSwitch: () => audioSwitch,
    audioSync: () => audioSync,
    bitCrusher: () => bitCrusher,
    chooseMainVoice: () => chooseMainVoice,
    chorus: () => chorus,
    clock: () => clock,
    comb: () => comb,
    compressor: () => compressor,
    constant: () => constant,
    controlInput: () => controlInput,
    controlValue: () => controlValue,
    createGraphWorkspace: () => createGraphWorkspace,
    createLiveGraphSession: () => createLiveGraphSession,
    crossfader: () => crossfader,
    cvCompare: () => cvCompare,
    cvConvert: () => cvConvert,
    cvCurve: () => cvCurve,
    cvFeedback: () => cvFeedback,
    cvMath: () => cvMath,
    cvMix: () => cvMix,
    cvRange: () => cvRange,
    cvSelect: () => cvSelect,
    decodeSampleAsset: () => decodeSampleAsset,
    defineNetwork: () => defineNetwork,
    distortion: () => distortion,
    edgeDetector: () => edgeDetector,
    effectSlotLegacy: () => effectSlotLegacy,
    encodeSampleAsset: () => encodeSampleAsset,
    envelopeControl: () => envelopeControl,
    envelopeFollower: () => envelopeFollower,
    eq8: () => eq8,
    extendedOscillator: () => extendedOscillator,
    fftSpectrum: () => fftSpectrum,
    fixedGain: () => fixedGain,
    formantFilter: () => formantFilter,
    forwardCommitScheduler: () => forwardCommitScheduler,
    frequencyShift: () => frequencyShift,
    gain: () => gain,
    getPrimitive: () => getPrimitive,
    granulator: () => granulator,
    inputRaw: () => inputRaw,
    inputSidechain: () => inputSidechain,
    keytrack: () => keytrack,
    legacyFilter: () => legacyFilter,
    lfo: () => lfo,
    limiter: () => limiter,
    linearBlend: () => linearBlend,
    linkClock: () => linkClock,
    listPrimitives: () => listPrimitives,
    loopCapture: () => loopCapture,
    loopLayer: () => loopLayer,
    lowerDevice: () => lowerDevice,
    mainVoiceBank: () => mainVoiceBank,
    midSide: () => midSide,
    midiArpeggiator: () => midiArpeggiator,
    midiBend: () => midiBend,
    midiCc: () => midiCc,
    midiInput: () => midiInput,
    midiNoteFilter: () => midiNoteFilter,
    midiScaleQuantizer: () => midiScaleQuantizer,
    midiTranspose: () => midiTranspose,
    midiVelocityMapper: () => midiVelocityMapper,
    mixer: () => mixer,
    mixer9: () => mixer9,
    modulatedGain: () => modulatedGain,
    modulatedSvf: () => modulatedSvf,
    multitapDelay: () => multitapDelay,
    musicalQuantizer: () => musicalQuantizer,
    noise: () => noise,
    oscillator: () => oscillator,
    oscillatorPreviewCurves: () => oscillatorPreviewCurves,
    output: () => output,
    parameterValue: () => parameterValue,
    partialDrive: () => partialDrive,
    partialMorph: () => partialMorph,
    partialSet: () => partialSet,
    partialShape: () => partialShape,
    phaseVocoder: () => phaseVocoder,
    phaser: () => phaser,
    phraseGain: () => phraseGain,
    pitchMotion: () => pitchMotion,
    pitchShifter: () => pitchShifter,
    playbackGate: () => playbackGate,
    pulseOscillator: () => pulseOscillator,
    ramp: () => ramp,
    recordModePolicy: () => recordModePolicy,
    recordState: () => recordState,
    resonator: () => resonator,
    retrospectiveCapture: () => retrospectiveCapture,
    reverb: () => reverb,
    reverseDelay: () => reverseDelay,
    ringModulator: () => ringModulator,
    sampleHold: () => sampleHold,
    sampleInstrument: () => sampleInstrument,
    sampleRegion: () => sampleRegion,
    shimmer: () => shimmer,
    signalAnalysis: () => signalAnalysis,
    sineBank: () => sineBank,
    slewAudio: () => slewAudio,
    slewControl: () => slewControl,
    spectrumAnalyzer: () => spectrumAnalyzer,
    stereoDelay: () => stereoDelay,
    stereoWidener: () => stereoWidener,
    stutter: () => stutter,
    sum2: () => sum2,
    svf: () => svf,
    tempoInference: () => tempoInference,
    temporalResynth: () => temporalResynth,
    threeBandEq: () => threeBandEq,
    transientShaper: () => transientShaper,
    transportState: () => transportState,
    validateHostAssignments: () => validateHostAssignments,
    validateHostBindings: () => validateHostBindings,
    validateIoLayout: () => validateIoLayout,
    validateNamedInstances: () => validateNamedInstances,
    validateParameterEndpoints: () => validateParameterEndpoints,
    validatePartialTarget: () => validatePartialTarget,
    validateProjectControls: () => validateProjectControls,
    voiceAllocator: () => voiceAllocator,
    voiceSynth: () => voiceSynth,
    waveShaper: () => waveShaper
  });

  // packages/manifold/catalog.generated.js
  var PORT_CATALOG = {
    "adsr": {
      "args": {},
      "code": 12,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        },
        {
          "name": "level",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0.05,
          "discrete": false,
          "id": 0,
          "max": 5,
          "min": 1e-3
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 1,
          "max": 5,
          "min": 1e-3
        },
        {
          "default": 0.7,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 3,
          "max": 10,
          "min": 1e-3
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 1e6,
          "min": 0
        }
      ]
    },
    "allpass": {
      "args": {
        "a": 10
      },
      "code": 94,
      "configuration": {
        "maxDelayMs": {
          "argument": "a",
          "default": 10,
          "max": 2e3,
          "min": 0.1
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 2,
          "discrete": false,
          "id": 0,
          "max": 2e3,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 0.999,
          "min": -0.999
        }
      ]
    },
    "attenuverter-bias": {
      "args": {
        "a": 1,
        "b": 0
      },
      "code": 31,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": -1
        }
      ]
    },
    "audio-fm": {
      "args": {},
      "code": 71,
      "configuration": {},
      "inputs": [
        {
          "name": "carrier",
          "signal": "audio"
        },
        {
          "name": "modulator",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "audio-switch": {
      "args": {
        "a": 0
      },
      "code": 87,
      "configuration": {
        "select": {
          "argument": "a",
          "default": 0,
          "max": 1,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "in-1",
          "signal": "audio"
        },
        {
          "name": "in-2",
          "signal": "audio"
        },
        {
          "name": "select",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        }
      ]
    },
    "audio-sync": {
      "args": {},
      "code": 72,
      "configuration": {},
      "inputs": [
        {
          "name": "carrier",
          "signal": "audio"
        },
        {
          "name": "modulator",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "bit-crusher": {
      "args": {},
      "code": 44,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "sidechain",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 8,
          "discrete": false,
          "id": 0,
          "max": 16,
          "min": 2
        },
        {
          "default": 4,
          "discrete": false,
          "id": 1,
          "max": 64,
          "min": 1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.8,
          "discrete": false,
          "id": 3,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 2,
          "min": 0
        }
      ]
    },
    "chorus": {
      "args": {
        "a": 0.6,
        "b": 0.45
      },
      "code": 35,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.6,
          "discrete": false,
          "id": 0,
          "max": 10,
          "min": 0.05
        },
        {
          "default": 0.45,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 3,
          "discrete": true,
          "id": 2,
          "max": 4,
          "min": 1
        },
        {
          "default": 0.7,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.1,
          "discrete": false,
          "id": 4,
          "max": 0.95,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 6,
          "max": 1,
          "min": 0
        }
      ]
    },
    "clock": {
      "args": {
        "a": 120,
        "b": 2
      },
      "code": 89,
      "configuration": {
        "division": {
          "argument": "b",
          "default": 2,
          "max": 9,
          "min": 0
        },
        "tempo": {
          "argument": "a",
          "default": 120,
          "max": 300,
          "min": 20
        }
      },
      "inputs": [
        {
          "name": "reset",
          "signal": "control"
        },
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "phase",
          "signal": "control"
        },
        {
          "name": "tick",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 120,
          "discrete": false,
          "id": 0,
          "max": 300,
          "min": 20
        },
        {
          "default": 2,
          "discrete": true,
          "id": 1,
          "max": 9,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 3,
          "max": 0.95,
          "min": 0.05
        }
      ]
    },
    "comb": {
      "args": {
        "a": 50
      },
      "code": 93,
      "configuration": {
        "maxDelayMs": {
          "argument": "a",
          "default": 50,
          "max": 2e3,
          "min": 0.1
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 2,
          "discrete": false,
          "id": 0,
          "max": 2e3,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 4,
          "min": -4
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 4,
          "min": -4
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 0.999,
          "min": -0.999
        }
      ]
    },
    "compressor": {
      "args": {
        "a": -12,
        "b": 4
      },
      "code": 24,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": -12,
          "discrete": false,
          "id": 0,
          "max": 0,
          "min": -60
        },
        {
          "default": 4,
          "discrete": false,
          "id": 1,
          "max": 100,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 5,
          "max": 40,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 10,
          "max": 1,
          "min": 0
        }
      ]
    },
    "constant": {
      "args": {
        "a": 0
      },
      "code": 2,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": -1
        }
      ]
    },
    "control-input": {
      "args": {},
      "code": 107,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1e6,
          "min": -1e6
        },
        {
          "default": 5,
          "discrete": false,
          "id": 1,
          "max": 500,
          "min": 0
        }
      ]
    },
    "control-value": {
      "args": {
        "a": 0
      },
      "code": 82,
      "configuration": {
        "value": {
          "argument": "a",
          "default": 0,
          "max": 1e6,
          "min": -1e6
        }
      },
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1e6,
          "min": -1e6
        }
      ]
    },
    "crossfader": {
      "args": {
        "a": 0,
        "b": 1
      },
      "code": 8,
      "configuration": {},
      "inputs": [
        {
          "name": "a",
          "signal": "audio"
        },
        {
          "name": "b",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": -1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "cv-compare": {
      "args": {},
      "code": 68,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "trig",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": -1
        },
        {
          "default": 0.05,
          "discrete": false,
          "id": 2,
          "max": 0.5,
          "min": 0
        }
      ]
    },
    "cv-convert": {
      "args": {
        "a": 0
      },
      "code": 88,
      "configuration": {
        "mode": {
          "argument": "a",
          "default": 0,
          "max": 9,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 9,
          "min": 0
        }
      ]
    },
    "cv-curve": {
      "args": {
        "a": 0,
        "b": 1
      },
      "code": 85,
      "configuration": {
        "amount": {
          "argument": "b",
          "default": 1,
          "max": 1,
          "min": 0
        },
        "shape": {
          "argument": "a",
          "default": 0,
          "max": 4,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 4,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "cv-feedback": {
      "args": {},
      "code": 97,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": []
    },
    "cv-math": {
      "args": {
        "a": 0,
        "b": 0
      },
      "code": 84,
      "configuration": {
        "constant": {
          "argument": "b",
          "default": 0,
          "max": 1e6,
          "min": -1e6
        },
        "operation": {
          "argument": "a",
          "default": 0,
          "max": 7,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "a",
          "signal": "control"
        },
        {
          "name": "b",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 7,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1e6,
          "min": -1e6
        }
      ]
    },
    "cv-mix": {
      "args": {
        "a": 1,
        "b": 0.5
      },
      "code": 33,
      "configuration": {},
      "inputs": [
        {
          "name": "in-1",
          "signal": "control"
        },
        {
          "name": "in-2",
          "signal": "control"
        },
        {
          "name": "in-3",
          "signal": "control"
        },
        {
          "name": "in-4",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": -1
        }
      ]
    },
    "cv-range": {
      "args": {},
      "code": 69,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "cv-select": {
      "args": {
        "a": 0
      },
      "code": 86,
      "configuration": {
        "select": {
          "argument": "a",
          "default": 0,
          "max": 3,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "in-1",
          "signal": "control"
        },
        {
          "name": "in-2",
          "signal": "control"
        },
        {
          "name": "in-3",
          "signal": "control"
        },
        {
          "name": "in-4",
          "signal": "control"
        },
        {
          "name": "select",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 3,
          "min": 0
        }
      ]
    },
    "distortion": {
      "args": {
        "a": 4,
        "b": 0.7
      },
      "code": 17,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 4,
          "discrete": false,
          "id": 0,
          "max": 30,
          "min": 1
        },
        {
          "default": 0.7,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.8,
          "discrete": false,
          "id": 2,
          "max": 2,
          "min": 0
        }
      ]
    },
    "edge-detector": {
      "args": {
        "a": 0.5,
        "b": 0
      },
      "code": 91,
      "configuration": {
        "holdMs": {
          "argument": "b",
          "default": 0,
          "max": 1e3,
          "min": 0
        },
        "threshold": {
          "argument": "a",
          "default": 0.5,
          "max": 1,
          "min": -1
        }
      },
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "rise",
          "signal": "control"
        },
        {
          "name": "fall",
          "signal": "control"
        },
        {
          "name": "state",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1e3,
          "min": 0
        }
      ]
    },
    "effect-slot-legacy": {
      "args": {
        "a": 0,
        "b": 0
      },
      "code": 52,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 20,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.6,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 6,
          "max": 1,
          "min": 0
        }
      ]
    },
    "envelope-control": {
      "args": {
        "a": 10,
        "b": 120
      },
      "code": 23,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 10,
          "discrete": false,
          "id": 0,
          "max": 500,
          "min": 0.01
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 5e3,
          "min": 0.1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 16,
          "min": 0.01
        },
        {
          "default": 80,
          "discrete": false,
          "id": 3,
          "max": 4e3,
          "min": 5
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 2,
          "min": 0
        }
      ]
    },
    "envelope-follower": {
      "args": {
        "a": 10,
        "b": 120
      },
      "code": 22,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 10,
          "discrete": false,
          "id": 0,
          "max": 500,
          "min": 0.01
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 5e3,
          "min": 0.1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 16,
          "min": 0.01
        },
        {
          "default": 80,
          "discrete": false,
          "id": 3,
          "max": 4e3,
          "min": 5
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 2,
          "min": 0
        }
      ]
    },
    "eq8": {
      "args": {},
      "code": 36,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        },
        {
          "name": "parameter:16",
          "parameter": 16,
          "signal": "control"
        },
        {
          "name": "parameter:17",
          "parameter": 17,
          "signal": "control"
        },
        {
          "name": "parameter:18",
          "parameter": 18,
          "signal": "control"
        },
        {
          "name": "parameter:19",
          "parameter": 19,
          "signal": "control"
        },
        {
          "name": "parameter:20",
          "parameter": 20,
          "signal": "control"
        },
        {
          "name": "parameter:21",
          "parameter": 21,
          "signal": "control"
        },
        {
          "name": "parameter:22",
          "parameter": 22,
          "signal": "control"
        },
        {
          "name": "parameter:23",
          "parameter": 23,
          "signal": "control"
        },
        {
          "name": "parameter:24",
          "parameter": 24,
          "signal": "control"
        },
        {
          "name": "parameter:25",
          "parameter": 25,
          "signal": "control"
        },
        {
          "name": "parameter:26",
          "parameter": 26,
          "signal": "control"
        },
        {
          "name": "parameter:27",
          "parameter": 27,
          "signal": "control"
        },
        {
          "name": "parameter:28",
          "parameter": 28,
          "signal": "control"
        },
        {
          "name": "parameter:29",
          "parameter": 29,
          "signal": "control"
        },
        {
          "name": "parameter:30",
          "parameter": 30,
          "signal": "control"
        },
        {
          "name": "parameter:31",
          "parameter": 31,
          "signal": "control"
        },
        {
          "name": "parameter:32",
          "parameter": 32,
          "signal": "control"
        },
        {
          "name": "parameter:33",
          "parameter": 33,
          "signal": "control"
        },
        {
          "name": "parameter:34",
          "parameter": 34,
          "signal": "control"
        },
        {
          "name": "parameter:35",
          "parameter": 35,
          "signal": "control"
        },
        {
          "name": "parameter:36",
          "parameter": 36,
          "signal": "control"
        },
        {
          "name": "parameter:37",
          "parameter": 37,
          "signal": "control"
        },
        {
          "name": "parameter:38",
          "parameter": 38,
          "signal": "control"
        },
        {
          "name": "parameter:39",
          "parameter": 39,
          "signal": "control"
        },
        {
          "name": "parameter:40",
          "parameter": 40,
          "signal": "control"
        },
        {
          "name": "parameter:41",
          "parameter": 41,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 1,
          "max": 6,
          "min": 0
        },
        {
          "default": 60,
          "discrete": false,
          "id": 2,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 6,
          "max": 6,
          "min": 0
        },
        {
          "default": 120,
          "discrete": false,
          "id": 7,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 8,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 9,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 10,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 11,
          "max": 6,
          "min": 0
        },
        {
          "default": 250,
          "discrete": false,
          "id": 12,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 13,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 14,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 15,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 16,
          "max": 6,
          "min": 0
        },
        {
          "default": 500,
          "discrete": false,
          "id": 17,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 18,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 19,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 20,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 21,
          "max": 6,
          "min": 0
        },
        {
          "default": 1e3,
          "discrete": false,
          "id": 22,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 23,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 24,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 25,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 26,
          "max": 6,
          "min": 0
        },
        {
          "default": 2500,
          "discrete": false,
          "id": 27,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 28,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 29,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 30,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 31,
          "max": 6,
          "min": 0
        },
        {
          "default": 6e3,
          "discrete": false,
          "id": 32,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 33,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 34,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 35,
          "max": 1,
          "min": 0
        },
        {
          "default": 2,
          "discrete": true,
          "id": 36,
          "max": 6,
          "min": 0
        },
        {
          "default": 12e3,
          "discrete": false,
          "id": 37,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 38,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 39,
          "max": 24,
          "min": 0.1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 40,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 41,
          "max": 1,
          "min": 0
        }
      ]
    },
    "extended-oscillator": {
      "args": {
        "a": 220,
        "b": 0
      },
      "code": 73,
      "configuration": {},
      "inputs": [
        {
          "name": "sync",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        },
        {
          "name": "parameter:16",
          "parameter": 16,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": true,
          "id": 0,
          "max": 7,
          "min": 0
        },
        {
          "default": 220,
          "discrete": false,
          "id": 1,
          "max": 16e3,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 4,
          "max": 0.99,
          "min": 0.01
        },
        {
          "default": 0,
          "discrete": false,
          "id": 5,
          "max": 20,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 6,
          "max": 3,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": -1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 9,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 10,
          "max": 8,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 11,
          "max": 100,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 12,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 13,
          "max": 1,
          "min": 0
        },
        {
          "default": 8,
          "discrete": false,
          "id": 14,
          "max": 32,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 15,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 16,
          "max": 1,
          "min": 0
        }
      ]
    },
    "fft-spectrum": {
      "args": {
        "a": 0.45,
        "b": -72
      },
      "code": 28,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.45,
          "discrete": false,
          "id": 0,
          "max": 0.99,
          "min": 0
        },
        {
          "default": -72,
          "discrete": false,
          "id": 1,
          "max": -24,
          "min": -96
        }
      ]
    },
    "fixed-gain": {
      "args": {
        "a": 4
      },
      "code": 67,
      "configuration": {
        "gain": {
          "argument": "a",
          "default": 4,
          "max": 4,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": []
    },
    "formant-filter": {
      "args": {},
      "code": 46,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 4,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 12,
          "min": -12
        },
        {
          "default": 6,
          "discrete": false,
          "id": 2,
          "max": 20,
          "min": 1
        },
        {
          "default": 1.2,
          "discrete": false,
          "id": 3,
          "max": 8,
          "min": 0.5
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        }
      ]
    },
    "forward-commit-scheduler": {
      "args": {},
      "code": 81,
      "configuration": {},
      "inputs": [
        {
          "name": "arm",
          "signal": "control"
        },
        {
          "name": "clear",
          "signal": "control"
        },
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "armed",
          "signal": "control"
        },
        {
          "name": "fire",
          "signal": "control"
        },
        {
          "name": "progress",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 120,
          "discrete": false,
          "id": 0,
          "max": 300,
          "min": 20
        }
      ]
    },
    "frequency-shift": {
      "args": {},
      "code": 95,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 5e3,
          "min": -5e3
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "gain": {
      "args": {
        "a": 0.7
      },
      "code": 3,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.7,
          "discrete": false,
          "id": 0,
          "max": 8,
          "min": 0
        }
      ]
    },
    "granulator": {
      "args": {},
      "code": 51,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 80,
          "discrete": false,
          "id": 0,
          "max": 500,
          "min": 1
        },
        {
          "default": 20,
          "discrete": false,
          "id": 1,
          "max": 100,
          "min": 1
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 24,
          "min": -24
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 6,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 7,
          "max": 4,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 8,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 9,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 10,
          "max": 1,
          "min": 0
        }
      ]
    },
    "input.raw": {
      "args": {},
      "code": 0,
      "configuration": {},
      "inputs": [],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": []
    },
    "input.sidechain": {
      "args": {},
      "code": 65,
      "configuration": {},
      "inputs": [],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": []
    },
    "keytrack": {
      "args": {},
      "code": 103,
      "configuration": {},
      "inputs": [
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "frequency",
          "signal": "control"
        },
        {
          "name": "ratio",
          "signal": "control"
        },
        {
          "name": "semitones",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 60,
          "discrete": false,
          "id": 0,
          "max": 127,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 2,
          "min": 0
        }
      ]
    },
    "legacy-filter": {
      "args": {},
      "code": 39,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1400,
          "discrete": false,
          "id": 0,
          "max": 18e3,
          "min": 20
        },
        {
          "default": 0.1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "lfo": {
      "args": {
        "a": 2
      },
      "code": 14,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        },
        {
          "name": "inv",
          "signal": "control"
        },
        {
          "name": "uni",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 2,
          "discrete": false,
          "id": 1,
          "max": 20,
          "min": 0.05
        }
      ]
    },
    "limiter": {
      "args": {
        "a": -1,
        "b": 60
      },
      "code": 25,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": -1,
          "discrete": false,
          "id": 0,
          "max": 0,
          "min": -24
        },
        {
          "default": 60,
          "discrete": false,
          "id": 1,
          "max": 500,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 18,
          "min": 0
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        }
      ]
    },
    "linear-blend": {
      "args": {
        "a": 0.5
      },
      "code": 5,
      "configuration": {},
      "inputs": [
        {
          "name": "a",
          "signal": "audio"
        },
        {
          "name": "b",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        }
      ]
    },
    "link-clock": {
      "args": {},
      "code": 108,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "phase",
          "signal": "control"
        },
        {
          "name": "beat",
          "signal": "control"
        },
        {
          "name": "bar",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "playing",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 4,
          "discrete": true,
          "id": 0,
          "max": 16,
          "min": 1
        }
      ]
    },
    "loop-capture": {
      "args": {
        "a": 2,
        "b": 1
      },
      "code": 20,
      "configuration": {
        "capacitySeconds": {
          "argument": "a",
          "default": 2,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 2,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 6,
          "max": 1,
          "min": 0
        }
      ]
    },
    "loop-layer": {
      "args": {
        "a": 30
      },
      "code": 74,
      "configuration": {
        "capacitySeconds": {
          "argument": "a",
          "default": 30,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "commit",
          "signal": "control"
        },
        {
          "name": "play",
          "signal": "control"
        },
        {
          "name": "stop",
          "signal": "control"
        },
        {
          "name": "clear",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        },
        {
          "name": "position",
          "signal": "control"
        },
        {
          "name": "bars",
          "signal": "control"
        },
        {
          "name": "playing",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 120,
          "discrete": false,
          "id": 0,
          "max": 300,
          "min": 20
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 4,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 6,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        }
      ]
    },
    "main-voice-bank": {
      "args": {
        "a": 9
      },
      "code": 64,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        },
        {
          "name": "parameter:16",
          "parameter": 16,
          "signal": "control"
        },
        {
          "name": "parameter:17",
          "parameter": 17,
          "signal": "control"
        },
        {
          "name": "parameter:18",
          "parameter": 18,
          "signal": "control"
        },
        {
          "name": "parameter:19",
          "parameter": 19,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 4,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": -1
        },
        {
          "default": 60,
          "discrete": false,
          "id": 2,
          "max": 84,
          "min": 36
        },
        {
          "default": 2,
          "discrete": true,
          "id": 3,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 4,
          "max": 24,
          "min": -24
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 6,
          "max": 5,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 9,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 10,
          "max": 1,
          "min": 0
        },
        {
          "default": 5e-3,
          "discrete": false,
          "id": 11,
          "max": 0.5,
          "min": 1e-3
        },
        {
          "default": 0.08,
          "discrete": false,
          "id": 12,
          "max": 1,
          "min": 1e-3
        },
        {
          "default": 0.8,
          "discrete": false,
          "id": 13,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.16,
          "discrete": false,
          "id": 14,
          "max": 2,
          "min": 1e-3
        },
        {
          "default": 1,
          "discrete": false,
          "id": 15,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 16,
          "max": 4,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": false,
          "id": 17,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 18,
          "max": 0.6,
          "min": 0.05
        },
        {
          "default": 0,
          "discrete": true,
          "id": 19,
          "max": 1,
          "min": 0
        }
      ]
    },
    "mid-side": {
      "args": {
        "a": 0,
        "b": 1
      },
      "code": 83,
      "configuration": {
        "mode": {
          "argument": "a",
          "default": 0,
          "max": 1,
          "min": 0
        },
        "width": {
          "argument": "b",
          "default": 1,
          "max": 2,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 2,
          "min": 0
        }
      ]
    },
    "midi-arpeggiator": {
      "args": {
        "a": 8,
        "b": 0
      },
      "code": 59,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": [
        {
          "default": 8,
          "discrete": false,
          "id": 0,
          "max": 20,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 3,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 4,
          "min": 1
        },
        {
          "default": 0.6,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0.05
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        }
      ]
    },
    "midi-bend": {
      "args": {},
      "code": 106,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 16,
          "discrete": true,
          "id": 0,
          "max": 16,
          "min": 0
        },
        {
          "default": 5,
          "discrete": false,
          "id": 1,
          "max": 500,
          "min": 0
        }
      ]
    },
    "midi-cc": {
      "args": {},
      "code": 105,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": true,
          "id": 0,
          "max": 127,
          "min": 0
        },
        {
          "default": 16,
          "discrete": true,
          "id": 1,
          "max": 16,
          "min": 0
        },
        {
          "default": 5,
          "discrete": false,
          "id": 2,
          "max": 500,
          "min": 0
        }
      ]
    },
    "midi-input": {
      "args": {},
      "code": 54,
      "configuration": {},
      "inputs": [],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": []
    },
    "midi-note-filter": {
      "args": {
        "a": 36,
        "b": 96
      },
      "code": 56,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": [
        {
          "default": 36,
          "discrete": true,
          "id": 0,
          "max": 127,
          "min": 0
        },
        {
          "default": 96,
          "discrete": true,
          "id": 1,
          "max": 127,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "midi-scale-quantizer": {
      "args": {
        "a": 0,
        "b": 1
      },
      "code": 57,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 11,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 1,
          "max": 6,
          "min": 1
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 3,
          "min": 1
        }
      ]
    },
    "midi-transpose": {
      "args": {
        "a": 0
      },
      "code": 55,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 24,
          "min": -24
        }
      ]
    },
    "midi-velocity-mapper": {
      "args": {
        "a": 1,
        "b": 0
      },
      "code": 58,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "midi"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": -1
        }
      ]
    },
    "mixer": {
      "args": {
        "a": 32,
        "b": 1
      },
      "code": 9,
      "configuration": {
        "inputs": {
          "argument": "a",
          "default": 32,
          "min": 1
        }
      },
      "inputs": [
        {
          "name": "in-1",
          "signal": "audio"
        },
        {
          "name": "in-2",
          "signal": "audio"
        },
        {
          "name": "in-3",
          "signal": "audio"
        },
        {
          "name": "in-4",
          "signal": "audio"
        },
        {
          "name": "in-5",
          "signal": "audio"
        },
        {
          "name": "in-6",
          "signal": "audio"
        },
        {
          "name": "in-7",
          "signal": "audio"
        },
        {
          "name": "in-8",
          "signal": "audio"
        },
        {
          "name": "in-9",
          "signal": "audio"
        },
        {
          "name": "in-10",
          "signal": "audio"
        },
        {
          "name": "in-11",
          "signal": "audio"
        },
        {
          "name": "in-12",
          "signal": "audio"
        },
        {
          "name": "in-13",
          "signal": "audio"
        },
        {
          "name": "in-14",
          "signal": "audio"
        },
        {
          "name": "in-15",
          "signal": "audio"
        },
        {
          "name": "in-16",
          "signal": "audio"
        },
        {
          "name": "in-17",
          "signal": "audio"
        },
        {
          "name": "in-18",
          "signal": "audio"
        },
        {
          "name": "in-19",
          "signal": "audio"
        },
        {
          "name": "in-20",
          "signal": "audio"
        },
        {
          "name": "in-21",
          "signal": "audio"
        },
        {
          "name": "in-22",
          "signal": "audio"
        },
        {
          "name": "in-23",
          "signal": "audio"
        },
        {
          "name": "in-24",
          "signal": "audio"
        },
        {
          "name": "in-25",
          "signal": "audio"
        },
        {
          "name": "in-26",
          "signal": "audio"
        },
        {
          "name": "in-27",
          "signal": "audio"
        },
        {
          "name": "in-28",
          "signal": "audio"
        },
        {
          "name": "in-29",
          "signal": "audio"
        },
        {
          "name": "in-30",
          "signal": "audio"
        },
        {
          "name": "in-31",
          "signal": "audio"
        },
        {
          "name": "in-32",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        },
        {
          "name": "parameter:16",
          "parameter": 16,
          "signal": "control"
        },
        {
          "name": "parameter:17",
          "parameter": 17,
          "signal": "control"
        },
        {
          "name": "parameter:18",
          "parameter": 18,
          "signal": "control"
        },
        {
          "name": "parameter:19",
          "parameter": 19,
          "signal": "control"
        },
        {
          "name": "parameter:20",
          "parameter": 20,
          "signal": "control"
        },
        {
          "name": "parameter:21",
          "parameter": 21,
          "signal": "control"
        },
        {
          "name": "parameter:22",
          "parameter": 22,
          "signal": "control"
        },
        {
          "name": "parameter:23",
          "parameter": 23,
          "signal": "control"
        },
        {
          "name": "parameter:24",
          "parameter": 24,
          "signal": "control"
        },
        {
          "name": "parameter:25",
          "parameter": 25,
          "signal": "control"
        },
        {
          "name": "parameter:26",
          "parameter": 26,
          "signal": "control"
        },
        {
          "name": "parameter:27",
          "parameter": 27,
          "signal": "control"
        },
        {
          "name": "parameter:28",
          "parameter": 28,
          "signal": "control"
        },
        {
          "name": "parameter:29",
          "parameter": 29,
          "signal": "control"
        },
        {
          "name": "parameter:30",
          "parameter": 30,
          "signal": "control"
        },
        {
          "name": "parameter:31",
          "parameter": 31,
          "signal": "control"
        },
        {
          "name": "parameter:32",
          "parameter": 32,
          "signal": "control"
        },
        {
          "name": "parameter:33",
          "parameter": 33,
          "signal": "control"
        },
        {
          "name": "parameter:34",
          "parameter": 34,
          "signal": "control"
        },
        {
          "name": "parameter:35",
          "parameter": 35,
          "signal": "control"
        },
        {
          "name": "parameter:36",
          "parameter": 36,
          "signal": "control"
        },
        {
          "name": "parameter:37",
          "parameter": 37,
          "signal": "control"
        },
        {
          "name": "parameter:38",
          "parameter": 38,
          "signal": "control"
        },
        {
          "name": "parameter:39",
          "parameter": 39,
          "signal": "control"
        },
        {
          "name": "parameter:40",
          "parameter": 40,
          "signal": "control"
        },
        {
          "name": "parameter:41",
          "parameter": 41,
          "signal": "control"
        },
        {
          "name": "parameter:42",
          "parameter": 42,
          "signal": "control"
        },
        {
          "name": "parameter:43",
          "parameter": 43,
          "signal": "control"
        },
        {
          "name": "parameter:44",
          "parameter": 44,
          "signal": "control"
        },
        {
          "name": "parameter:45",
          "parameter": 45,
          "signal": "control"
        },
        {
          "name": "parameter:46",
          "parameter": 46,
          "signal": "control"
        },
        {
          "name": "parameter:47",
          "parameter": 47,
          "signal": "control"
        },
        {
          "name": "parameter:48",
          "parameter": 48,
          "signal": "control"
        },
        {
          "name": "parameter:49",
          "parameter": 49,
          "signal": "control"
        },
        {
          "name": "parameter:50",
          "parameter": 50,
          "signal": "control"
        },
        {
          "name": "parameter:51",
          "parameter": 51,
          "signal": "control"
        },
        {
          "name": "parameter:52",
          "parameter": 52,
          "signal": "control"
        },
        {
          "name": "parameter:53",
          "parameter": 53,
          "signal": "control"
        },
        {
          "name": "parameter:54",
          "parameter": 54,
          "signal": "control"
        },
        {
          "name": "parameter:55",
          "parameter": 55,
          "signal": "control"
        },
        {
          "name": "parameter:56",
          "parameter": 56,
          "signal": "control"
        },
        {
          "name": "parameter:57",
          "parameter": 57,
          "signal": "control"
        },
        {
          "name": "parameter:58",
          "parameter": 58,
          "signal": "control"
        },
        {
          "name": "parameter:59",
          "parameter": 59,
          "signal": "control"
        },
        {
          "name": "parameter:60",
          "parameter": 60,
          "signal": "control"
        },
        {
          "name": "parameter:61",
          "parameter": 61,
          "signal": "control"
        },
        {
          "name": "parameter:62",
          "parameter": 62,
          "signal": "control"
        },
        {
          "name": "parameter:63",
          "parameter": 63,
          "signal": "control"
        },
        {
          "name": "parameter:64",
          "parameter": 64,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 5,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 6,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 7,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 8,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 9,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 10,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 11,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 12,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 13,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 14,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 15,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 16,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 17,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 18,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 19,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 20,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 21,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 22,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 23,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 24,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 25,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 26,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 27,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 28,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 29,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 30,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 31,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 32,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 33,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 34,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 35,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 36,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 37,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 38,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 39,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 40,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 41,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 42,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 43,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 44,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 45,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 46,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 47,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 48,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 49,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 50,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 51,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 52,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 53,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 54,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 55,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 56,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 57,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 58,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 59,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 60,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 61,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 62,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 63,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 64,
          "max": 1,
          "min": -1
        }
      ]
    },
    "mixer9": {
      "args": {
        "a": 9,
        "b": 1
      },
      "code": 9,
      "configuration": {},
      "inputs": [
        {
          "name": "in-1",
          "signal": "audio"
        },
        {
          "name": "in-2",
          "signal": "audio"
        },
        {
          "name": "in-3",
          "signal": "audio"
        },
        {
          "name": "in-4",
          "signal": "audio"
        },
        {
          "name": "in-5",
          "signal": "audio"
        },
        {
          "name": "in-6",
          "signal": "audio"
        },
        {
          "name": "in-7",
          "signal": "audio"
        },
        {
          "name": "in-8",
          "signal": "audio"
        },
        {
          "name": "in-9",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:33",
          "parameter": 33,
          "signal": "control"
        },
        {
          "name": "parameter:34",
          "parameter": 34,
          "signal": "control"
        },
        {
          "name": "parameter:35",
          "parameter": 35,
          "signal": "control"
        },
        {
          "name": "parameter:36",
          "parameter": 36,
          "signal": "control"
        },
        {
          "name": "parameter:37",
          "parameter": 37,
          "signal": "control"
        },
        {
          "name": "parameter:38",
          "parameter": 38,
          "signal": "control"
        },
        {
          "name": "parameter:39",
          "parameter": 39,
          "signal": "control"
        },
        {
          "name": "parameter:40",
          "parameter": 40,
          "signal": "control"
        },
        {
          "name": "parameter:41",
          "parameter": 41,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 2,
          "min": 0
        }
      ]
    },
    "modulated-gain": {
      "args": {
        "a": 0.5,
        "b": 0.4
      },
      "code": 15,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 1,
          "max": 2,
          "min": -2
        }
      ]
    },
    "modulated-svf": {
      "args": {
        "a": 2e3
      },
      "code": 16,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 3,
          "min": 0
        },
        {
          "default": 3200,
          "discrete": false,
          "id": 1,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0.75,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0.1
        },
        {
          "default": 2e3,
          "discrete": false,
          "id": 3,
          "max": 2e4,
          "min": 0
        }
      ]
    },
    "multitap-delay": {
      "args": {},
      "code": 41,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        },
        {
          "name": "parameter:16",
          "parameter": 16,
          "signal": "control"
        },
        {
          "name": "parameter:17",
          "parameter": 17,
          "signal": "control"
        },
        {
          "name": "parameter:18",
          "parameter": 18,
          "signal": "control"
        },
        {
          "name": "parameter:19",
          "parameter": 19,
          "signal": "control"
        },
        {
          "name": "parameter:20",
          "parameter": 20,
          "signal": "control"
        },
        {
          "name": "parameter:21",
          "parameter": 21,
          "signal": "control"
        },
        {
          "name": "parameter:22",
          "parameter": 22,
          "signal": "control"
        },
        {
          "name": "parameter:23",
          "parameter": 23,
          "signal": "control"
        },
        {
          "name": "parameter:24",
          "parameter": 24,
          "signal": "control"
        },
        {
          "name": "parameter:25",
          "parameter": 25,
          "signal": "control"
        },
        {
          "name": "parameter:26",
          "parameter": 26,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 4,
          "discrete": true,
          "id": 0,
          "max": 8,
          "min": 1
        },
        {
          "default": 0.3,
          "discrete": false,
          "id": 1,
          "max": 0.95,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 120,
          "discrete": false,
          "id": 3,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": -0.5,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": -1
        },
        {
          "default": 240,
          "discrete": false,
          "id": 6,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.25,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": -1
        },
        {
          "default": 360,
          "discrete": false,
          "id": 9,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.16666666666666666,
          "discrete": false,
          "id": 10,
          "max": 1,
          "min": 0
        },
        {
          "default": -0.5,
          "discrete": false,
          "id": 11,
          "max": 1,
          "min": -1
        },
        {
          "default": 480,
          "discrete": false,
          "id": 12,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.125,
          "discrete": false,
          "id": 13,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 14,
          "max": 1,
          "min": -1
        },
        {
          "default": 600,
          "discrete": false,
          "id": 15,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.1,
          "discrete": false,
          "id": 16,
          "max": 1,
          "min": 0
        },
        {
          "default": -0.5,
          "discrete": false,
          "id": 17,
          "max": 1,
          "min": -1
        },
        {
          "default": 720,
          "discrete": false,
          "id": 18,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.08333333333333333,
          "discrete": false,
          "id": 19,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 20,
          "max": 1,
          "min": -1
        },
        {
          "default": 840,
          "discrete": false,
          "id": 21,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.07142857142857142,
          "discrete": false,
          "id": 22,
          "max": 1,
          "min": 0
        },
        {
          "default": -0.5,
          "discrete": false,
          "id": 23,
          "max": 1,
          "min": -1
        },
        {
          "default": 960,
          "discrete": false,
          "id": 24,
          "max": 3e3,
          "min": 1
        },
        {
          "default": 0.0625,
          "discrete": false,
          "id": 25,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 26,
          "max": 1,
          "min": -1
        }
      ]
    },
    "musical-quantizer": {
      "args": {},
      "code": 79,
      "configuration": {},
      "inputs": [
        {
          "name": "frames",
          "signal": "control"
        },
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "frames",
          "signal": "control"
        },
        {
          "name": "bars",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 31,
          "discrete": true,
          "id": 0,
          "max": 127,
          "min": 1
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 300,
          "min": 20
        }
      ]
    },
    "noise": {
      "args": {
        "a": 0.08,
        "b": 0.5
      },
      "code": 13,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.08,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "oscillator": {
      "args": {
        "a": 220,
        "b": 0.4
      },
      "code": 11,
      "configuration": {},
      "inputs": [
        {
          "name": "sync",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 4,
          "min": 0
        },
        {
          "default": 220,
          "discrete": false,
          "id": 1,
          "max": 16e3,
          "min": 20
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "output": {
      "args": {},
      "code": 7,
      "configuration": {},
      "inputs": [
        {
          "name": "in",
          "signal": "audio"
        }
      ],
      "outputs": [],
      "parameters": []
    },
    "partial-drive": {
      "args": {},
      "code": 100,
      "configuration": {},
      "inputs": [
        {
          "name": "partials",
          "signal": "partials"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "partials"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": true,
          "id": 0,
          "max": 7,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        }
      ]
    },
    "partial-morph": {
      "args": {},
      "code": 101,
      "configuration": {},
      "inputs": [
        {
          "name": "a",
          "signal": "partials"
        },
        {
          "name": "b",
          "signal": "partials"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "partials"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 2,
          "min": 0
        }
      ]
    },
    "partial-set": {
      "args": {},
      "code": 98,
      "configuration": {},
      "inputs": [],
      "outputs": [
        {
          "name": "out",
          "signal": "partials"
        }
      ],
      "parameters": []
    },
    "partial-shape": {
      "args": {},
      "code": 99,
      "configuration": {},
      "inputs": [
        {
          "name": "partials",
          "signal": "partials"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "partials"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "phase-vocoder": {
      "args": {},
      "code": 62,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 4,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 11,
          "discrete": true,
          "id": 4,
          "max": 12,
          "min": 9
        }
      ]
    },
    "phaser": {
      "args": {
        "a": 0.4,
        "b": 0.7
      },
      "code": 34,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.4,
          "discrete": false,
          "id": 0,
          "max": 10,
          "min": 0.1
        },
        {
          "default": 0.7,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 6,
          "discrete": true,
          "id": 2,
          "max": 12,
          "min": 6
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 3,
          "max": 0.95,
          "min": -0.95
        },
        {
          "default": 90,
          "discrete": false,
          "id": 4,
          "max": 180,
          "min": 0
        }
      ]
    },
    "phrase-gain": {
      "args": {
        "a": 1,
        "b": 0.2
      },
      "code": 63,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 1,
          "max": 0.6,
          "min": 0.05
        }
      ]
    },
    "pitch-motion": {
      "args": {},
      "code": 104,
      "configuration": {},
      "inputs": [
        {
          "name": "frequency",
          "signal": "control"
        },
        {
          "name": "speed",
          "signal": "control"
        },
        {
          "name": "position",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "frequency",
          "signal": "control"
        },
        {
          "name": "speed",
          "signal": "control"
        },
        {
          "name": "sync",
          "signal": "control"
        },
        {
          "name": "retrigger",
          "signal": "control"
        },
        {
          "name": "play",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": -1
        }
      ]
    },
    "pitch-shifter": {
      "args": {},
      "code": 49,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 24,
          "min": -24
        },
        {
          "default": 80,
          "discrete": false,
          "id": 1,
          "max": 200,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 0.95,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        }
      ]
    },
    "playback-gate": {
      "args": {},
      "code": 75,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "playing",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 1,
          "min": 0
        }
      ]
    },
    "pulse-oscillator": {
      "args": {
        "a": 220,
        "b": 0.4
      },
      "code": 70,
      "configuration": {},
      "inputs": [
        {
          "name": "sync",
          "signal": "audio"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 220,
          "discrete": false,
          "id": 1,
          "max": 16e3,
          "min": 20
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.25,
          "discrete": false,
          "id": 4,
          "max": 0.99,
          "min": 0.01
        }
      ]
    },
    "ramp": {
      "args": {
        "a": 1e3,
        "b": 0
      },
      "code": 90,
      "configuration": {
        "durationMs": {
          "argument": "a",
          "default": 1e3,
          "max": 6e5,
          "min": 1
        },
        "mode": {
          "argument": "b",
          "default": 0,
          "max": 2,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "trigger",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        },
        {
          "name": "done",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 1e3,
          "discrete": false,
          "id": 0,
          "max": 6e5,
          "min": 1
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 2,
          "min": 0
        }
      ]
    },
    "record-mode-policy": {
      "args": {},
      "code": 78,
      "configuration": {},
      "inputs": [
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "retrospective",
          "signal": "control"
        },
        {
          "name": "forward",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 3,
          "min": 0
        }
      ]
    },
    "record-state": {
      "args": {},
      "code": 77,
      "configuration": {},
      "inputs": [
        {
          "name": "record",
          "signal": "control"
        },
        {
          "name": "stop",
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "recording",
          "signal": "control"
        },
        {
          "name": "recorded",
          "signal": "control"
        },
        {
          "name": "take",
          "signal": "control"
        }
      ],
      "parameters": []
    },
    "resonator": {
      "args": {},
      "code": 60,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 4,
          "min": 0
        },
        {
          "default": 1e3,
          "discrete": false,
          "id": 1,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 10,
          "discrete": false,
          "id": 2,
          "max": 500,
          "min": 0.01
        }
      ]
    },
    "retrospective-capture": {
      "args": {
        "a": 30,
        "b": 0
      },
      "code": 66,
      "configuration": {
        "capacitySeconds": {
          "argument": "a",
          "default": 30,
          "min": 0
        }
      },
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": []
    },
    "reverb": {
      "args": {},
      "code": 40,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.33,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.4,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        }
      ]
    },
    "reverse-delay": {
      "args": {},
      "code": 47,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 420,
          "discrete": false,
          "id": 0,
          "max": 2e3,
          "min": 50
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 400,
          "min": 20
        },
        {
          "default": 0.35,
          "discrete": false,
          "id": 2,
          "max": 0.95,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        }
      ]
    },
    "ring-modulator": {
      "args": {},
      "code": 42,
      "configuration": {},
      "inputs": [
        {
          "name": "carrier",
          "signal": "audio"
        },
        {
          "name": "modulator",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 180,
          "discrete": false,
          "id": 0,
          "max": 8e3,
          "min": 0.1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 180,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        }
      ]
    },
    "sample-hold": {
      "args": {
        "a": 0
      },
      "code": 32,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "trigger",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 2,
          "min": 0
        }
      ]
    },
    "sample-instrument": {
      "args": {},
      "code": 27,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 60,
          "discrete": false,
          "id": 0,
          "max": 84,
          "min": 36
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.25,
          "discrete": false,
          "id": 2,
          "max": 0.5,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 2,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 6,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.08,
          "discrete": false,
          "id": 9,
          "max": 0.5,
          "min": 0
        },
        {
          "default": 0.01,
          "discrete": false,
          "id": 10,
          "max": 0.2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 11,
          "max": 4,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 12,
          "max": 100,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 13,
          "max": 1,
          "min": 0
        }
      ]
    },
    "sample-region": {
      "args": {},
      "code": 26,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "trigger",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        },
        {
          "name": "position",
          "signal": "control"
        },
        {
          "name": "playing",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 2,
          "min": 0.25
        },
        {
          "default": 0,
          "discrete": true,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.08,
          "discrete": false,
          "id": 8,
          "max": 0.5,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 9,
          "max": 8,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 10,
          "max": 100,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 11,
          "max": 1,
          "min": 0
        }
      ]
    },
    "shimmer": {
      "args": {},
      "code": 50,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.6,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 12,
          "discrete": false,
          "id": 1,
          "max": 12,
          "min": -12
        },
        {
          "default": 0.65,
          "discrete": false,
          "id": 2,
          "max": 0.99,
          "min": 0
        },
        {
          "default": 0.45,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.25,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 6e3,
          "discrete": false,
          "id": 5,
          "max": 12e3,
          "min": 100
        }
      ]
    },
    "signal-analysis": {
      "args": {},
      "code": 92,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "rms",
          "signal": "control"
        },
        {
          "name": "peak",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "clarity",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 50,
          "discrete": false,
          "id": 0,
          "max": 2e3,
          "min": 1
        },
        {
          "default": 300,
          "discrete": false,
          "id": 1,
          "max": 5e3,
          "min": 1
        },
        {
          "default": 60,
          "discrete": false,
          "id": 2,
          "max": 5e3,
          "min": 20
        },
        {
          "default": 2e3,
          "discrete": false,
          "id": 3,
          "max": 8e3,
          "min": 20
        }
      ]
    },
    "sine-bank": {
      "args": {},
      "code": 61,
      "configuration": {},
      "inputs": [
        {
          "name": "sync",
          "signal": "audio"
        },
        {
          "name": "partials",
          "signal": "partials"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 440,
          "discrete": false,
          "id": 0,
          "max": 2e4,
          "min": 1
        },
        {
          "default": 0.8,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": true,
          "id": 4,
          "max": 8,
          "min": 1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 5,
          "max": 100,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 6,
          "max": 20,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 7,
          "max": 3,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": -1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 9,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 10,
          "max": 1,
          "min": 0
        }
      ]
    },
    "slew-audio": {
      "args": {
        "a": 64,
        "b": 64
      },
      "code": 29,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 64,
          "discrete": false,
          "id": 0,
          "max": 96e3,
          "min": 1
        },
        {
          "default": 64,
          "discrete": false,
          "id": 1,
          "max": 96e3,
          "min": 1
        }
      ]
    },
    "slew-control": {
      "args": {
        "a": 16,
        "b": 16
      },
      "code": 30,
      "configuration": {},
      "inputs": [
        {
          "name": "cv",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 16,
          "discrete": false,
          "id": 0,
          "max": 1024,
          "min": 1
        },
        {
          "default": 16,
          "discrete": false,
          "id": 1,
          "max": 1024,
          "min": 1
        }
      ]
    },
    "spectrum-analyzer": {
      "args": {
        "a": 1,
        "b": 0.85
      },
      "code": 21,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 8,
          "min": 0.1
        },
        {
          "default": 0.85,
          "discrete": false,
          "id": 1,
          "max": 0.999,
          "min": 0
        },
        {
          "default": -72,
          "discrete": false,
          "id": 2,
          "max": -12,
          "min": -96
        }
      ]
    },
    "stereo-delay": {
      "args": {
        "a": 250,
        "b": 375
      },
      "code": 18,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        },
        {
          "name": "parameter:9",
          "parameter": 9,
          "signal": "control"
        },
        {
          "name": "parameter:10",
          "parameter": 10,
          "signal": "control"
        },
        {
          "name": "parameter:11",
          "parameter": 11,
          "signal": "control"
        },
        {
          "name": "parameter:12",
          "parameter": 12,
          "signal": "control"
        },
        {
          "name": "parameter:13",
          "parameter": 13,
          "signal": "control"
        },
        {
          "name": "parameter:14",
          "parameter": 14,
          "signal": "control"
        },
        {
          "name": "parameter:15",
          "parameter": 15,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 250,
          "discrete": false,
          "id": 0,
          "max": 5e3,
          "min": 1
        },
        {
          "default": 375,
          "discrete": false,
          "id": 1,
          "max": 5e3,
          "min": 1
        },
        {
          "default": 0.3,
          "discrete": false,
          "id": 2,
          "max": 1.2,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 4e3,
          "discrete": false,
          "id": 5,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 8,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 9,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 10,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 11,
          "max": 1,
          "min": 0
        },
        {
          "default": 0,
          "discrete": true,
          "id": 12,
          "max": 1,
          "min": 0
        },
        {
          "default": 3,
          "discrete": true,
          "id": 13,
          "max": 10,
          "min": 0
        },
        {
          "default": 6,
          "discrete": true,
          "id": 14,
          "max": 10,
          "min": 0
        },
        {
          "default": 120,
          "discrete": false,
          "id": 15,
          "max": 300,
          "min": 20
        }
      ]
    },
    "stereo-widener": {
      "args": {},
      "code": 38,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 1,
          "discrete": false,
          "id": 0,
          "max": 2,
          "min": 0
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 500,
          "min": 20
        },
        {
          "default": 1,
          "discrete": true,
          "id": 2,
          "max": 1,
          "min": 0
        }
      ]
    },
    "stutter": {
      "args": {},
      "code": 48,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 8,
          "min": 0.125
        },
        {
          "default": 0.8,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.3,
          "discrete": false,
          "id": 2,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.2,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.5,
          "discrete": false,
          "id": 4,
          "max": 1,
          "min": 0
        },
        {
          "default": 255,
          "discrete": true,
          "id": 5,
          "max": 255,
          "min": 0
        },
        {
          "default": 120,
          "discrete": false,
          "id": 6,
          "max": 300,
          "min": 20
        },
        {
          "default": 1,
          "discrete": false,
          "id": 7,
          "max": 1,
          "min": 0
        }
      ]
    },
    "sum2": {
      "args": {
        "a": 1,
        "b": 1
      },
      "code": 4,
      "configuration": {},
      "inputs": [
        {
          "name": "a",
          "signal": "audio"
        },
        {
          "name": "b",
          "signal": "audio"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": []
    },
    "svf": {
      "args": {},
      "code": 6,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 3,
          "min": 0
        },
        {
          "default": 3200,
          "discrete": false,
          "id": 1,
          "max": 2e4,
          "min": 20
        },
        {
          "default": 0.75,
          "discrete": false,
          "id": 2,
          "max": 2,
          "min": 0.1
        }
      ]
    },
    "tempo-inference": {
      "args": {},
      "code": 80,
      "configuration": {},
      "inputs": [
        {
          "name": "take",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "tempo",
          "signal": "control"
        },
        {
          "name": "bars",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 120,
          "discrete": false,
          "id": 0,
          "max": 300,
          "min": 20
        }
      ]
    },
    "temporal-resynth": {
      "args": {},
      "code": 102,
      "configuration": {},
      "inputs": [
        {
          "name": "position",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "partials"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 1,
          "max": 2,
          "min": 0
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 64,
          "min": 0
        }
      ]
    },
    "three-band-eq": {
      "args": {},
      "code": 45,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        },
        {
          "name": "parameter:8",
          "parameter": 8,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": false,
          "id": 0,
          "max": 24,
          "min": -24
        },
        {
          "default": 120,
          "discrete": false,
          "id": 1,
          "max": 400,
          "min": 20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 24,
          "min": -24
        },
        {
          "default": 1e3,
          "discrete": false,
          "id": 3,
          "max": 8e3,
          "min": 120
        },
        {
          "default": 0.7,
          "discrete": false,
          "id": 4,
          "max": 12,
          "min": 0.2
        },
        {
          "default": 0,
          "discrete": false,
          "id": 5,
          "max": 24,
          "min": -24
        },
        {
          "default": 8e3,
          "discrete": false,
          "id": 6,
          "max": 16e3,
          "min": 2e3
        },
        {
          "default": 0,
          "discrete": false,
          "id": 7,
          "max": 24,
          "min": -24
        },
        {
          "default": 1,
          "discrete": false,
          "id": 8,
          "max": 1,
          "min": 0
        }
      ]
    },
    "transient-shaper": {
      "args": {},
      "code": 43,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0.5,
          "discrete": false,
          "id": 0,
          "max": 1,
          "min": -1
        },
        {
          "default": 0,
          "discrete": false,
          "id": 1,
          "max": 1,
          "min": -1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 2,
          "max": 4,
          "min": 0.1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        }
      ]
    },
    "transport-state": {
      "args": {},
      "code": 76,
      "configuration": {},
      "inputs": [
        {
          "name": "play",
          "signal": "control"
        },
        {
          "name": "pause",
          "signal": "control"
        },
        {
          "name": "stop",
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "playing",
          "signal": "control"
        },
        {
          "name": "state",
          "signal": "control"
        },
        {
          "name": "reset",
          "signal": "control"
        }
      ],
      "parameters": []
    },
    "voice-allocator": {
      "args": {
        "a": 8
      },
      "code": 96,
      "configuration": {
        "voices": {
          "argument": "a",
          "default": 8,
          "min": 1
        }
      },
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "level-1",
          "signal": "control"
        },
        {
          "name": "level-2",
          "signal": "control"
        },
        {
          "name": "level-3",
          "signal": "control"
        },
        {
          "name": "level-4",
          "signal": "control"
        },
        {
          "name": "level-5",
          "signal": "control"
        },
        {
          "name": "level-6",
          "signal": "control"
        },
        {
          "name": "level-7",
          "signal": "control"
        },
        {
          "name": "level-8",
          "signal": "control"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        },
        {
          "name": "gate",
          "signal": "control"
        },
        {
          "name": "note",
          "signal": "control"
        },
        {
          "name": "pitch",
          "signal": "control"
        },
        {
          "name": "velocity",
          "signal": "control"
        }
      ],
      "parameters": [
        {
          "default": 2,
          "discrete": false,
          "id": 0,
          "max": 48,
          "min": 0
        }
      ]
    },
    "voice-synth": {
      "args": {},
      "code": 10,
      "configuration": {},
      "inputs": [
        {
          "name": "midi",
          "signal": "midi"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 3,
          "min": 0
        },
        {
          "default": 0.01,
          "discrete": false,
          "id": 1,
          "max": 2,
          "min": 1e-3
        },
        {
          "default": 0.12,
          "discrete": false,
          "id": 2,
          "max": 2,
          "min": 1e-3
        },
        {
          "default": 0.65,
          "discrete": false,
          "id": 3,
          "max": 1,
          "min": 0
        },
        {
          "default": 0.18,
          "discrete": false,
          "id": 4,
          "max": 3,
          "min": 1e-3
        },
        {
          "default": 0.25,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": 0
        }
      ]
    },
    "wave-shaper": {
      "args": {},
      "code": 37,
      "configuration": {},
      "inputs": [
        {
          "name": "audio",
          "signal": "audio"
        },
        {
          "name": "parameter:0",
          "parameter": 0,
          "signal": "control"
        },
        {
          "name": "parameter:1",
          "parameter": 1,
          "signal": "control"
        },
        {
          "name": "parameter:2",
          "parameter": 2,
          "signal": "control"
        },
        {
          "name": "parameter:3",
          "parameter": 3,
          "signal": "control"
        },
        {
          "name": "parameter:4",
          "parameter": 4,
          "signal": "control"
        },
        {
          "name": "parameter:5",
          "parameter": 5,
          "signal": "control"
        },
        {
          "name": "parameter:6",
          "parameter": 6,
          "signal": "control"
        },
        {
          "name": "parameter:7",
          "parameter": 7,
          "signal": "control"
        }
      ],
      "outputs": [
        {
          "name": "out",
          "signal": "audio"
        }
      ],
      "parameters": [
        {
          "default": 0,
          "discrete": true,
          "id": 0,
          "max": 6,
          "min": 0
        },
        {
          "default": 12,
          "discrete": false,
          "id": 1,
          "max": 40,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 2,
          "max": 20,
          "min": -20
        },
        {
          "default": 0,
          "discrete": false,
          "id": 3,
          "max": 2e4,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 4,
          "max": 2e4,
          "min": 0
        },
        {
          "default": 0,
          "discrete": false,
          "id": 5,
          "max": 1,
          "min": -1
        },
        {
          "default": 1,
          "discrete": false,
          "id": 6,
          "max": 1,
          "min": 0
        },
        {
          "default": 2,
          "discrete": true,
          "id": 7,
          "max": 4,
          "min": 1
        }
      ]
    }
  };

  // packages/manifold/node-metadata.js
  var NODE_METADATA = {
    "input.sidechain": {
      category: "Sources & voices",
      description: "Reads an auxiliary host audio input for sidechain processing."
    },
    oscillator: {
      category: "Sources & voices",
      description: "Generates basic pitched waveforms with frequency and level control."
    },
    "extended-oscillator": {
      category: "Sources & voices",
      description: "Generates pitched audio with unison, sync, shaping and additive modes."
    },
    "pulse-oscillator": {
      category: "Sources & voices",
      description: "Generates a pitched pulse wave with adjustable width."
    },
    noise: {
      category: "Sources & voices",
      description: "Generates colored noise as an audio source."
    },
    "midi-input": {
      category: "MIDI",
      description: "Receives host MIDI notes and sends them along MIDI connections."
    },
    "voice-synth": {
      category: "Sources & voices",
      description: "Renders a playable synth voice from note events."
    },
    "sample-instrument": {
      category: "Sources & voices",
      description: "Plays a prepared sample instrument from note events."
    },
    "sample-region": {
      category: "Sources & voices",
      description: "Plays an addressed region of prepared sample audio."
    },
    "sine-bank": {
      category: "Sources & voices",
      description: "Plays an authored partial set as a bank of sines with unison, detune, spread, drive and sync; a single sine until partials are authored."
    },
    "main-voice-bank": {
      category: "Sources & voices",
      description: "Combines the voices used by the authored Main instrument."
    },
    adsr: {
      category: "Modulation & CV",
      description: "Generates a control envelope with attack, decay, sustain and release."
    },
    lfo: {
      category: "Modulation & CV",
      description: "Generates a repeating low frequency modulation signal."
    },
    "modulated-gain": {
      category: "Modulation & CV",
      description: "Applies gain controlled by an incoming CV signal."
    },
    "slew-control": {
      category: "Modulation & CV",
      description: "Smooths changes in a control signal over time."
    },
    "attenuverter-bias": {
      category: "Modulation & CV",
      description: "Scales, inverts and offsets a control signal."
    },
    "sample-hold": {
      category: "Modulation & CV",
      description: "Samples or tracks a control signal on trigger events."
    },
    "cv-mix": {
      category: "Modulation & CV",
      description: "Blends control signals together."
    },
    "cv-compare": {
      category: "Modulation & CV",
      description: "Compares control signals and emits the result."
    },
    "cv-range": {
      category: "Modulation & CV",
      description: "Maps a control signal into a chosen range."
    },
    "control-value": {
      category: "Modulation & CV",
      description: "Emits a constant control value, for triggers, gates and numbers."
    },
    "cv-math": {
      category: "Modulation & CV",
      description: "Adds, subtracts, multiplies, divides, limits or averages two control signals."
    },
    "cv-curve": {
      category: "Modulation & CV",
      description: "Reshapes a control signal with exponential, logarithmic, S or inverted curves."
    },
    "cv-select": {
      category: "Modulation & CV",
      description: "Routes one of four control inputs to the output."
    },
    "cv-convert": {
      category: "Modulation & CV",
      description: "Converts control values between dB, linear, MIDI note, Hz, semitones, ratio, ms and polarity."
    },
    clock: {
      category: "Modulation & CV",
      description: "A tempo clock with a phase ramp, a tick trigger and a gate per musical division."
    },
    ramp: {
      category: "Modulation & CV",
      description: "A triggered 0 to 1 ramp over a duration; one-shot, looping or free-running."
    },
    "edge-detector": {
      category: "Modulation & CV",
      description: "Turns threshold crossings into rise and fall triggers and a state gate."
    },
    "signal-analysis": {
      category: "Sound analysis",
      description: "Reports RMS, peak, pitch and pitch clarity of audio as control signals."
    },
    "mid-side": {
      category: "Mix & routing",
      description: "Encodes stereo to mid/side with width, or decodes mid/side back to stereo."
    },
    "audio-switch": {
      category: "Mix & routing",
      description: "Selects one of two audio inputs with a click-free crossfade."
    },
    comb: {
      category: "Filters & EQ",
      description: "Comb filter with feedforward and feedback delay paths."
    },
    allpass: {
      category: "Filters & EQ",
      description: "Schroeder allpass: phase dispersion without changing level."
    },
    "frequency-shift": {
      category: "Shape & FX",
      description: "Shifts every frequency by a fixed number of hertz with a dry/wet mix."
    },
    "cv-feedback": {
      category: "Modulation & CV",
      description: "One-block control delay exempt from graph ordering: the explicit way to feed a value back upstream, such as an envelope level into a voice allocator."
    },
    "partial-set": {
      category: "Partials",
      description: "An authored partial set (frequency, amplitude, phase, decay rows around a fundamental) published on a partials port."
    },
    "partial-shape": {
      category: "Partials",
      description: "Spectral stretch and tilt of a partial set, with optional ratio normalisation; Main's Add shaping as a node."
    },
    "partial-drive": {
      category: "Partials",
      description: "Re-weights the first eight partials by a classic waveform's harmonic series."
    },
    "partial-morph": {
      category: "Partials",
      description: "Morphs between two partial sets by position, depth and curve; an unplugged side passes the other through."
    },
    "temporal-resynth": {
      category: "Partials",
      description: "A table of partial frames (targets 0..N) swept by a position input with smoothing, contrast and speed; Main's temporal resynthesis driven by any playhead."
    },
    "midi-cc": {
      category: "Modulation & CV",
      description: "One MIDI controller number (any or one channel) as a smoothed 0\u20131 control signal."
    },
    "midi-bend": {
      category: "Modulation & CV",
      description: "The MIDI pitch wheel as a smoothed \u22121\u20131 control signal."
    },
    "control-input": {
      category: "Network & clock",
      description: "A control value any host route can set: OSC or UDP/TCP messages addressed to this node's path, scripts, or the knob. Smoothed."
    },
    "link-clock": {
      category: "Network & clock",
      description: "The host's Ableton Link session as phase, beat and bar ticks, a gate, tempo and play state, run at audio rate between snapshots."
    },
    keytrack: {
      category: "Modulation & CV",
      description: "Main's keytrack: a voice frequency becomes a wave frequency, a sample speed ratio and a semitone offset by mode (wave, sample, both) around a root note."
    },
    "pitch-motion": {
      category: "Modulation & CV",
      description: "Main's FM/Sync motion: modulates a sample speed and a wave frequency against each other, or retriggers the sample at the wave frequency; frequency, speed, sync, retrigger and play outputs."
    },
    "voice-allocator": {
      category: "Sources & voices",
      description: "Owns polyphonic notes: MIDI in, a gate, note, pitch and velocity control lane per voice out; feed each envelope level back so releasing voices are stolen last."
    },
    "loop-layer": {
      category: "Looping",
      description: "Captures audio continuously and plays a committed loop with speed, direction, overdub and seek."
    },
    "playback-gate": {
      category: "Looping",
      description: "Passes audio while a playing gate is high, with a short fade."
    },
    "transport-state": {
      category: "Looping",
      description: "Play, pause and stop triggers into a playing gate, a state value and a reset trigger."
    },
    "record-state": {
      category: "Looping",
      description: "Arms recording and reports the finished take length in frames."
    },
    "record-mode-policy": {
      category: "Looping",
      description: "Exposes a record mode as gates for tempo inference, retrospective commit and forward scheduling."
    },
    "musical-quantizer": {
      category: "Looping",
      description: "Snaps a take length to the nearest legal musical division at a tempo."
    },
    "tempo-inference": {
      category: "Looping",
      description: "Infers a tempo and bar count from a first take near a target tempo."
    },
    "forward-commit-scheduler": {
      category: "Looping",
      description: "Arms a commit of a bar count and fires it when that time has elapsed."
    },
    gain: {
      category: "Mix & routing",
      description: "Changes audio level with a live gain parameter."
    },
    "fixed-gain": {
      category: "Mix & routing",
      description: "Multiplies audio by a fixed gain factor."
    },
    sum2: {
      category: "Mix & routing",
      description: "Adds two audio signals together."
    },
    mixer9: {
      category: "Mix & routing",
      description: "Mixes up to nine audio inputs into one output."
    },
    mixer: {
      category: "Mix & routing",
      description: "Mixes multiple audio inputs with level and pan controls."
    },
    crossfader: {
      category: "Mix & routing",
      description: "Blends two audio sources with an equal power curve."
    },
    "stereo-widener": {
      category: "Mix & routing",
      description: "Adjusts the perceived width of a stereo signal."
    },
    "midi-transpose": {
      category: "MIDI",
      description: "Shifts incoming MIDI note pitches."
    },
    svf: {
      category: "Filters & EQ",
      description: "Filters audio with selectable modes, cutoff and resonance."
    },
    "modulated-svf": {
      category: "Filters & EQ",
      description: "Filters audio while CV moves the cutoff frequency."
    },
    "legacy-filter": {
      category: "Filters & EQ",
      description: "Runs the legacy filter response with cutoff and resonance."
    },
    eq8: {
      category: "Filters & EQ",
      description: "Shapes audio with eight configurable EQ bands."
    },
    "phase-vocoder": {
      category: "Time & spectral",
      description: "Shifts pitch or stretches time in the spectral domain."
    },
    granulator: {
      category: "Time & spectral",
      description: "Resynthesizes audio as overlapping grains."
    },
    "loop-capture": {
      category: "Time & spectral",
      description: "Records, plays and overdubs a live audio loop."
    },
    "retrospective-capture": {
      category: "Time & spectral",
      description: "Keeps a rolling audio history for later capture."
    },
    "wave-shaper": {
      category: "Shape & FX",
      description: "Transforms waveform shape with selectable curves and drive."
    },
    distortion: {
      category: "Shape & FX",
      description: "Adds nonlinear saturation with drive and wet mix controls."
    },
    "effect-slot-legacy": {
      category: "Shape & FX",
      description: "Hosts a selectable effect in the legacy Main FX slot."
    },
    "ring-modulator": {
      category: "Shape & FX",
      description: "Multiplies audio by a carrier to create sidebands."
    },
    "audio-fm": {
      category: "Shape & FX",
      description: "Uses an audio signal to modulate another signal's frequency."
    },
    "audio-sync": {
      category: "Shape & FX",
      description: "Synchronizes one audio oscillator to another signal."
    },
    "input.raw": {
      category: "Sources & voices",
      description: "Reads the audio supplied to the device by its host."
    },
    output: {
      category: "Mix & routing",
      description: "Sends the connected audio to the device output."
    },
    compressor: {
      category: "Dynamics",
      description: "Reduces audio above a threshold, with ratio, makeup gain and wet mix. Uses a fixed 10 ms attack and 100 ms release."
    },
    limiter: {
      category: "Dynamics",
      description: "Limits audio peaks to a threshold, with release, makeup gain and soft clipping."
    },
    "stereo-delay": {
      category: "Time & spectral",
      description: "Repeats left and right audio with independent timing, feedback, filtering and tempo sync."
    },
    phaser: {
      category: "Shape & FX",
      description: "Sweeps six or twelve all-pass stages to create moving notches in the sound."
    },
    chorus: {
      category: "Shape & FX",
      description: "Layers modulated delays to thicken audio, with voice count and stereo spread."
    },
    reverb: {
      category: "Time & spectral",
      description: "Adds a stereo room tail with size, damping and independent wet and dry levels."
    },
    "multitap-delay": {
      category: "Time & spectral",
      description: "Repeats audio through up to eight taps, each with its own time, gain and pan."
    },
    "transient-shaper": {
      category: "Dynamics",
      description: "Emphasizes or softens attacks and sustains without changing the input routing."
    },
    "bit-crusher": {
      category: "Shape & FX",
      description: "Reduces sample precision and rate, with optional XOR or gate processing."
    },
    "three-band-eq": {
      category: "Filters & EQ",
      description: "Shapes lows, mids and highs, with mid-band Q, output gain and wet mix."
    },
    "formant-filter": {
      category: "Filters & EQ",
      description: "Shapes audio with vowel resonances, pitch shift, resonance and drive."
    },
    resonator: {
      category: "Filters & EQ",
      description: "Emphasizes a tuned frequency with adjustable gain and resonance."
    },
    "reverse-delay": {
      category: "Time & spectral",
      description: "Replays overlapping sections of audio backwards, with feedback and wet mix."
    },
    stutter: {
      category: "Time & spectral",
      description: "Repeats short rhythmic fragments using a gate, probability and eight-step pattern."
    },
    "pitch-shifter": {
      category: "Time & spectral",
      description: "Shifts audio pitch using overlapping delay windows, with feedback and wet mix."
    },
    shimmer: {
      category: "Time & spectral",
      description: "Adds pitched, modulated delay feedback for a sustained shimmering tail."
    },
    "spectrum-analyzer": {
      category: "Sound analysis",
      description: "Passes audio through and measures eight frequency bands. Per-node graph meters are not yet available."
    },
    "fft-spectrum": {
      category: "Sound analysis",
      description: "Passes audio through and measures its FFT spectrum. Per-node graph meters are not yet available."
    },
    "envelope-follower": {
      category: "Sound analysis",
      description: "Passes audio through while measuring its level. Use Audio envelope when you need a connectable control output."
    },
    "envelope-control": {
      category: "Modulation & CV",
      description: "Turns audio level into a control signal, with attack, release and peak or RMS detection."
    },
    "midi-note-filter": {
      category: "MIDI",
      description: "Passes notes inside or outside a chosen pitch range while tracking held notes."
    },
    "midi-scale-quantizer": {
      category: "MIDI",
      description: "Moves incoming notes onto a musical scale with a chosen root and direction."
    },
    "midi-velocity-mapper": {
      category: "MIDI",
      description: "Reshapes note velocity with amount, curve and offset."
    },
    "midi-arpeggiator": {
      category: "MIDI",
      description: "Turns held notes into a repeating pattern with rate, direction, octaves and gate length."
    },
    constant: {
      category: "Sources & voices",
      description: "Produces a constant-valued audio signal for offsets and signal calculations."
    },
    "linear-blend": {
      category: "Mix & routing",
      description: "Crossfades linearly between two audio inputs."
    },
    "slew-audio": {
      category: "Shape & FX",
      description: "Smooths rising and falling audio samples independently."
    },
    "phrase-gain": {
      category: "Modulation & CV",
      description: "Shapes audio gain from a control envelope relative to a chosen reference level."
    }
  };

  // packages/manifold/additional-nodes.js
  var ADDITIONAL_NODES = {
    compressor: {
      label: "Compressor",
      parameters: [
        { id: 0, label: "Threshold (dB)" },
        { id: 1, label: "Ratio" },
        { id: 5, label: "Makeup (dB)" },
        { id: 10, label: "Wet mix" }
      ]
    },
    limiter: {
      label: "Limiter",
      parameters: [
        { id: 0, label: "Threshold (dB)" },
        { id: 1, label: "Release (ms)" },
        { id: 2, label: "Makeup (dB)" },
        { id: 3, label: "Soft clip" },
        { id: 4, label: "Wet mix" }
      ]
    },
    "stereo-delay": {
      label: "Stereo delay",
      parameters: [
        { id: 0, label: "Left time \xB7 ms" },
        { id: 1, label: "Right time \xB7 ms" },
        { id: 2, label: "Feedback" },
        { id: 3, label: "Crossfeed" },
        { id: 4, label: "Feedback lowpass", discrete: true, choices: ["Off", "On"] },
        { id: 5, label: "Filter cutoff (Hz)" },
        { id: 7, label: "Wet mix" },
        { id: 8, label: "Swap tap times", discrete: true, choices: ["Off", "On"] },
        { id: 9, label: "Stereo width" },
        { id: 10, label: "Freeze input", discrete: true, choices: ["Off", "On"] },
        { id: 11, label: "Ducking" },
        { id: 12, label: "Time mode", choices: ["Free", "Sync"], discrete: true },
        {
          id: 13,
          label: "Left division",
          choices: [
            "1/32",
            "1/16",
            "1/8",
            "1/4",
            "1/2",
            "1",
            "dotted 1/8",
            "dotted 1/4",
            "triplet 1/16",
            "triplet 1/8",
            "triplet 1/4"
          ],
          discrete: true
        },
        {
          id: 14,
          label: "Right division",
          choices: [
            "1/32",
            "1/16",
            "1/8",
            "1/4",
            "1/2",
            "1",
            "dotted 1/8",
            "dotted 1/4",
            "triplet 1/16",
            "triplet 1/8",
            "triplet 1/4"
          ],
          discrete: true
        },
        { id: 15, label: "Tempo \xB7 BPM" }
      ]
    },
    phaser: {
      label: "Phaser",
      parameters: [
        { id: 0, label: "Sweep rate" },
        { id: 1, label: "Depth" },
        {
          id: 2,
          label: "Stages",
          choices: ["6 stages", "12 stages"],
          choiceValues: [6, 12],
          discrete: true
        },
        { id: 3, label: "Feedback" },
        { id: 4, label: "Stereo spread" }
      ]
    },
    chorus: {
      label: "Chorus",
      parameters: [
        { id: 0, label: "Sweep rate" },
        { id: 1, label: "Depth" },
        { id: 2, label: "Voices", discrete: true },
        { id: 3, label: "Stereo spread" },
        { id: 4, label: "Feedback" },
        {
          id: 5,
          label: "LFO waveform",
          choices: ["Sine", "Triangle"],
          choiceValues: [0, 1],
          discrete: true
        },
        { id: 6, label: "Dry / wet" }
      ]
    },
    reverb: {
      label: "Reverb",
      parameters: [
        { id: 0, label: "Room size" },
        { id: 1, label: "Damping" },
        { id: 2, label: "Wet" },
        { id: 3, label: "Dry" },
        { id: 4, label: "Wet width" }
      ]
    },
    "multitap-delay": {
      label: "Multitap delay",
      parameters: [
        { id: 0, label: "Active taps", discrete: true },
        { id: 1, label: "Feedback" },
        { id: 2, label: "Wet mix" },
        { id: 3, label: "Tap 1 Time \xB7 ms" },
        { id: 4, label: "Tap 1 Gain" },
        { id: 5, label: "Tap 1 Pan" },
        { id: 6, label: "Tap 2 Time \xB7 ms" },
        { id: 7, label: "Tap 2 Gain" },
        { id: 8, label: "Tap 2 Pan" },
        { id: 9, label: "Tap 3 Time (ms)" },
        { id: 10, label: "Tap 3 Gain" },
        { id: 11, label: "Tap 3 Pan" },
        { id: 12, label: "Tap 4 Time (ms)" },
        { id: 13, label: "Tap 4 Gain" },
        { id: 14, label: "Tap 4 Pan" },
        { id: 15, label: "Tap 5 Time (ms)" },
        { id: 16, label: "Tap 5 Gain" },
        { id: 17, label: "Tap 5 Pan" },
        { id: 18, label: "Tap 6 Time (ms)" },
        { id: 19, label: "Tap 6 Gain" },
        { id: 20, label: "Tap 6 Pan" },
        { id: 21, label: "Tap 7 Time (ms)" },
        { id: 22, label: "Tap 7 Gain" },
        { id: 23, label: "Tap 7 Pan" },
        { id: 24, label: "Tap 8 Time (ms)" },
        { id: 25, label: "Tap 8 Gain" },
        { id: 26, label: "Tap 8 Pan" }
      ]
    },
    "transient-shaper": {
      label: "Transient shaper",
      parameters: [
        { id: 0, label: "Attack" },
        { id: 1, label: "Sustain" },
        { id: 2, label: "Sensitivity" },
        { id: 3, label: "Wet mix" }
      ]
    },
    "bit-crusher": {
      label: "Bit crusher",
      parameters: [
        { id: 0, label: "Bit depth" },
        { id: 1, label: "Sample hold" },
        { id: 2, label: "Wet mix" },
        { id: 3, label: "Output gain" },
        { id: 4, label: "Logic mode", choices: ["Normal", "XOR", "Gate"], discrete: true }
      ]
    },
    "three-band-eq": {
      label: "Three-band EQ",
      parameters: [
        { id: 0, label: "Low gain" },
        { id: 1, label: "Low frequency" },
        { id: 2, label: "Mid gain" },
        { id: 3, label: "Mid frequency" },
        { id: 4, label: "Mid Q" },
        { id: 5, label: "High gain" },
        { id: 6, label: "High frequency" },
        { id: 7, label: "Output trim" },
        { id: 8, label: "Wet mix" }
      ]
    },
    "formant-filter": {
      label: "Formant filter",
      parameters: [
        { id: 0, label: "Vowel position" },
        { id: 1, label: "Shift (semitones)" },
        { id: 2, label: "Resonance Q" },
        { id: 3, label: "Drive" },
        { id: 4, label: "Wet mix" }
      ]
    },
    resonator: {
      label: "Resonator",
      parameters: [
        { id: 0, label: "Gain" },
        { id: 1, label: "Frequency (Hz)" },
        { id: 2, label: "Q" }
      ]
    },
    "reverse-delay": {
      label: "Reverse delay",
      parameters: [
        { id: 0, label: "Delay time (ms)" },
        { id: 1, label: "Reverse window (ms)" },
        { id: 2, label: "Feedback" },
        { id: 3, label: "Wet mix" }
      ]
    },
    stutter: {
      label: "Stutter",
      parameters: [
        { id: 0, label: "Length" },
        { id: 1, label: "Gate" },
        { id: 2, label: "Filter decay" },
        { id: 3, label: "Pitch decay" },
        { id: 4, label: "Probability" },
        { id: 5, label: "Pattern mask", discrete: true },
        { id: 6, label: "Tempo" },
        { id: 7, label: "Wet mix" }
      ]
    },
    "pitch-shifter": {
      label: "Pitch shifter",
      parameters: [
        { id: 0, label: "Pitch (semitones)" },
        { id: 1, label: "Window (ms)" },
        { id: 2, label: "Feedback" },
        { id: 3, label: "Wet mix" }
      ]
    },
    shimmer: {
      label: "Shimmer",
      parameters: [
        { id: 0, label: "Delay size" },
        { id: 1, label: "Pitch" },
        { id: 2, label: "Feedback" },
        { id: 3, label: "Wet mix" },
        { id: 4, label: "Modulation" },
        { id: 5, label: "Feedback filter (Hz)" }
      ]
    },
    "spectrum-analyzer": {
      label: "Spectrum analyzer",
      parameters: [
        { id: 0, label: "Sensitivity" },
        { id: 1, label: "Smoothing" },
        { id: 2, label: "Floor (dB)" }
      ]
    },
    "fft-spectrum": {
      label: "FFT spectrum",
      parameters: [
        { id: 0, label: "Smoothing" },
        { id: 1, label: "Floor (dB)" }
      ]
    },
    "envelope-follower": {
      label: "Envelope follower",
      parameters: [
        { id: 0, label: "Attack (ms)" },
        { id: 1, label: "Release (ms)" },
        { id: 2, label: "Sensitivity" },
        { id: 3, label: "Highpass (Hz)" },
        { id: 4, label: "Detector", choices: ["Peak", "RMS", "Hybrid"], discrete: true }
      ]
    },
    "envelope-control": {
      label: "Audio envelope",
      parameters: [
        { id: 0, label: "Attack (ms)" },
        { id: 1, label: "Release (ms)" },
        { id: 2, label: "Sensitivity" },
        { id: 3, label: "Highpass (Hz)" },
        { id: 4, label: "Detector", choices: ["Peak", "RMS", "Hybrid"], discrete: true }
      ]
    },
    "midi-note-filter": {
      label: "MIDI note filter",
      parameters: [
        { id: 0, label: "Low note", discrete: true },
        { id: 1, label: "High note", discrete: true },
        {
          id: 2,
          label: "Pass range",
          choices: ["Inside", "Outside"],
          choiceValues: [0, 1],
          discrete: true
        }
      ]
    },
    "midi-scale-quantizer": {
      label: "MIDI scale quantizer",
      parameters: [
        {
          id: 0,
          label: "Root note",
          choices: ["C", "C\u266F", "D", "D\u266F", "E", "F", "F\u266F", "G", "G\u266F", "A", "A\u266F", "B"],
          choiceValues: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
          discrete: true
        },
        {
          id: 1,
          label: "Scale",
          choices: ["Major", "Minor", "Dorian", "Mixolydian", "Pentatonic", "Chromatic"],
          choiceValues: [1, 2, 3, 4, 5, 6],
          discrete: true
        },
        {
          id: 2,
          label: "Direction",
          choices: ["Nearest", "Up", "Down"],
          choiceValues: [1, 2, 3],
          discrete: true
        }
      ]
    },
    "midi-velocity-mapper": {
      label: "MIDI velocity mapper",
      parameters: [
        { id: 0, label: "Amount" },
        {
          id: 1,
          label: "Curve",
          choices: ["Linear", "Soft", "Hard"],
          choiceValues: [0, 1, 2],
          discrete: true
        },
        { id: 2, label: "Offset" }
      ]
    },
    "midi-arpeggiator": {
      label: "MIDI arpeggiator",
      parameters: [
        { id: 0, label: "Rate" },
        {
          id: 1,
          label: "Mode",
          choices: ["Up", "Down", "Ping-pong", "Random"],
          choiceValues: [0, 1, 2, 3],
          discrete: true
        },
        {
          id: 2,
          label: "Octaves",
          choices: ["1", "2", "3", "4"],
          choiceValues: [1, 2, 3, 4],
          discrete: true
        },
        { id: 3, label: "Gate length" },
        { id: 4, label: "Hold", choices: ["Off", "On"], choiceValues: [0, 1], discrete: true }
      ]
    },
    constant: {
      label: "Constant signal",
      parameters: [{ id: 0, label: "Value" }]
    },
    "linear-blend": {
      label: "Linear blend",
      parameters: [{ id: 0, label: "Mix" }]
    },
    "slew-audio": {
      label: "Audio slew",
      parameters: [
        { id: 0, label: "Rise samples" },
        { id: 1, label: "Fall samples" }
      ]
    },
    "phrase-gain": {
      label: "Phrase gain",
      parameters: [
        { id: 0, label: "Amount" },
        { id: 1, label: "Reference level" }
      ]
    }
  };

  // packages/manifold/parameter-names.js
  var PARAMETER_NAMES = {
    "adsr": {
      "0": "attack",
      "1": "decay",
      "2": "sustain",
      "3": "release",
      "4": "gate",
      "5": "retriggerSequence"
    },
    "gain": {
      "0": "level"
    },
    "distortion": {
      "0": "drive",
      "1": "wetMix",
      "2": "output"
    },
    "svf": {
      "0": "mode",
      "1": "cutoff",
      "2": "resonance"
    },
    "modulated-svf": {
      "0": "mode",
      "1": "cutoff",
      "2": "resonance",
      "3": "cvDepthHz"
    },
    "effect-slot-legacy": {
      "0": "effect",
      "1": "mix",
      "2": "p1",
      "3": "p2",
      "4": "p3",
      "5": "p4",
      "6": "p5"
    },
    "eq8": {
      "0": "band1Enabled",
      "1": "band1Curve",
      "2": "band1Frequency",
      "3": "band1GainDb",
      "4": "band1Q",
      "5": "band2Enabled",
      "6": "band2Curve",
      "7": "band2Frequency",
      "8": "band2GainDb",
      "9": "band2Q",
      "10": "band3Enabled",
      "11": "band3Curve",
      "12": "band3Frequency",
      "13": "band3GainDb",
      "14": "band3Q",
      "15": "band4Enabled",
      "16": "band4Curve",
      "17": "band4Frequency",
      "18": "band4GainDb",
      "19": "band4Q",
      "20": "band5Enabled",
      "21": "band5Curve",
      "22": "band5Frequency",
      "23": "band5GainDb",
      "24": "band5Q",
      "25": "band6Enabled",
      "26": "band6Curve",
      "27": "band6Frequency",
      "28": "band6GainDb",
      "29": "band6Q",
      "30": "band7Enabled",
      "31": "band7Curve",
      "32": "band7Frequency",
      "33": "band7GainDb",
      "34": "band7Q",
      "35": "band8Enabled",
      "36": "band8Curve",
      "37": "band8Frequency",
      "38": "band8GainDb",
      "39": "band8Q",
      "40": "outputDb",
      "41": "mix"
    },
    "wave-shaper": {
      "0": "curve",
      "1": "driveDb",
      "2": "outputDb",
      "3": "preFilterHz",
      "4": "postFilterHz",
      "5": "bias",
      "6": "wetMix",
      "7": "legacyToneFactor"
    },
    "legacy-filter": {
      "0": "cutoffHz",
      "1": "resonance",
      "2": "wetMix"
    },
    "mixer9": {
      "0": "masterLevel"
    },
    "mixer": {
      "0": "masterLevel",
      "1": "input1Gain",
      "2": "input2Gain",
      "3": "input3Gain",
      "4": "input4Gain",
      "5": "input5Gain",
      "6": "input6Gain",
      "7": "input7Gain",
      "8": "input8Gain",
      "9": "input9Gain",
      "10": "input10Gain",
      "11": "input11Gain",
      "12": "input12Gain",
      "13": "input13Gain",
      "14": "input14Gain",
      "15": "input15Gain",
      "16": "input16Gain",
      "17": "input17Gain",
      "18": "input18Gain",
      "19": "input19Gain",
      "20": "input20Gain",
      "21": "input21Gain",
      "22": "input22Gain",
      "23": "input23Gain",
      "24": "input24Gain",
      "25": "input25Gain",
      "26": "input26Gain",
      "27": "input27Gain",
      "28": "input28Gain",
      "29": "input29Gain",
      "30": "input30Gain",
      "31": "input31Gain",
      "32": "input32Gain",
      "33": "input1Pan",
      "34": "input2Pan",
      "35": "input3Pan",
      "36": "input4Pan",
      "37": "input5Pan",
      "38": "input6Pan",
      "39": "input7Pan",
      "40": "input8Pan",
      "41": "input9Pan",
      "42": "input10Pan",
      "43": "input11Pan",
      "44": "input12Pan",
      "45": "input13Pan",
      "46": "input14Pan",
      "47": "input15Pan",
      "48": "input16Pan",
      "49": "input17Pan",
      "50": "input18Pan",
      "51": "input19Pan",
      "52": "input20Pan",
      "53": "input21Pan",
      "54": "input22Pan",
      "55": "input23Pan",
      "56": "input24Pan",
      "57": "input25Pan",
      "58": "input26Pan",
      "59": "input27Pan",
      "60": "input28Pan",
      "61": "input29Pan",
      "62": "input30Pan",
      "63": "input31Pan",
      "64": "input32Pan"
    },
    "phase-vocoder": {
      "0": "mode",
      "1": "pitchSemitones",
      "2": "timeStretch",
      "3": "wetMix",
      "4": "fftOrder"
    },
    "crossfader": {
      "0": "position",
      "1": "curve",
      "2": "wetMix"
    },
    "ring-modulator": {
      "0": "carrierHz",
      "1": "depth",
      "2": "wetMix",
      "3": "spread",
      "4": "enabled"
    },
    "audio-fm": {
      "0": "amount",
      "1": "wetMix"
    },
    "audio-sync": {
      "0": "hardness",
      "1": "wetMix"
    },
    "loop-capture": {
      "0": "record",
      "1": "play",
      "2": "overdub",
      "3": "speed",
      "4": "reverse",
      "5": "loopMix",
      "6": "overdubLevel"
    },
    "oscillator": {
      "0": "waveform",
      "1": "frequency",
      "2": "level"
    },
    "extended-oscillator": {
      "0": "waveform",
      "1": "frequency",
      "2": "level",
      "3": "syncEnabled",
      "4": "pulseWidth",
      "5": "drive",
      "6": "driveShape",
      "7": "driveBias",
      "8": "driveMix",
      "9": "retriggerOnLevelRise",
      "10": "unisonVoices",
      "11": "detuneCents",
      "12": "stereoSpread",
      "13": "renderMode",
      "14": "additivePartials",
      "15": "additiveTilt",
      "16": "additiveDrift"
    },
    "pulse-oscillator": {
      "1": "frequency",
      "2": "level",
      "4": "pulseWidth"
    },
    "noise": {
      "0": "level",
      "1": "color"
    },
    "lfo": {
      "0": "waveform",
      "1": "rate"
    },
    "modulated-gain": {
      "0": "base",
      "1": "depth"
    },
    "slew-control": {
      "0": "riseSamples",
      "1": "fallSamples"
    },
    "attenuverter-bias": {
      "0": "amount",
      "1": "bias"
    },
    "sample-hold": {
      "0": "mode"
    },
    "cv-mix": {
      "0": "input1",
      "1": "input2",
      "2": "input3",
      "3": "input4",
      "4": "offset"
    },
    "cv-compare": {
      "0": "direction",
      "1": "threshold",
      "2": "hysteresis"
    },
    "cv-range": {
      "0": "minimum",
      "1": "maximum",
      "2": "mode"
    },
    "loop-layer": {
      "0": "tempo",
      "1": "overdub",
      "2": "overdubLengthWins",
      "3": "volume",
      "4": "speed",
      "5": "reverse",
      "6": "mute",
      "7": "seek"
    },
    "playback-gate": {
      "0": "mute"
    },
    "record-mode-policy": {
      "0": "mode"
    },
    "musical-quantizer": {
      "0": "divisions",
      "1": "tempo"
    },
    "tempo-inference": {
      "0": "targetTempo"
    },
    "forward-commit-scheduler": {
      "0": "tempo"
    },
    "control-value": {
      "0": "value"
    },
    "mid-side": {
      "0": "mode",
      "1": "width"
    },
    "cv-math": {
      "0": "operation",
      "1": "constant"
    },
    "cv-curve": {
      "0": "shape",
      "1": "amount"
    },
    "cv-select": {
      "0": "select"
    },
    "audio-switch": {
      "0": "select"
    },
    "cv-convert": {
      "0": "mode"
    },
    "clock": {
      "0": "tempo",
      "1": "division",
      "2": "run",
      "3": "pulseWidth"
    },
    "ramp": {
      "0": "durationMs",
      "1": "mode"
    },
    "edge-detector": {
      "0": "threshold",
      "1": "holdMs"
    },
    "signal-analysis": {
      "0": "rmsWindowMs",
      "1": "peakReleaseMs",
      "2": "minPitchHz",
      "3": "maxPitchHz"
    },
    "comb": {
      "0": "delayMs",
      "1": "gain",
      "2": "feedforward",
      "3": "feedback"
    },
    "allpass": {
      "0": "delayMs",
      "1": "feedback"
    },
    "frequency-shift": {
      "0": "shiftHz",
      "1": "mix"
    },
    "voice-allocator": {
      "0": "bendRange"
    },
    "cv-feedback": {},
    "partial-set": {},
    "partial-shape": {
      "0": "stretch",
      "1": "tilt",
      "2": "normalize"
    },
    "partial-drive": {
      "0": "waveform",
      "1": "pulseWidth"
    },
    "partial-morph": {
      "0": "position",
      "1": "depth",
      "2": "curve"
    },
    "temporal-resynth": {
      "0": "smooth",
      "1": "contrast",
      "2": "speed"
    },
    "keytrack": {
      "0": "rootNote",
      "1": "semitones",
      "2": "mode"
    },
    "midi-cc": {
      "0": "controller",
      "1": "channel",
      "2": "smooth"
    },
    "midi-bend": {
      "0": "channel",
      "1": "smooth"
    },
    "control-input": {
      "0": "value",
      "1": "smooth"
    },
    "link-clock": {
      "0": "quantum"
    },
    "pitch-motion": {
      "0": "mode",
      "1": "depth",
      "2": "waveToSample",
      "3": "sampleToWave",
      "4": "retrigger",
      "5": "blendPosition"
    },
    "sine-bank": {
      "0": "frequency",
      "1": "amplitude",
      "2": "enabled",
      "3": "stereoSpread",
      "4": "unison",
      "5": "detuneCents",
      "6": "drive",
      "7": "driveShape",
      "8": "driveBias",
      "9": "driveMix",
      "10": "sync"
    },
    "stereo-widener": {
      "0": "width",
      "1": "monoLowCutoff",
      "2": "monoLow"
    },
    "midi-transpose": {
      "0": "semitones"
    },
    "voice-synth": {
      "0": "waveform",
      "1": "attack",
      "2": "decay",
      "3": "sustain",
      "4": "release",
      "5": "level"
    },
    "sample-instrument": {
      "0": "rootNote",
      "1": "keyTracking",
      "2": "level",
      "3": "speed",
      "4": "reverse",
      "5": "oneShot",
      "6": "playStart",
      "7": "loopStart",
      "8": "loopEnd",
      "9": "crossfade",
      "10": "release",
      "11": "unison",
      "12": "detune",
      "13": "spread"
    },
    "sample-region": {
      "0": "speed",
      "1": "reverse",
      "2": "oneShot",
      "3": "playStart",
      "4": "loopStart",
      "5": "loopEnd",
      "8": "crossfade",
      "9": "unison",
      "10": "detune",
      "11": "spread"
    },
    "granulator": {
      "0": "grainSize",
      "1": "density",
      "2": "position",
      "3": "pitch",
      "4": "spray",
      "5": "wetMix",
      "6": "freeze",
      "7": "envelope",
      "8": "enabled",
      "9": "regionStart",
      "10": "regionEnd"
    },
    "main-voice-bank": {
      "0": "waveShape",
      "1": "waveSample",
      "2": "sampleRoot",
      "3": "keytrack",
      "4": "samplePitch",
      "5": "pitchEngine",
      "6": "blendMode",
      "7": "directionDepth",
      "8": "waveToSample",
      "9": "sampleToWave",
      "10": "syncRetrigger",
      "11": "attack",
      "12": "decay",
      "13": "sustain",
      "14": "release",
      "15": "output",
      "16": "vocoderTime",
      "17": "phraseContour",
      "18": "phraseReference",
      "19": "addWaveSource"
    },
    "compressor": {
      "0": "thresholdDb",
      "1": "ratio",
      "5": "makeupDb",
      "10": "mix"
    },
    "limiter": {
      "0": "thresholdDb",
      "1": "releaseMs",
      "2": "makeupDb",
      "3": "softClip",
      "4": "mix"
    },
    "stereo-delay": {
      "0": "leftTimeMs",
      "1": "rightTimeMs",
      "2": "feedback",
      "3": "crossfeed",
      "4": "lowpassEnabled",
      "5": "cutoffHz",
      "7": "mix",
      "8": "pingPong",
      "9": "width",
      "10": "freeze",
      "11": "ducking",
      "12": "tempoSync",
      "13": "leftDivision",
      "14": "rightDivision",
      "15": "tempoBpm"
    },
    "phaser": {
      "0": "rateHz",
      "1": "depth",
      "2": "stages",
      "3": "feedback",
      "4": "spreadDegrees"
    },
    "chorus": {
      "0": "rateHz",
      "1": "depth",
      "2": "voices",
      "3": "spread",
      "4": "feedback",
      "5": "waveform",
      "6": "mix"
    },
    "reverb": {
      "0": "roomSize",
      "1": "damping",
      "2": "wet",
      "3": "dry",
      "4": "width"
    },
    "multitap-delay": {
      "0": "taps",
      "1": "feedback",
      "2": "mix",
      "3": "tap1TimeMs",
      "4": "tap1Gain",
      "5": "tap1Pan",
      "6": "tap2TimeMs",
      "7": "tap2Gain",
      "8": "tap2Pan",
      "9": "tap3TimeMs",
      "10": "tap3Gain",
      "11": "tap3Pan",
      "12": "tap4TimeMs",
      "13": "tap4Gain",
      "14": "tap4Pan",
      "15": "tap5TimeMs",
      "16": "tap5Gain",
      "17": "tap5Pan",
      "18": "tap6TimeMs",
      "19": "tap6Gain",
      "20": "tap6Pan",
      "21": "tap7TimeMs",
      "22": "tap7Gain",
      "23": "tap7Pan",
      "24": "tap8TimeMs",
      "25": "tap8Gain",
      "26": "tap8Pan"
    },
    "transient-shaper": {
      "0": "attack",
      "1": "sustain",
      "2": "sensitivity",
      "3": "mix"
    },
    "bit-crusher": {
      "0": "bits",
      "1": "rateReduction",
      "2": "mix",
      "3": "output",
      "4": "logic"
    },
    "three-band-eq": {
      "0": "lowGainDb",
      "1": "lowFrequencyHz",
      "2": "midGainDb",
      "3": "midFrequencyHz",
      "4": "midQ",
      "5": "highGainDb",
      "6": "highFrequencyHz",
      "7": "outputDb",
      "8": "mix"
    },
    "formant-filter": {
      "0": "vowel",
      "1": "shiftSemitones",
      "2": "resonance",
      "3": "drive",
      "4": "mix"
    },
    "resonator": {
      "0": "gain",
      "1": "frequencyHz",
      "2": "q"
    },
    "reverse-delay": {
      "0": "timeMs",
      "1": "windowMs",
      "2": "feedback",
      "3": "mix"
    },
    "stutter": {
      "0": "lengthBeats",
      "1": "gate",
      "2": "filterDecay",
      "3": "pitchDecay",
      "4": "probability",
      "5": "pattern",
      "6": "tempoBpm",
      "7": "mix"
    },
    "pitch-shifter": {
      "0": "pitchSemitones",
      "1": "windowMs",
      "2": "feedback",
      "3": "mix"
    },
    "shimmer": {
      "0": "size",
      "1": "pitchSemitones",
      "2": "feedback",
      "3": "mix",
      "4": "modulation",
      "5": "cutoffHz"
    },
    "spectrum-analyzer": {
      "0": "sensitivity",
      "1": "smoothing",
      "2": "floorDb"
    },
    "fft-spectrum": {
      "0": "smoothing",
      "1": "floorDb"
    },
    "envelope-follower": {
      "0": "attackMs",
      "1": "releaseMs",
      "2": "sensitivity",
      "3": "highpassHz",
      "4": "mode"
    },
    "envelope-control": {
      "0": "attackMs",
      "1": "releaseMs",
      "2": "sensitivity",
      "3": "highpassHz",
      "4": "mode"
    },
    "midi-note-filter": {
      "0": "lowNote",
      "1": "highNote",
      "2": "rangeMode"
    },
    "midi-scale-quantizer": {
      "0": "root",
      "1": "scale",
      "2": "direction"
    },
    "midi-velocity-mapper": {
      "0": "amount",
      "1": "curve",
      "2": "offset"
    },
    "midi-arpeggiator": {
      "0": "rateHz",
      "1": "direction",
      "2": "octaves",
      "3": "gate",
      "4": "hold"
    },
    "constant": {
      "0": "value"
    },
    "linear-blend": {
      "0": "mix"
    },
    "slew-audio": {
      "0": "riseSamples",
      "1": "fallSamples"
    },
    "phrase-gain": {
      "0": "amount",
      "1": "reference"
    }
  };

  // packages/manifold/workspace-types.js
  var VISUAL_NAMES = [
    "CHORUS",
    "PHASER",
    "WAVESHAPER",
    "COMPRESSOR",
    "STEREO WIDENER",
    "FILTER",
    "SVF FILTER",
    "REVERB",
    "STEREO DELAY",
    "MULTITAP",
    "PITCH SHIFT",
    "GRANULATOR",
    "RING MOD",
    "FORMANT",
    "EQ",
    "LIMITER",
    "TRANSIENT",
    "BITCRUSHER",
    "SHIMMER",
    "REVERSE DELAY",
    "STUTTER"
  ];
  var EQ_CURVES = ["Bell", "Low shelf", "High shelf", "Low pass", "High pass", "Notch", "Band pass"];
  var EQ_PARAMETERS = Array.from({ length: 8 }, (_, band) => [
    { id: band * 5, label: `Band ${band + 1} on`, choices: ["Off", "On"] },
    { id: band * 5 + 1, label: `Band ${band + 1} curve`, choices: EQ_CURVES },
    { id: band * 5 + 2, label: `Band ${band + 1} Hz` },
    { id: band * 5 + 3, label: `Band ${band + 1} dB` },
    { id: band * 5 + 4, label: `Band ${band + 1} Q` }
  ]).flat().concat([
    { id: 40, label: "Output dB" },
    { id: 41, label: "Mix" }
  ]);
  var NODE_PRESENTATION = {
    ...ADDITIONAL_NODES,
    adsr: { label: "ADSR", parameters: [{ id: 0, label: "Attack" }, { id: 1, label: "Decay" }, { id: 2, label: "Sustain" }, { id: 3, label: "Release" }, { id: 4, label: "Gate", choices: ["Off", "On"] }, { id: 5, label: "Retrigger sequence", discrete: true }] },
    "input.raw": { label: "Live input", fixedId: 1 },
    "input.sidechain": { label: "Sidechain input" },
    output: { label: "Output", fixedId: 3 },
    gain: {
      label: "Gain",
      parameters: [{ id: 0, name: "level", label: "Level" }]
    },
    "fixed-gain": { label: "Fixed gain \xD74" },
    distortion: {
      label: "Distortion",
      parameters: [
        { id: 0, label: "Drive" },
        { id: 1, label: "Wet mix" },
        { id: 2, label: "Output" }
      ]
    },
    svf: {
      label: "SVF filter",
      parameters: [
        { id: 0, label: "Mode", choices: ["Low pass", "Band pass", "High pass", "Notch"] },
        { id: 1, label: "Cutoff" },
        { id: 2, label: "Resonance" }
      ]
    },
    "modulated-svf": { label: "CV filter", parameters: [
      { id: 0, label: "Mode", choices: ["Low pass", "Band pass", "High pass", "Notch"] },
      { id: 1, label: "Cutoff" },
      { id: 2, label: "Resonance" },
      { id: 3, label: "CV depth Hz" }
    ] },
    "effect-slot-legacy": { label: "Main FX slot", parameters: [
      { id: 0, label: "Effect", choices: VISUAL_NAMES },
      { id: 1, label: "Mix" },
      ...Array.from({ length: 5 }, (_, index) => ({
        id: index + 2,
        label: `P${index + 1}`
      }))
    ] },
    eq8: {
      label: "Eight-band EQ",
      parameters: EQ_PARAMETERS
    },
    "wave-shaper": { label: "WaveShaper", parameters: [
      { id: 0, label: "Curve", choices: ["Tanh", "Asymmetric", "Arctangent", "Hard clip", "Fold", "Soft clip", "Diode"] },
      { id: 1, label: "Drive dB" },
      { id: 2, label: "Output dB" },
      { id: 3, label: "Pre-filter Hz (0 disables)" },
      { id: 4, label: "Post-filter Hz (0 disables)" },
      { id: 5, label: "Bias" },
      { id: 6, label: "Wet mix" },
      { id: 7, label: "Legacy tone factor (source: 1, 2 or 4)", discrete: true }
    ] },
    "legacy-filter": { label: "Legacy Filter", parameters: [
      { id: 0, label: "Cutoff Hz" },
      { id: 1, label: "Resonance" },
      { id: 2, label: "Wet mix" }
    ] },
    sum2: { label: "Audio sum" },
    mixer9: { label: "Nine-input mixer", parameters: [{ id: 0, label: "Master level" }] },
    mixer: { label: "Mixer", parameters: [
      { id: 0, label: "Master level" },
      ...Array.from({ length: 32 }, (_, index) => ({ id: index + 1, label: `Input ${index + 1} gain` })),
      ...Array.from({ length: 32 }, (_, index) => ({ id: index + 33, label: `Input ${index + 1} pan` }))
    ] },
    "phase-vocoder": { label: "Phase vocoder", parameters: [
      { id: 0, label: "Mode", choices: ["Bin mapping", "Stretch then resample"] },
      { id: 1, label: "Pitch semitones" },
      { id: 2, label: "Time stretch" },
      { id: 3, label: "Wet mix" },
      {
        id: 4,
        label: "FFT order (prepare only)",
        choices: ["512", "1024", "2048", "4096"],
        choiceValues: [9, 10, 11, 12]
      }
    ] },
    crossfader: { label: "Equal-power crossfader", parameters: [
      { id: 0, label: "Position" },
      { id: 1, label: "Curve" },
      { id: 2, label: "Wet mix" }
    ] },
    "ring-modulator": { label: "Ring modulator", parameters: [
      { id: 0, label: "Carrier Hz" },
      { id: 1, label: "Depth" },
      { id: 2, label: "Wet mix" },
      { id: 3, label: "Spread" },
      { id: 4, label: "Enabled", choices: ["Off", "On"] }
    ] },
    "audio-fm": { label: "Audio FM", parameters: [
      { id: 0, label: "Amount" },
      { id: 1, label: "Wet mix" }
    ] },
    "audio-sync": { label: "Audio sync", parameters: [
      { id: 0, label: "Hardness" },
      { id: 1, label: "Wet mix" }
    ] },
    "loop-capture": {
      label: "Loop capture",
      parameters: [
        { id: 0, label: "Record", choices: ["Stopped", "Recording"] },
        { id: 1, label: "Play", choices: ["Off", "On"] },
        { id: 2, label: "Overdub", choices: ["Off", "On"] },
        { id: 3, label: "Speed" },
        { id: 4, label: "Reverse", choices: ["Forward", "Reverse"] },
        { id: 5, label: "Loop mix" },
        { id: 6, label: "Overdub level" }
      ]
    },
    "retrospective-capture": { label: "Retrospective capture" },
    "loop-layer": {
      label: "Loop layer",
      parameters: [
        { id: 0, label: "Tempo" },
        { id: 1, label: "Overdub", choices: ["Off", "On"] },
        { id: 2, label: "Overdub length", choices: ["Longer wins", "Take wins"] },
        { id: 3, label: "Volume" },
        { id: 4, label: "Speed" },
        { id: 5, label: "Direction", choices: ["Forward", "Reverse"] },
        { id: 6, label: "Mute", choices: ["Off", "On"] },
        { id: 7, label: "Seek" }
      ]
    },
    "playback-gate": {
      label: "Playback gate",
      parameters: [{ id: 0, label: "Mute", choices: ["Off", "On"] }]
    },
    "transport-state": { label: "Transport state" },
    "record-state": { label: "Record state" },
    "record-mode-policy": {
      label: "Record mode",
      parameters: [{ id: 0, label: "Mode", choices: ["First loop", "Free", "Traditional", "Retrospective"] }]
    },
    "musical-quantizer": {
      label: "Musical quantizer",
      parameters: [{ id: 0, label: "Divisions", discrete: true }, { id: 1, label: "Tempo" }]
    },
    "tempo-inference": {
      label: "Tempo inference",
      parameters: [{ id: 0, label: "Target tempo" }]
    },
    "forward-commit-scheduler": {
      label: "Forward commit",
      parameters: [{ id: 0, label: "Tempo" }]
    },
    "control-value": {
      label: "Control value",
      parameters: [{ id: 0, label: "Value" }]
    },
    "mid-side": {
      label: "Mid/side",
      parameters: [{ id: 0, label: "Mode", choices: ["Encode", "Decode"] }, { id: 1, label: "Width" }]
    },
    "cv-math": {
      label: "CV math",
      parameters: [
        { id: 0, label: "Operation", choices: ["Add", "Subtract", "Multiply", "Divide", "Minimum", "Maximum", "Average", "Modulo"] },
        { id: 1, label: "Constant" }
      ]
    },
    "cv-curve": {
      label: "CV curve",
      parameters: [
        { id: 0, label: "Shape", choices: ["Linear", "Exponential", "Logarithmic", "S-curve", "Inverted"] },
        { id: 1, label: "Amount" }
      ]
    },
    "cv-select": {
      label: "CV select",
      parameters: [{ id: 0, label: "Select", choices: ["In 1", "In 2", "In 3", "In 4"] }]
    },
    "audio-switch": {
      label: "Audio switch",
      parameters: [{ id: 0, label: "Select", choices: ["In 1", "In 2"] }]
    },
    "cv-convert": {
      label: "CV convert",
      parameters: [{ id: 0, label: "Mode", choices: ["dB to linear", "Linear to dB", "MIDI note to Hz", "Hz to MIDI note", "Semitones to ratio", "Ratio to semitones", "ms to Hz", "Hz to ms", "Bipolar to unipolar", "Unipolar to bipolar"] }]
    },
    clock: {
      label: "Clock",
      parameters: [
        { id: 0, label: "Tempo" },
        { id: 1, label: "Division", choices: ["Bar", "Half", "Quarter", "Eighth", "Sixteenth", "Thirty-second", "Quarter triplet", "Eighth triplet", "Sixteenth triplet", "Dotted eighth"] },
        { id: 2, label: "Run", choices: ["Stopped", "Running"] },
        { id: 3, label: "Pulse width" }
      ]
    },
    ramp: {
      label: "Ramp",
      parameters: [{ id: 0, label: "Duration" }, { id: 1, label: "Mode", choices: ["One-shot", "Loop", "Free-running"] }]
    },
    "edge-detector": {
      label: "Edge detector",
      parameters: [{ id: 0, label: "Threshold" }, { id: 1, label: "Hold" }]
    },
    "signal-analysis": {
      label: "Signal analysis",
      parameters: [{ id: 0, label: "RMS window" }, { id: 1, label: "Peak release" }, { id: 2, label: "Min pitch" }, { id: 3, label: "Max pitch" }]
    },
    comb: {
      label: "Comb",
      parameters: [{ id: 0, label: "Delay" }, { id: 1, label: "Gain" }, { id: 2, label: "Feedforward" }, { id: 3, label: "Feedback" }]
    },
    allpass: {
      label: "Allpass",
      parameters: [{ id: 0, label: "Delay" }, { id: 1, label: "Feedback" }]
    },
    "frequency-shift": {
      label: "Frequency shift",
      parameters: [{ id: 0, label: "Shift" }, { id: 1, label: "Mix" }]
    },
    "voice-allocator": {
      label: "Voice allocator",
      parameters: [{ id: 0, label: "Bend range (semitones)" }]
    },
    "cv-feedback": { label: "CV feedback" },
    "partial-set": { label: "Partial set" },
    "partial-shape": {
      label: "Partial shape",
      parameters: [
        { id: 0, label: "Stretch" },
        { id: 1, label: "Tilt", choices: ["Neutral", "Brighter", "Darker"] },
        { id: 2, label: "Normalize", choices: ["Off", "On"] }
      ]
    },
    "partial-drive": {
      label: "Partial drive",
      parameters: [
        { id: 0, label: "Waveform", choices: ["Fundamental", "Saw", "Square", "Triangle", "Soft", "Bright", "Pulse", "Textured"] },
        { id: 1, label: "Pulse width" }
      ]
    },
    "partial-morph": {
      label: "Partial morph",
      parameters: [{ id: 0, label: "Position" }, { id: 1, label: "Depth" }, { id: 2, label: "Curve", choices: ["Linear", "Eased", "Equal power"] }]
    },
    "temporal-resynth": {
      label: "Temporal resynth",
      parameters: [{ id: 0, label: "Smooth" }, { id: 1, label: "Contrast" }, { id: 2, label: "Speed" }]
    },
    keytrack: {
      label: "Keytrack",
      parameters: [{ id: 0, label: "Root note" }, { id: 1, label: "Semitones" }, { id: 2, label: "Mode", choices: ["Wave", "Sample", "Both"] }]
    },
    "midi-cc": {
      label: "MIDI CC",
      parameters: [{ id: 0, label: "Controller", discrete: true }, { id: 1, label: "Channel (16 = any)", discrete: true }, { id: 2, label: "Smooth (ms)" }]
    },
    "midi-bend": {
      label: "MIDI bend",
      parameters: [{ id: 0, label: "Channel (16 = any)", discrete: true }, { id: 1, label: "Smooth (ms)" }]
    },
    "control-input": {
      label: "Control input",
      parameters: [{ id: 0, label: "Value" }, { id: 1, label: "Smooth (ms)" }]
    },
    "link-clock": {
      label: "Link clock",
      parameters: [{ id: 0, label: "Quantum (beats)", discrete: true }]
    },
    "pitch-motion": {
      label: "Pitch motion",
      parameters: [
        { id: 0, label: "Mode", choices: ["Off", "FM", "Sync"] },
        { id: 1, label: "Depth" },
        { id: 2, label: "Wave to sample" },
        { id: 3, label: "Sample to wave" },
        { id: 4, label: "Retrigger", choices: ["Off", "On"] },
        { id: 5, label: "Blend position" }
      ]
    },
    "sine-bank": {
      label: "Sine bank",
      parameters: [
        { id: 0, label: "Frequency" },
        { id: 1, label: "Amplitude" },
        { id: 2, label: "Enabled", choices: ["Off", "On"] },
        { id: 3, label: "Stereo spread" },
        { id: 4, label: "Unison", discrete: true },
        { id: 5, label: "Detune (cents)" },
        { id: 6, label: "Drive" },
        { id: 7, label: "Drive shape", choices: ["Soft", "Hard", "Clip", "Fold"] },
        { id: 8, label: "Drive bias" },
        { id: 9, label: "Drive mix" },
        { id: 10, label: "Sync", choices: ["Off", "On"] }
      ]
    },
    oscillator: {
      label: "Oscillator",
      parameters: [
        { id: 0, name: "waveform", label: "Waveform", choices: ["Sine", "Saw", "Square", "Triangle", "Blend"] },
        { id: 1, name: "frequency", label: "Frequency" },
        { id: 2, name: "level", label: "Level" }
      ]
    },
    "extended-oscillator": {
      label: "Extended oscillator",
      parameters: [
        { id: 0, label: "Waveform", choices: ["Sine", "Saw", "Square", "Triangle", "Blend", "Noise", "Pulse", "Supersaw"] },
        { id: 1, label: "Frequency" },
        { id: 2, label: "Level" },
        { id: 3, label: "Sync enabled", choices: ["Free", "Sync"] },
        { id: 4, label: "Pulse width" },
        { id: 5, label: "Drive" },
        { id: 6, label: "Drive shape", choices: ["Tanh", "Atan", "Clip", "Fold"] },
        { id: 7, label: "Drive bias" },
        { id: 8, label: "Drive mix" },
        { id: 9, label: "Retrigger on level rise", choices: ["Off", "On"] },
        { id: 10, label: "Unison voices" },
        { id: 11, label: "Detune cents" },
        { id: 12, label: "Stereo spread" },
        { id: 13, label: "Render mode", choices: ["Standard", "Additive"] },
        { id: 14, label: "Additive partials" },
        { id: 15, label: "Additive tilt" },
        { id: 16, label: "Additive drift" }
      ]
    },
    "pulse-oscillator": {
      label: "Pulse oscillator",
      parameters: [
        { id: 1, label: "Frequency" },
        { id: 2, label: "Level" },
        { id: 4, label: "Pulse width" }
      ]
    },
    noise: {
      label: "Noise",
      parameters: [
        { id: 0, label: "Level" },
        { id: 1, label: "Color" }
      ]
    },
    lfo: {
      label: "LFO",
      parameters: [
        { id: 0, name: "waveform", label: "Waveform", choices: ["Sine", "Triangle", "Square"] },
        { id: 1, name: "rate", label: "Rate" }
      ]
    },
    "modulated-gain": {
      label: "CV gain",
      parameters: [
        { id: 0, name: "base", label: "Base" },
        { id: 1, name: "depth", label: "Depth" }
      ]
    },
    "slew-control": {
      label: "CV slew",
      parameters: [{ id: 0, label: "Rise samples" }, { id: 1, label: "Fall samples" }]
    },
    "attenuverter-bias": {
      label: "Attenuverter / bias",
      parameters: [{ id: 0, label: "Amount" }, { id: 1, label: "Bias" }]
    },
    "sample-hold": {
      label: "Sample / hold",
      parameters: [{ id: 0, label: "Mode", choices: ["Sample", "Track", "12-step"] }]
    },
    "cv-mix": {
      label: "CV mixer",
      parameters: [
        { id: 0, label: "Input 1" },
        { id: 1, label: "Input 2" },
        { id: 2, label: "Input 3" },
        { id: 3, label: "Input 4" },
        { id: 4, label: "Offset" }
      ]
    },
    "cv-compare": {
      label: "CV compare",
      parameters: [
        { id: 0, label: "Direction", choices: ["Rise", "Fall", "Both"] },
        { id: 1, label: "Threshold" },
        { id: 2, label: "Hysteresis" }
      ]
    },
    "cv-range": {
      label: "CV range",
      parameters: [
        { id: 0, label: "Minimum" },
        { id: 1, label: "Maximum" },
        { id: 2, label: "Mode", choices: ["Clamp", "Remap"] }
      ]
    },
    "stereo-widener": {
      label: "Stereo widener",
      parameters: [
        { id: 0, label: "Width" },
        { id: 1, label: "Mono low cutoff" },
        { id: 2, label: "Mono low", choices: ["Off", "On"] }
      ]
    },
    "midi-input": { label: "MIDI input" },
    "midi-transpose": {
      label: "MIDI transpose",
      parameters: [{ id: 0, label: "Semitones" }]
    },
    "voice-synth": {
      label: "Voice synth",
      parameters: [
        { id: 0, label: "Waveform", choices: ["Sine", "Saw", "Square", "Triangle"] },
        { id: 1, label: "Attack" },
        { id: 2, label: "Decay" },
        { id: 3, label: "Sustain" },
        { id: 4, label: "Release" },
        { id: 5, label: "Level" }
      ]
    },
    "sample-instrument": {
      label: "Sample instrument",
      parameters: [
        { id: 0, label: "Root note" },
        { id: 1, label: "Key tracking" },
        { id: 2, label: "Level" },
        { id: 3, label: "Speed" },
        { id: 4, label: "Reverse", choices: ["Forward", "Reverse"] },
        { id: 5, label: "One shot", choices: ["Loop", "One shot"] },
        { id: 6, label: "Play start" },
        { id: 7, label: "Loop start" },
        { id: 8, label: "Loop end" },
        { id: 9, label: "Crossfade" },
        { id: 10, label: "Release" },
        { id: 11, label: "Unison" },
        { id: 12, label: "Detune" },
        { id: 13, label: "Spread" }
      ]
    },
    "sample-region": {
      label: "Sample region",
      parameters: [
        { id: 0, label: "Speed" },
        { id: 1, label: "Reverse", choices: ["Forward", "Reverse"] },
        { id: 2, label: "One shot", choices: ["Loop", "One shot"] },
        { id: 3, label: "Play start" },
        { id: 4, label: "Loop start" },
        { id: 5, label: "Loop end" },
        { id: 8, label: "Crossfade" },
        { id: 9, label: "Unison", choices: ["1", "2", "3", "4", "5", "6", "7", "8"], choiceValues: [1, 2, 3, 4, 5, 6, 7, 8] },
        { id: 10, label: "Detune" },
        { id: 11, label: "Spread" }
      ]
    },
    granulator: {
      label: "Granulator",
      parameters: [
        { id: 0, label: "Grain size" },
        { id: 1, label: "Density" },
        { id: 2, label: "Position" },
        { id: 3, label: "Pitch" },
        { id: 4, label: "Spray" },
        { id: 5, label: "Wet mix" },
        { id: 6, label: "Freeze", choices: ["Capture", "Freeze"] },
        { id: 7, label: "Envelope", choices: ["Hann", "Triangle", "Blackman", "Tukey", "Rectangle"] },
        { id: 8, label: "Enabled", choices: ["Off", "On"] },
        { id: 9, label: "Region start" },
        { id: 10, label: "Region end" }
      ]
    },
    "main-voice-bank": {
      label: "Main voice bank",
      parameters: [
        { id: 0, label: "Wave shape", choices: ["Sine", "Saw", "Square", "Triangle", "Sine + saw"] },
        { id: 1, label: "Wave / sample" },
        { id: 2, label: "Sample root" },
        { id: 3, label: "Keytrack", choices: ["Wave", "Sample", "Both"] },
        { id: 4, label: "Sample pitch" },
        { id: 5, label: "Pitch engine", choices: ["Classic", "Vocoder", "Vocoder HQ"] },
        { id: 6, label: "Blend mode", choices: ["Normal", "Ring", "FM", "Sync", "Add", "Morph"] },
        { id: 7, label: "Direction depth" },
        { id: 8, label: "Wave to sample" },
        { id: 9, label: "Sample to wave" },
        { id: 10, label: "Sync retrigger", choices: ["Off", "On"] },
        { id: 11, label: "Attack" },
        { id: 12, label: "Decay" },
        { id: 13, label: "Sustain" },
        { id: 14, label: "Release" },
        { id: 15, label: "Output" },
        { id: 16, label: "Vocoder time" },
        { id: 17, label: "Phrase contour" },
        { id: 18, label: "Phrase reference" },
        { id: 19, label: "Add wave source", choices: ["Prepared partials", "Original additive"] }
      ]
    }
  };
  if (Object.keys(NODE_PRESENTATION).length !== Object.keys(PORT_CATALOG).length) {
    throw new Error("Presentation and Rust primitive catalogs differ");
  }
  var WORKSPACE_TYPES = Object.fromEntries(Object.entries(NODE_PRESENTATION).map(([id, spec]) => {
    const ports = PORT_CATALOG[id];
    if (!ports) throw new Error(`Missing Rust port metadata for ${id}`);
    const labels = new Map((spec.parameters ?? []).map((parameter2) => [parameter2.id, parameter2]));
    if (labels.size !== ports.parameters.length) throw new Error(`Parameter count differs for ${id}`);
    const parameters2 = ports.parameters.map((contract) => {
      const display = labels.get(contract.id);
      const choiceValues = display?.choices?.map((_, index) => display.choiceValues?.[index] ?? index);
      if (!display || Boolean(display.choices || display.discrete) !== contract.discrete || choiceValues && (choiceValues.length !== display.choices.length || choiceValues[0] !== contract.min || choiceValues.at(-1) !== contract.max || choiceValues.some((value, index) => !Number.isInteger(value) || value < contract.min || value > contract.max || index > 0 && value <= choiceValues[index - 1]))) {
        throw new Error(`Parameter contract differs for ${id}:${contract.id}`);
      }
      const name3 = PARAMETER_NAMES[id]?.[contract.id];
      if (!name3) throw new Error(`Missing author parameter name for ${id}:${contract.id}`);
      return { ...contract, ...display, name: name3 };
    });
    if (!NODE_METADATA[id]) throw new Error(`Missing node description for ${id}`);
    return [id, {
      ...NODE_METADATA[id],
      label: spec.label,
      ...spec.fixedId === void 0 ? {} : { fixedId: spec.fixedId },
      ...parameters2.length ? { parameters: parameters2 } : {},
      code: ports.code,
      args: ports.args,
      configuration: ports.configuration,
      inputs: ports.inputs.map((port2) => port2.signal),
      // Parameter ports carry the author name of the parameter they modulate.
      inputNames: ports.inputs.map((port2) => port2.parameter === void 0 ? port2.name : PARAMETER_NAMES[id][port2.parameter]),
      inputParameters: ports.inputs.map((port2) => port2.parameter ?? null),
      output: ports.outputs[0]?.signal ?? null,
      outputs: ports.outputs.map((port2) => port2.signal),
      outputNames: ports.outputs.map((port2) => port2.name)
    }];
  }));
  var mixerParameterId = (index, pan) => index < 32 ? index + (pan ? 33 : 1) : 67 + (index - 32) * 2 + Number(pan);
  var validMixerInputs = (inputs) => Number.isInteger(inputs) && inputs >= 1 && Math.fround(inputs) === inputs && mixerParameterId(inputs - 1, true) <= 4294967295;
  var VOICE_LANES = ["gate", "note", "pitch", "velocity"];
  var validVoiceCount = (voices) => Number.isInteger(voices) && voices >= 1 && Math.fround(voices) === voices;
  var withParameterPorts = (spec, signalInputs, signalNames) => ({
    ...spec,
    inputs: [...signalInputs, ...spec.parameters.map(() => "control")],
    inputNames: [...signalNames, ...spec.parameters.map((parameter2) => parameter2.name)],
    inputParameters: [...signalInputs.map(() => null), ...spec.parameters.map((parameter2) => parameter2.id)]
  });
  function configuredWorkspaceType(node2) {
    const base = WORKSPACE_TYPES[node2.type];
    if (node2.type === "voice-allocator") {
      const voices = node2.a ?? base.args.a;
      if (!validVoiceCount(voices)) throw new Error("Voice allocator voices must be a positive integer");
      const lanes = Array.from({ length: voices }, (_, voice) => VOICE_LANES.map((lane) => `${lane}-${voice + 1}`)).flat();
      return withParameterPorts(
        { ...base, output: "control", outputs: lanes.map(() => "control"), outputNames: lanes },
        ["midi", ...Array.from({ length: voices }, () => "control")],
        ["midi", ...Array.from({ length: voices }, (_, voice) => `level-${voice + 1}`)]
      );
    }
    if (node2.type !== "mixer") return base;
    const count = node2.a ?? base.args.a;
    if (!validMixerInputs(count)) throw new Error("Mixer inputs must fit the graph port and parameter representation");
    const inputNames = Array.from({ length: count }, (_, index) => `in-${index + 1}`);
    const parameter2 = (index, pan) => ({
      ...base.parameters.find((entry) => entry.id === (pan ? 33 : 1)),
      id: mixerParameterId(index, pan),
      name: `input${index + 1}${pan ? "Pan" : "Gain"}`,
      label: `Input ${index + 1} ${pan ? "pan" : "gain"}`
    });
    const parameters2 = [
      base.parameters[0],
      ...Array.from({ length: count }, (_, i2) => parameter2(i2, false)),
      ...Array.from({ length: count }, (_, i2) => parameter2(i2, true))
    ];
    return withParameterPorts({ ...base, parameters: parameters2 }, inputNames.map(() => "audio"), inputNames);
  }

  // packages/manifold/sample-assets.js
  var SAMPLE_TYPES = /* @__PURE__ */ new Set(["sample-region", "sample-instrument", "granulator", "main-voice-bank"]);
  var PCM_ASSET_TYPES = /* @__PURE__ */ new Set([...SAMPLE_TYPES, "loop-capture", "loop-layer"]);
  var VALIDATED_PAYLOAD_BUDGET = 8 * 1024 * 1024;
  var validatedPayloads = /* @__PURE__ */ new Map();
  var validatedPayloadBytes = 0;
  function rememberPayload(payload) {
    if (validatedPayloads.has(payload)) return;
    const bytes = payload.length * 2;
    if (bytes > VALIDATED_PAYLOAD_BUDGET) return;
    while (validatedPayloads.size >= 8 || validatedPayloadBytes + bytes > VALIDATED_PAYLOAD_BUDGET) {
      const oldest = validatedPayloads.keys().next().value;
      validatedPayloads.delete(oldest);
      validatedPayloadBytes -= oldest.length * 2;
    }
    validatedPayloads.set(payload, true);
    validatedPayloadBytes += bytes;
  }
  function encodedBytes(bytes) {
    const parts = [];
    for (let start = 0; start < bytes.length; start += 8190) {
      const chunk = bytes.subarray(start, start + 8190);
      if (typeof btoa === "function") parts.push(btoa(String.fromCharCode(...chunk)));
      else {
        const encoded = new Uint8Array(4 * Math.ceil(chunk.length / 3));
        let position = 0;
        for (let index = 0; index < chunk.length; index += 3) {
          const value = chunk[index] << 16 | (chunk[index + 1] ?? 0) << 8 | (chunk[index + 2] ?? 0);
          for (const shift of [18, 12]) encoded[position++] = BASE64.charCodeAt(value >>> shift & 63);
          encoded[position++] = index + 1 < chunk.length ? BASE64.charCodeAt(value >>> 6 & 63) : 61;
          encoded[position++] = index + 2 < chunk.length ? BASE64.charCodeAt(value & 63) : 61;
        }
        let part = "";
        for (let offset2 = 0; offset2 < encoded.length; offset2 += 8190) {
          part += String.fromCharCode(...encoded.subarray(offset2, offset2 + 8190));
        }
        parts.push(part);
      }
    }
    return parts.join("");
  }
  var BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  function validMetadata({ sourceRate, frames, label: label2 }) {
    return Number.isInteger(sourceRate) && sourceRate >= 8e3 && sourceRate <= 384e3 && Number.isSafeInteger(frames) && frames >= 1 && Number.isSafeInteger(frames * 8) && typeof label2 === "string";
  }
  function encodeSampleAsset(nodeId, stereo2, sourceRate, label2) {
    const frames = stereo2?.length / 2;
    if (!(stereo2 instanceof Float32Array) || !validMetadata({ sourceRate, frames, label: label2 }) || stereo2.some((sample) => !Number.isFinite(sample))) {
      throw new TypeError("Invalid decoded stereo sample");
    }
    const bytes = new Uint8Array(stereo2.length * 4);
    const view = new DataView(bytes.buffer);
    for (let index = 0; index < stereo2.length; index++) view.setFloat32(index * 4, stereo2[index], true);
    return { nodeId, sourceRate, frames, label: label2, pcmF32Base64: encodedBytes(bytes) };
  }
  function checkAssetMetadata(asset) {
    if (!asset || typeof asset !== "object" || Array.isArray(asset) || Object.keys(asset).length !== 5 || !["nodeId", "sourceRate", "frames", "label", "pcmF32Base64"].every((key) => Object.hasOwn(asset, key))) {
      throw new TypeError("Invalid portable sample asset");
    }
    const value = {
      nodeId: asset.nodeId,
      sourceRate: asset.sourceRate,
      frames: asset.frames,
      label: asset.label,
      pcmF32Base64: asset.pcmF32Base64
    };
    if (!Number.isInteger(value.nodeId) || value.nodeId < 1 || value.nodeId > 4294967295 || !validMetadata(value) || typeof value.pcmF32Base64 !== "string" || value.pcmF32Base64.length !== 4 * Math.ceil(value.frames * 8 / 3)) {
      throw new TypeError("Invalid portable sample asset");
    }
    return value;
  }
  function decodeBytes(asset, knownValid) {
    if (!knownValid && !/^[A-Za-z0-9+/]*={0,2}$/.test(asset.pcmF32Base64)) {
      throw new TypeError("Invalid portable sample asset");
    }
    let bytes;
    if (typeof atob === "function") {
      const binary = atob(asset.pcmF32Base64);
      if (binary.length !== asset.frames * 8) throw new TypeError("Invalid PCM byte count");
      bytes = new Uint8Array(binary.length);
      for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
    } else {
      bytes = new Uint8Array(asset.frames * 8);
      let position = 0;
      for (let index = 0; index < asset.pcmF32Base64.length; index += 4) {
        const part = asset.pcmF32Base64.slice(index, index + 4);
        const value = BASE64.indexOf(part[0]) << 18 | BASE64.indexOf(part[1]) << 12 | (part[2] === "=" ? 0 : BASE64.indexOf(part[2])) << 6 | (part[3] === "=" ? 0 : BASE64.indexOf(part[3]));
        bytes[position++] = value >>> 16;
        if (part[2] !== "=") bytes[position++] = value >>> 8;
        if (part[3] !== "=") bytes[position++] = value;
      }
      if (position !== bytes.length) throw new TypeError("Invalid PCM byte count");
    }
    if (!knownValid && encodedBytes(bytes) !== asset.pcmF32Base64) {
      throw new TypeError("Noncanonical PCM encoding");
    }
    return bytes;
  }
  function validateSampleAsset(asset) {
    asset = checkAssetMetadata(asset);
    if (validatedPayloads.has(asset.pcmF32Base64)) return asset;
    const bytes = decodeBytes(asset, false);
    const view = new DataView(bytes.buffer);
    for (let index = 0; index < asset.frames * 2; index++) {
      if (!Number.isFinite(view.getFloat32(index * 4, true))) throw new TypeError("Nonfinite PCM sample");
    }
    rememberPayload(asset.pcmF32Base64);
    return asset;
  }
  function decodeSampleAsset(asset) {
    asset = checkAssetMetadata(asset);
    const knownValid = validatedPayloads.has(asset.pcmF32Base64);
    const bytes = decodeBytes(asset, knownValid);
    const view = new DataView(bytes.buffer);
    const stereo2 = new Float32Array(asset.frames * 2);
    for (let index = 0; index < stereo2.length; index++) {
      const value = view.getFloat32(index * 4, true);
      if (!Number.isFinite(value)) throw new TypeError("Nonfinite PCM sample");
      stereo2[index] = value;
    }
    rememberPayload(asset.pcmF32Base64);
    return { nodeId: asset.nodeId, sourceRate: asset.sourceRate, stereo: stereo2 };
  }

  // packages/manifold/graph-workspace.js
  var GraphContractError = class extends Error {
    constructor(code, message, details = {}) {
      super(message);
      this.name = "GraphContractError";
      this.code = code;
      this.details = details;
    }
  };
  var fail = (code, message, details) => {
    throw new GraphContractError(code, message, details);
  };
  var stable = (value) => {
    if (value && typeof value === "object") {
      for (const child of Object.values(value)) stable(child);
      Object.freeze(value);
    }
    return value;
  };
  var copy = (value) => structuredClone(value);
  var specPorts = (spec) => ({
    inputs: spec.inputNames.map((name3, i2) => spec.inputParameters?.[i2] == null ? { name: name3, signal: spec.inputs[i2] } : { name: name3, signal: spec.inputs[i2], parameter: spec.inputParameters[i2] }),
    outputs: spec.outputNames.map((name3, i2) => ({ name: name3, signal: spec.outputs[i2] }))
  });
  var nodePorts = (node2) => specPorts(configuredWorkspaceType(node2));
  var nodeParameters = (node2) => configuredWorkspaceType(node2).parameters ?? [];
  var compareEdge = (a2, b) => a2.to - b.to || a2.inputPort - b.inputPort;
  var record = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
  var utf8ByteLength = (value) => {
    let length = 0;
    for (const char of value) {
      const code = char.codePointAt(0);
      if (code >= 55296 && code <= 57343) return Infinity;
      length += code < 128 ? 1 : code < 2048 ? 2 : code < 65536 ? 3 : 4;
    }
    return length;
  };
  var exactKeys = (value, keys) => record(value) && Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));
  var describe = (type, spec) => stable({ type, ...copy(spec), ...specPorts(WORKSPACE_TYPES[type]) });
  var endpointPath = /^\/[A-Za-z0-9_-]+(?:\/[A-Za-z0-9_-]+)*$/;
  var comparePath = (a2, b) => a2.path < b.path ? -1 : a2.path > b.path ? 1 : 0;
  var validArguments = (type, node2) => Object.entries(PORT_CATALOG[type].args).every(([key, value]) => {
    const field2 = Object.values(PORT_CATALOG[type].configuration).find((field3) => field3.argument === key);
    return field2 ? Number.isFinite(node2[key]) && node2[key] >= field2.min && node2[key] <= (field2.max ?? Infinity) && (type !== "mixer" || key !== "a" || validMixerInputs(node2[key])) && (!["loop-capture", "retrospective-capture"].includes(type) || key !== "a" || node2[key] > 0) : node2[key] === value;
  });
  var configuredNode = (type, node2, config) => {
    if (!record(config)) fail("invalid-configuration", "Constructor configuration must be an object");
    const result = { ...node2 };
    for (const [name3, value] of Object.entries(config)) {
      const field2 = PORT_CATALOG[type].configuration[name3];
      if (!Object.hasOwn(PORT_CATALOG[type].configuration, name3) || !Number.isFinite(value) || value < field2.min || value > (field2.max ?? Infinity) || type === "mixer" && name3 === "inputs" && !validMixerInputs(value) || name3 === "capacitySeconds" && value <= 0) fail("invalid-configuration", `Invalid ${type} constructor field ${name3}`);
      result[field2.argument] = value;
    }
    return result;
  };
  function validateIoLayout(layout, nodes) {
    if (!exactKeys(layout, ["version", "inputs", "outputs", "inputBindings", "outputBindings"]) || layout.version !== 1) {
      fail("invalid-io", "Expected an I/O layout version 1");
    }
    const types2 = new Map(nodes.map((node2) => [node2.id, node2.type]));
    for (const [direction, buses] of [["inputs", layout.inputs], ["outputs", layout.outputs]]) {
      if (!Array.isArray(buses)) fail("invalid-io", "Expected audio buses");
      const ids = /* @__PURE__ */ new Set();
      let total = 0;
      for (const bus of buses) {
        if (!exactKeys(bus, ["id", "name", "channels", "optional"]) || typeof bus.id !== "string" || !/^[A-Za-z0-9_-]+$/.test(bus.id) || ids.has(bus.id) || typeof bus.name !== "string" || !bus.name || bus.name.trim() !== bus.name || !Number.isFinite(utf8ByteLength(bus.name)) || !Number.isSafeInteger(bus.channels) || bus.channels < 1 || typeof bus.optional !== "boolean" || direction === "outputs" && bus.optional) {
          fail("invalid-io", "Invalid or duplicate bus declaration");
        }
        ids.add(bus.id);
        total += bus.channels;
      }
      if (!Number.isSafeInteger(total)) fail("invalid-io", "Channel count cannot be represented exactly");
    }
    if (!Array.isArray(layout.inputBindings) || layout.inputBindings.length > nodes.length || !Array.isArray(layout.outputBindings) || layout.outputBindings.length !== layout.outputs.reduce((sum, bus) => sum + bus.channels, 0)) {
      fail("invalid-io", "I/O bindings do not match declared channels");
    }
    const bound = /* @__PURE__ */ new Set();
    for (const binding of layout.inputBindings) {
      if (!exactKeys(binding, ["nodeId", "channels"]) || !Number.isInteger(binding.nodeId) || !["input.raw", "input.sidechain", "input.monitor"].includes(types2.get(binding.nodeId)) || bound.has(binding.nodeId) || !Array.isArray(binding.channels) || binding.channels.length !== 2) {
        fail("invalid-io", "Input binding needs two explicit kernel lanes");
      }
      bound.add(binding.nodeId);
      for (const route of binding.channels) {
        if (route === null) continue;
        if (!exactKeys(route, ["bus", "channel"]) || !Number.isInteger(route.bus) || route.bus < 0 || !Number.isInteger(route.channel) || route.channel < 0 || !layout.inputs[route.bus] || route.channel >= layout.inputs[route.bus].channels) {
          fail("invalid-io", "Input channel route is outside its declared bus");
        }
      }
    }
    for (const node2 of nodes) if (["input.raw", "input.sidechain", "input.monitor"].includes(node2.type) && !bound.has(node2.id)) {
      fail("invalid-io", "Every host input node needs an explicit binding, including silence");
    }
    for (const route of layout.outputBindings) {
      if (route === null) continue;
      if (!exactKeys(route, ["nodeId", "outputPort", "channel"]) || !Number.isInteger(route.nodeId) || !Number.isInteger(route.outputPort) || route.outputPort < 0 || !Number.isInteger(route.channel) || route.channel < 0 || route.channel > 1 || PORT_CATALOG[types2.get(route.nodeId)]?.outputs[route.outputPort]?.signal !== "audio") {
        fail("invalid-io", "Output route needs an existing audio port and kernel lane");
      }
    }
    return stable(copy(layout));
  }
  var CAPTURE_WINDOW_FIELDS = [
    "captureWindowSeconds",
    "captureWindowMode",
    "captureWindowBars",
    "captureTempoBpm",
    "captureTimeSignatureNumerator",
    "captureTimeSignatureDenominator"
  ];
  var validCaptureWindow = (settings) => {
    if (!record(settings) || Object.keys(settings).some((key) => !CAPTURE_WINDOW_FIELDS.includes(key))) return false;
    const mode = settings.captureWindowMode ?? "seconds";
    const seconds = settings.captureWindowSeconds;
    const bars = settings.captureWindowBars;
    const tempo = settings.captureTempoBpm;
    const numerator = settings.captureTimeSignatureNumerator;
    const denominator = settings.captureTimeSignatureDenominator;
    return ["seconds", "bars", "free"].includes(mode) && (seconds === void 0 || Number.isFinite(seconds) && seconds > 0) && (bars === void 0 || Number.isFinite(bars) && bars > 0) && (tempo === void 0 || Number.isFinite(tempo) && tempo >= 20 && tempo <= 300) && (mode !== "bars" || bars !== void 0 && tempo !== void 0) && (numerator === void 0 && denominator === void 0 || Number.isInteger(numerator) && numerator >= 1 && numerator <= 128 && Number.isInteger(denominator) && denominator >= 1 && denominator <= 128);
  };
  function validateNamedInstances(signal, instances) {
    if (!Array.isArray(instances)) {
      fail("invalid-instances", "Expected named instances");
    }
    const nodes = new Set(signal.nodes.map((node2) => node2.id));
    const paths = /* @__PURE__ */ new Set();
    const targets = /* @__PURE__ */ new Set();
    return stable(instances.map((entry) => {
      if (!exactKeys(entry, ["path", "nodeId"]) || typeof entry.path !== "string" || !endpointPath.test(entry.path) || !Number.isInteger(entry.nodeId) || !nodes.has(entry.nodeId) || paths.has(entry.path) || targets.has(entry.nodeId)) {
        fail("invalid-instance", "Named instance must bind one unique path to one existing node");
      }
      paths.add(entry.path);
      targets.add(entry.nodeId);
      return copy(entry);
    }).sort(comparePath));
  }
  function validateParameterEndpoints(signal, endpoints) {
    if (!Array.isArray(endpoints)) {
      fail("invalid-endpoints", "Expected parameter endpoints");
    }
    const nodes = new Map(signal.nodes.map((node2) => [node2.id, node2]));
    const parameters2 = new Map(signal.initialParameters.map((entry) => [`${entry.nodeId}:${entry.id}`, entry.value]));
    const paths = /* @__PURE__ */ new Set();
    const targets = /* @__PURE__ */ new Set();
    const result = [];
    for (const entry of endpoints) {
      if (!exactKeys(entry, ["path", "kind", "nodeId", "id", "min", "max", "default"]) || entry.kind !== "parameter" || typeof entry.path !== "string" || !endpointPath.test(entry.path) || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id) || !Number.isFinite(entry.min) || !Number.isFinite(entry.max) || !Number.isFinite(entry.default) || Math.fround(entry.min) >= Math.fround(entry.max) || entry.default < entry.min || entry.default > entry.max) {
        fail("invalid-endpoint", "Parameter endpoint has an invalid path, shape, or range");
      }
      const target = `${entry.nodeId}:${entry.id}`;
      const node2 = nodes.get(entry.nodeId);
      const spec = node2 && nodeParameters(node2).find((parameter2) => parameter2.id === entry.id);
      if (!spec || !parameters2.has(target) || entry.min < spec.min || entry.max > spec.max || Math.fround(parameters2.get(target)) < Math.fround(entry.min) || Math.fround(parameters2.get(target)) > Math.fround(entry.max) || spec.discrete && [entry.min, entry.max, entry.default].some((value) => !Number.isInteger(value))) {
        fail("invalid-endpoint-target", `Endpoint ${entry.path} does not bind a compatible graph parameter`);
      }
      if (paths.has(entry.path) || targets.has(target)) {
        fail("duplicate-endpoint", "Endpoint paths and parameter targets must be unique");
      }
      paths.add(entry.path);
      targets.add(target);
      result.push(copy(entry));
    }
    return stable(result.sort(comparePath));
  }
  function validateHostAssignments(assignments) {
    if (!Array.isArray(assignments)) fail("invalid-host-assignments", "Expected host assignments");
    const slots = /* @__PURE__ */ new Set(), paths = /* @__PURE__ */ new Set();
    return stable(assignments.map((entry) => {
      if (!exactKeys(entry, ["slot", "path"]) && !exactKeys(entry, ["slot"]) || !Number.isInteger(entry.slot) || entry.slot < 0 || entry.slot > 4294967295 - 16777216 || entry.path !== void 0 && (typeof entry.path !== "string" || !endpointPath.test(entry.path) || paths.has(entry.path)) || slots.has(entry.slot)) {
        fail("invalid-host-assignment", "Host assignments need unique slots and authored paths");
      }
      slots.add(entry.slot);
      if (entry.path !== void 0) paths.add(entry.path);
      return copy(entry);
    }).sort((a2, b) => a2.slot - b.slot));
  }
  function validateHostBindings(signal, bindings) {
    if (!Array.isArray(bindings)) {
      fail("invalid-host-bindings", "Expected host bindings");
    }
    const parameters2 = new Set(signal.initialParameters.map((entry) => `${entry.nodeId}:${entry.id}`));
    const slots = /* @__PURE__ */ new Set();
    const targets = /* @__PURE__ */ new Set();
    return stable(bindings.map((entry) => {
      if (!exactKeys(entry, ["slot", "nodeId", "id"]) || !Number.isInteger(entry.slot) || entry.slot < 0 || entry.slot > 4294967295 - 16777216 || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id)) {
        fail("invalid-host-binding", "Host binding has invalid fields");
      }
      const target = `${entry.nodeId}:${entry.id}`;
      if (!parameters2.has(target) || slots.has(entry.slot) || targets.has(target)) {
        fail("invalid-host-binding", "Host slot and graph parameter must each be unique");
      }
      slots.add(entry.slot);
      targets.add(target);
      return copy(entry);
    }).sort((a2, b) => a2.slot - b.slot));
  }
  function validateProjectControls(controls, endpoints = []) {
    if (!Array.isArray(controls)) {
      fail("invalid-controls", "Expected project controls");
    }
    const paths = new Set(endpoints.map((entry) => entry.path));
    return stable(controls.map((entry) => {
      if (!exactKeys(entry, ["path", "min", "max", "default", "value", "discrete"]) || typeof entry.path !== "string" || !endpointPath.test(entry.path) || !Number.isFinite(entry.min) || !Number.isFinite(entry.max) || !Number.isFinite(entry.default) || !Number.isFinite(entry.value) || [entry.min, entry.max, entry.default, entry.value].some((value) => Math.abs(value) > 34028234663852886e22) || Math.fround(entry.min) >= Math.fround(entry.max) || entry.default < entry.min || entry.default > entry.max || entry.value < entry.min || entry.value > entry.max || typeof entry.discrete !== "boolean" || entry.discrete && [entry.min, entry.max, entry.default, entry.value].some((value) => !Number.isInteger(value)) || paths.has(entry.path)) {
        fail("invalid-control", "Project control has an invalid path, range, or value");
      }
      paths.add(entry.path);
      return copy(entry);
    }).sort(comparePath));
  }
  function listPrimitives() {
    return stable(Object.entries(WORKSPACE_TYPES).map(([type, spec]) => describe(type, spec)));
  }
  function getPrimitive(type) {
    const spec = Object.hasOwn(WORKSPACE_TYPES, type) ? WORKSPACE_TYPES[type] : void 0;
    if (!spec) fail("unknown-type", `Unknown primitive: ${type}`, { type });
    return describe(type, spec);
  }
  var PortRef = class {
    constructor(graph, id, generation, direction, index, description) {
      Object.defineProperty(this, "graph", { value: graph });
      this.nodeId = id;
      this.generation = generation;
      this.direction = direction;
      this.index = index;
      this.name = description.name;
      this.signal = description.signal;
      Object.freeze(this);
    }
  };
  var ParameterRef = class {
    constructor(node2, name3) {
      Object.defineProperty(this, "node", { value: node2 });
      this.name = name3;
      Object.freeze(this);
    }
    get description() {
      const description = this.node.graph.describeNode(this.node).parameters.find((p) => p.name === this.name);
      if (!description) fail("unknown-parameter", `${this.node.type} has no named parameter ${this.name}`);
      return description;
    }
    set(value) {
      this.node.graph.setParameter(this.node, this.description.id, value);
      return this;
    }
    expose({ path, min, max, default: initial }) {
      const id = this.description.id;
      const candidate = this.node.graph.fork();
      const node2 = candidate.find(this.node.id);
      candidate.setParameter(node2, id, initial);
      candidate.registerParameter(path, node2, id, { min, max, default: initial });
      this.node.graph.setParameter(this.node, id, initial);
      this.node.graph.registerParameter(path, this.node, id, { min, max, default: initial });
      return this;
    }
  };
  var _NodeHandle_instances, port_fn;
  var NodeHandle = class {
    constructor(graph, id, generation, type) {
      __privateAdd(this, _NodeHandle_instances);
      Object.defineProperty(this, "graph", { value: graph });
      this.id = id;
      this.generation = generation;
      this.type = type;
      Object.freeze(this);
    }
    input(name3) {
      return __privateMethod(this, _NodeHandle_instances, port_fn).call(this, "inputs", name3);
    }
    output(name3) {
      return __privateMethod(this, _NodeHandle_instances, port_fn).call(this, "outputs", name3);
    }
    parameter(name3) {
      const names = this.graph.describeNode(this).parameters.map((p) => p.name).filter(Boolean);
      if (!names.includes(name3)) fail("unknown-parameter", `${this.type} has no named parameter ${name3}; available: ${names.join(", ") || "numeric parameters only"}`);
      return new ParameterRef(this, name3);
    }
  };
  _NodeHandle_instances = new WeakSet();
  port_fn = function(direction, name3) {
    this.graph.assertHandle(this);
    const ports = this.graph.describeNode(this)[direction];
    const index = ports.findIndex((port2) => port2.name === name3);
    if (index < 0) fail(
      "unknown-port",
      `${this.type} has no ${direction} port ${name3}`,
      { nodeId: this.id, direction, name: name3 }
    );
    return new PortRef(this.graph, this.id, this.generation, direction, index, ports[index]);
  };
  function parameterValue(project, path) {
    const endpoint = project.endpoints?.find((entry) => entry.path === path);
    if (!endpoint) fail("missing-endpoint", `Unknown parameter ${path}`);
    const parameter2 = project.signal.initialParameters.find((entry) => entry.nodeId === endpoint.nodeId && entry.id === endpoint.id);
    if (!parameter2) fail("missing-parameter", `No accepted value for ${path}`);
    return parameter2.value;
  }
  var _nodes, _edges, _parameters, _omittedParameters, _endpoints, _hostBindings, _hostAssignments, _explicitHostBindings, _controls, _instances, _assets, _targets, _sampleBindings, _generations, _revision, _inputSource, _captureSources, _defaultCaptureSourceId, _selectedCaptureSourceId, _selectedCaptureNodeId, _sidechainSource, _captureWindow, _io, _GraphWorkspace_instances, insert_fn, assertPort_fn;
  var _GraphWorkspace = class _GraphWorkspace {
    constructor() {
      __privateAdd(this, _GraphWorkspace_instances);
      __privateAdd(this, _nodes, /* @__PURE__ */ new Map());
      __privateAdd(this, _edges, /* @__PURE__ */ new Map());
      __privateAdd(this, _parameters, /* @__PURE__ */ new Map());
      __privateAdd(this, _omittedParameters, /* @__PURE__ */ new Set());
      __privateAdd(this, _endpoints, /* @__PURE__ */ new Map());
      __privateAdd(this, _hostBindings, /* @__PURE__ */ new Map());
      __privateAdd(this, _hostAssignments, /* @__PURE__ */ new Map());
      __privateAdd(this, _explicitHostBindings, false);
      __privateAdd(this, _controls, /* @__PURE__ */ new Map());
      __privateAdd(this, _instances, /* @__PURE__ */ new Map());
      __privateAdd(this, _assets, /* @__PURE__ */ new Map());
      __privateAdd(this, _targets, /* @__PURE__ */ new Map());
      __privateAdd(this, _sampleBindings, /* @__PURE__ */ new Map());
      __privateAdd(this, _generations, /* @__PURE__ */ new Map());
      __privateAdd(this, _revision, 0);
      __privateAdd(this, _inputSource, "none");
      __privateAdd(this, _captureSources, []);
      __privateAdd(this, _defaultCaptureSourceId, null);
      __privateAdd(this, _selectedCaptureSourceId, null);
      __privateAdd(this, _selectedCaptureNodeId, null);
      __privateAdd(this, _sidechainSource);
      __privateAdd(this, _captureWindow, {});
      __privateAdd(this, _io, null);
      __privateMethod(this, _GraphWorkspace_instances, insert_fn).call(this, 1, "input.raw");
      __privateMethod(this, _GraphWorkspace_instances, insert_fn).call(this, 3, "output");
    }
    get revision() {
      return __privateGet(this, _revision);
    }
    get input() {
      return this.find(1);
    }
    get output() {
      return this.find(3);
    }
    get ioLayout() {
      return __privateGet(this, _io);
    }
    setIoLayout(layout) {
      const checked = validateIoLayout(layout, [...__privateGet(this, _nodes).values()]);
      __privateSet(this, _io, checked);
      __privateWrapper(this, _revision)._++;
      return this;
    }
    setInputSource(source14) {
      if (__privateGet(this, _io)) fail("declared-io", "Use declared input buses instead of the legacy input recipe");
      if (!["none", "external"].includes(source14)) {
        fail("invalid-input-source", "Input source must be external or none");
      }
      if (__privateGet(this, _inputSource) !== source14) {
        __privateSet(this, _inputSource, source14);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    setSidechainSource(source14) {
      if (__privateGet(this, _io)) fail("declared-io", "Use declared input buses instead of the legacy sidechain recipe");
      if (!["none", "oscillator", "microphone"].includes(source14)) {
        fail("invalid-sidechain-source", "Sidechain source must be none, oscillator, or microphone");
      }
      if (__privateGet(this, _sidechainSource) !== source14) {
        __privateSet(this, _sidechainSource, source14);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    configureCaptureWindow(settings) {
      if (!validCaptureWindow(settings)) {
        fail("invalid-capture-window", "Capture window settings are outside the supported range");
      }
      __privateSet(this, _captureWindow, copy(settings));
      __privateWrapper(this, _revision)._++;
      return this;
    }
    registerCaptureSource(handle, name3, kind = "custom", id = null) {
      this.assertHandle(handle);
      if (!["loop-capture", "retrospective-capture"].includes(handle.type) || typeof name3 !== "string" || !name3 || name3.trim() !== name3 || name3.length > 80 || !["input", "sidechain", "layer", "custom"].includes(kind) || __privateGet(this, _captureSources).some((source14) => source14.nodeId === handle.id)) {
        fail("invalid-capture-source", "Capture source needs a unique prepared capture node, name, and kind");
      }
      const used = new Set(__privateGet(this, _captureSources).map((source14) => source14.id));
      const sourceId = id ?? Array.from({ length: 256 }, (_, candidate) => candidate).find((candidate) => !used.has(candidate));
      if (!Number.isInteger(sourceId) || sourceId < 0 || sourceId > 255 || used.has(sourceId)) {
        fail("invalid-capture-source", "Capture source ID must be a unique byte");
      }
      __privateGet(this, _captureSources).push({ id: sourceId, nodeId: handle.id, name: name3, kind });
      __privateGet(this, _defaultCaptureSourceId) ?? __privateSet(this, _defaultCaptureSourceId, sourceId);
      __privateGet(this, _selectedCaptureSourceId) ?? __privateSet(this, _selectedCaptureSourceId, sourceId);
      __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source14) => source14.id === __privateGet(this, _selectedCaptureSourceId)).nodeId);
      __privateWrapper(this, _revision)._++;
      return this;
    }
    selectCaptureSource(id) {
      if (!__privateGet(this, _captureSources).some((source14) => source14.id === id)) {
        fail("unknown-capture-source", "Capture source ID is not registered");
      }
      if (__privateGet(this, _selectedCaptureSourceId) !== id) {
        __privateSet(this, _selectedCaptureSourceId, id);
        __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source14) => source14.id === id).nodeId);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    listCaptureSources() {
      return stable(__privateGet(this, _captureSources).map(copy));
    }
    static fromProject(project) {
      if (!record(project) || Object.keys(project).some((key) => !["format", "schemaVersion", "projectId", "signal", "endpoints", "hostBindings", "hostAssignments", "controls", "instances", "assets", "sampleBindings", "targets", "liveAuthoring"].includes(key)) || ["format", "schemaVersion", "projectId", "signal"].some((key) => !Object.hasOwn(project, key)) || project.format !== "manifold.project" || project.schemaVersion !== 1 || project.projectId !== "manifold.graph-workspace") {
        fail("unsupported-project", "Expected a plain graph-workspace project version 1");
      }
      const signal = project.signal;
      const required = ["inputs", "outputs", "nodes", "connections", "initialParameters"];
      const keys = Object.keys(signal ?? {});
      if (!record(signal) || required.some((key) => !Object.hasOwn(signal, key)) || keys.some((key) => ![
        ...required,
        "io",
        "inputSource",
        "sidechainSource",
        "captureSources",
        "defaultCaptureSourceId",
        "selectedCaptureSourceId",
        "selectedCaptureNodeId",
        ...CAPTURE_WINDOW_FIELDS
      ].includes(key)) || signal.io === void 0 && (signal.inputs !== 2 || signal.outputs !== 2) || !["none", "external"].includes(signal.inputSource ?? "none") || signal.sidechainSource !== void 0 && !["none", "oscillator", "microphone"].includes(signal.sidechainSource) || !Array.isArray(signal.nodes) || !Array.isArray(signal.connections) || !Array.isArray(signal.initialParameters)) {
        fail("unsupported-project-fields", "Expected a stereo graph with supported project fields");
      }
      if (signal.nodes.length < 2) {
        fail("project-size", "Graph needs input and output boundaries");
      }
      const graph = new _GraphWorkspace();
      __privateSet(graph, _inputSource, signal.inputSource ?? "none");
      __privateSet(graph, _sidechainSource, signal.sidechainSource);
      __privateSet(graph, _captureWindow, Object.fromEntries(CAPTURE_WINDOW_FIELDS.filter((key) => signal[key] !== void 0).map((key) => [key, signal[key]])));
      if (!validCaptureWindow(__privateGet(graph, _captureWindow))) {
        fail("invalid-capture-window", "Project capture window settings are invalid");
      }
      const seen = /* @__PURE__ */ new Set();
      for (const node2 of signal.nodes) {
        const spec = record(node2) && Object.hasOwn(WORKSPACE_TYPES, node2.type) ? WORKSPACE_TYPES[node2.type] : void 0;
        if (!spec || !Number.isInteger(node2.id) || node2.id < 1 || node2.id > 4294967295 || seen.has(node2.id) || !exactKeys(node2, ["id", "type", ...Object.keys(spec.args)]) || !validArguments(node2.type, node2)) {
          fail("invalid-project-node", "Project has an unknown, duplicate, or invalid graph node");
        }
        seen.add(node2.id);
        if (node2.id === 1 || node2.id === 3) {
          if (node2.type !== (node2.id === 1 ? "input.raw" : "output")) {
            fail("invalid-project-boundary", "Project boundary IDs have the wrong type");
          }
        } else {
          const config = Object.fromEntries(Object.entries(PORT_CATALOG[node2.type].configuration).map(([name3, field2]) => [name3, node2[field2.argument]]));
          graph.add(node2.type, { id: node2.id, config });
        }
      }
      if (!seen.has(1) || !seen.has(3)) fail("missing-project-boundary", "Project needs input and output boundary nodes");
      if (signal.captureSources !== void 0 || signal.defaultCaptureSourceId !== void 0 || signal.selectedCaptureSourceId !== void 0) {
        if (!Array.isArray(signal.captureSources) || signal.captureSources.length < 1) {
          fail("invalid-capture-sources", "Project capture registry must contain a source");
        }
        for (const source14 of signal.captureSources) {
          if (!exactKeys(source14, ["id", "nodeId", "name", "kind"])) {
            fail("invalid-capture-source", "Project capture source has invalid fields");
          }
          const handle = graph.find(source14.nodeId);
          if (!handle) fail("invalid-capture-source", "Project capture source node is missing");
          graph.registerCaptureSource(handle, source14.name, source14.kind, source14.id);
        }
        if (!__privateGet(graph, _captureSources).some((source14) => source14.id === signal.defaultCaptureSourceId) || !__privateGet(graph, _captureSources).some((source14) => source14.id === signal.selectedCaptureSourceId && source14.nodeId === signal.selectedCaptureNodeId)) {
          fail("invalid-capture-source", "Project capture selection does not match its registry");
        }
        __privateSet(graph, _defaultCaptureSourceId, signal.defaultCaptureSourceId);
        graph.selectCaptureSource(signal.selectedCaptureSourceId);
      } else if (signal.selectedCaptureNodeId !== void 0) {
        const handle = graph.find(signal.selectedCaptureNodeId);
        if (!handle || !["loop-capture", "retrospective-capture"].includes(handle.type)) {
          fail("invalid-capture-source", "Selected capture node is missing");
        }
        __privateSet(graph, _selectedCaptureNodeId, signal.selectedCaptureNodeId);
      }
      if (project.assets !== void 0) {
        if (!Array.isArray(project.assets)) {
          fail("invalid-assets", "Expected PCM assets");
        }
        for (const asset of project.assets) {
          const node2 = graph.find(asset?.nodeId);
          if (!node2 || !PCM_ASSET_TYPES.has(node2.type) || __privateGet(graph, _assets).has(node2.id)) {
            fail("invalid-asset-node", "PCM asset needs a unique compatible graph node");
          }
          let portable;
          try {
            portable = validateSampleAsset(asset);
          } catch {
            fail("invalid-asset", "Sample asset has invalid metadata or PCM");
          }
          if (portable.nodeId !== node2.id) fail("invalid-asset-node", "PCM asset node changed during validation");
          __privateGet(graph, _assets).set(node2.id, portable);
        }
      }
      if (project.targets !== void 0) {
        if (!Array.isArray(project.targets)) fail("invalid-targets", "Expected partial targets");
        for (const target of project.targets) {
          const node2 = graph.find(target?.nodeId);
          if (!node2) fail("invalid-target-node", "Partial target needs a graph node");
          const validated = validatePartialTarget(node2, target);
          const key = `${node2.id}:${validated.target}`;
          if (__privateGet(graph, _targets).has(key)) fail("invalid-target-node", "One partial set per node target");
          __privateGet(graph, _targets).set(key, validated);
        }
      }
      if (project.sampleBindings !== void 0) {
        if (!Array.isArray(project.sampleBindings)) {
          fail("invalid-sample-bindings", "Expected sample bindings");
        }
        for (const binding of project.sampleBindings) {
          if (!exactKeys(binding, ["sourceNodeId", "nodeId"]) || !Number.isInteger(binding.sourceNodeId) || !Number.isInteger(binding.nodeId) || !__privateGet(graph, _assets).has(binding.sourceNodeId) || graph.find(binding.sourceNodeId)?.type !== "sample-region" || graph.find(binding.nodeId)?.type !== "sample-region" || binding.sourceNodeId === binding.nodeId || __privateGet(graph, _assets).has(binding.nodeId) || __privateGet(graph, _sampleBindings).has(binding.nodeId)) {
            fail("invalid-sample-binding", "Sample binding needs one source asset and a distinct unbound region");
          }
          __privateGet(graph, _sampleBindings).set(binding.nodeId, binding.sourceNodeId);
        }
      }
      for (const edge of signal.connections) {
        if (!(exactKeys(edge, ["from", "to", "inputPort"]) || exactKeys(edge, ["from", "outputPort", "to", "inputPort"])) || !Number.isInteger(edge.from) || !Number.isInteger(edge.to) || !Number.isInteger(edge.inputPort) || !Number.isInteger(edge.outputPort ?? 0)) {
          fail("invalid-project-edge", "Project connection has invalid indices or fields");
        }
        const from = graph.find(edge.from);
        const to = graph.find(edge.to);
        const output2 = from && graph.describeNode(from).outputs[edge.outputPort ?? 0];
        const input = to && graph.describeNode(to).inputs[edge.inputPort];
        if (!output2 || !input) fail("invalid-project-edge", "Project connection refers to a missing node or port");
        graph.connect(from.output(output2.name), to.input(input.name));
      }
      const parameters2 = /* @__PURE__ */ new Set();
      for (const entry of signal.initialParameters) {
        if (!exactKeys(entry, ["nodeId", "id", "value"]) || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id)) {
          fail("invalid-project-parameter", "Project parameter has invalid fields");
        }
        const handle = graph.find(entry.nodeId);
        const key = `${entry.nodeId}:${entry.id}`;
        if (!handle || parameters2.has(key) || !__privateGet(graph, _parameters).has(key)) {
          fail("invalid-project-parameter", "Project parameter is unknown or repeated");
        }
        parameters2.add(key);
        graph.setParameter(handle, entry.id, entry.value);
      }
      for (const key of __privateGet(graph, _parameters).keys()) {
        if (parameters2.has(key)) continue;
        const [nodeId, id] = key.split(":").map(Number);
        if (graph.find(nodeId)?.type === "sample-region" && id >= 9 && id <= 11) {
          __privateGet(graph, _omittedParameters).add(key);
        } else {
          fail("missing-project-parameter", "Project must specify every initial parameter");
        }
      }
      for (const endpoint of validateParameterEndpoints(graph.snapshot(), project.endpoints ?? [])) {
        __privateGet(graph, _endpoints).set(endpoint.path, endpoint);
      }
      __privateSet(graph, _explicitHostBindings, Object.hasOwn(project, "hostBindings") || Object.hasOwn(project, "hostAssignments"));
      for (const assignment of validateHostAssignments(project.hostAssignments ?? [])) {
        __privateGet(graph, _hostAssignments).set(assignment.slot, assignment);
      }
      for (const binding of validateHostBindings(graph.snapshot(), project.hostBindings ?? [])) {
        const assignment = __privateGet(graph, _hostAssignments).get(binding.slot);
        const endpoint = assignment && graph.findParameter(assignment.path);
        if (assignment?.path !== void 0 && (!endpoint || endpoint.nodeId !== binding.nodeId || endpoint.id !== binding.id))
          fail("reserved-host-slot", `Automation slot belongs to ${assignment.path}`);
        __privateGet(graph, _hostBindings).set(binding.slot, binding);
      }
      for (const control of validateProjectControls(project.controls ?? [], project.endpoints ?? [])) {
        __privateGet(graph, _controls).set(control.path, control);
      }
      for (const instance of validateNamedInstances(graph.snapshot(), project.instances ?? [])) {
        __privateGet(graph, _instances).set(instance.path, instance.nodeId);
      }
      if (signal.io !== void 0) {
        graph.setIoLayout(signal.io);
        if (signal.inputs !== signal.io.inputs.reduce((sum, b) => sum + b.channels, 0) || signal.outputs !== signal.io.outputs.reduce((sum, b) => sum + b.channels, 0)) fail("invalid-io", "I/O channel totals disagree");
      }
      graph.toProject();
      __privateSet(graph, _revision, 0);
      return graph;
    }
    /** Clone document state without decoding immutable sample assets again. */
    fork() {
      const next = new _GraphWorkspace();
      __privateSet(next, _nodes, new Map(__privateGet(this, _nodes)));
      __privateSet(next, _edges, new Map(__privateGet(this, _edges)));
      __privateSet(next, _parameters, new Map(__privateGet(this, _parameters)));
      __privateSet(next, _omittedParameters, new Set(__privateGet(this, _omittedParameters)));
      __privateSet(next, _endpoints, new Map(__privateGet(this, _endpoints)));
      __privateSet(next, _hostBindings, new Map(__privateGet(this, _hostBindings)));
      __privateSet(next, _hostAssignments, new Map(__privateGet(this, _hostAssignments)));
      __privateSet(next, _explicitHostBindings, __privateGet(this, _explicitHostBindings));
      __privateSet(next, _controls, new Map(__privateGet(this, _controls)));
      __privateSet(next, _instances, new Map(__privateGet(this, _instances)));
      __privateSet(next, _assets, new Map(__privateGet(this, _assets)));
      __privateSet(next, _targets, new Map(__privateGet(this, _targets)));
      __privateSet(next, _sampleBindings, new Map(__privateGet(this, _sampleBindings)));
      __privateSet(next, _generations, new Map(__privateGet(this, _generations)));
      __privateSet(next, _revision, __privateGet(this, _revision));
      __privateSet(next, _inputSource, __privateGet(this, _inputSource));
      __privateSet(next, _captureSources, __privateGet(this, _captureSources).map(copy));
      __privateSet(next, _defaultCaptureSourceId, __privateGet(this, _defaultCaptureSourceId));
      __privateSet(next, _selectedCaptureSourceId, __privateGet(this, _selectedCaptureSourceId));
      __privateSet(next, _selectedCaptureNodeId, __privateGet(this, _selectedCaptureNodeId));
      __privateSet(next, _sidechainSource, __privateGet(this, _sidechainSource));
      __privateSet(next, _captureWindow, copy(__privateGet(this, _captureWindow)));
      __privateSet(next, _io, __privateGet(this, _io));
      return next;
    }
    setSampleAsset(handle, stereo2, sourceRate, label2 = "") {
      this.assertHandle(handle);
      if (!PCM_ASSET_TYPES.has(handle.type)) {
        fail("invalid-asset-node", "PCM needs a compatible sample or loop node");
      }
      if (__privateGet(this, _sampleBindings).has(handle.id)) {
        fail("invalid-asset-node", "Remove the shared sample binding before assigning PCM");
      }
      let asset;
      try {
        asset = encodeSampleAsset(handle.id, stereo2, sourceRate, label2);
      } catch {
        fail("invalid-asset", "Sample asset has invalid metadata or PCM");
      }
      __privateGet(this, _assets).set(handle.id, asset);
      __privateWrapper(this, _revision)._++;
      return this;
    }
    removeSampleAsset(handle) {
      this.assertHandle(handle);
      if (__privateGet(this, _assets).delete(handle.id)) {
        for (const [target, source14] of __privateGet(this, _sampleBindings)) {
          if (source14 === handle.id) __privateGet(this, _sampleBindings).delete(target);
        }
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    bindSampleAsset(source14, target) {
      this.assertHandle(source14);
      this.assertHandle(target);
      if (source14.type !== "sample-region" || target.type !== "sample-region" || source14.id === target.id || !__privateGet(this, _assets).has(source14.id) || __privateGet(this, _assets).has(target.id)) {
        fail("invalid-sample-binding", "Bind a region with PCM to a distinct unowned region");
      }
      if (__privateGet(this, _sampleBindings).get(target.id) !== source14.id) {
        __privateGet(this, _sampleBindings).set(target.id, source14.id);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    unbindSampleAsset(target) {
      this.assertHandle(target);
      if (__privateGet(this, _sampleBindings).delete(target.id)) __privateWrapper(this, _revision)._++;
      return this;
    }
    listSampleBindings() {
      return stable([...__privateGet(this, _sampleBindings)].sort((a2, b) => a2[0] - b[0]).map(([nodeId, sourceNodeId]) => ({ sourceNodeId, nodeId })));
    }
    listSampleAssets() {
      return stable([...__privateGet(this, _assets).values()].sort((a2, b) => a2.nodeId - b.nodeId).map(copy));
    }
    /** Author the partial set a sine bank (target 0) or Main voice bank target plays. */
    partials(handle, set) {
      this.assertHandle(handle);
      const validated = validatePartialTarget(handle, {
        nodeId: handle.id,
        target: set?.target ?? 0,
        fundamental: set?.fundamental,
        values: set?.values ?? (set?.partials ?? []).flatMap((partial) => Array.isArray(partial) ? partial : [partial.frequency, partial.amplitude, partial.phase ?? 0, partial.decay ?? partial.decayRate ?? 0])
      });
      __privateGet(this, _targets).set(`${handle.id}:${validated.target}`, validated);
      __privateWrapper(this, _revision)._++;
      return this;
    }
    removePartials(handle, target = 0) {
      this.assertHandle(handle);
      if (__privateGet(this, _targets).delete(`${handle.id}:${target}`)) __privateWrapper(this, _revision)._++;
      return this;
    }
    listPartialTargets() {
      return stable([...__privateGet(this, _targets).values()].sort((a2, b) => a2.nodeId - b.nodeId || a2.target - b.target).map(copy));
    }
    assertHandle(handle) {
      if (!(handle instanceof NodeHandle) || handle.graph !== this || __privateGet(this, _generations).get(handle.id) !== handle.generation || __privateGet(this, _nodes).get(handle.id)?.type !== handle.type) {
        fail("stale-handle", "Node handle does not refer to a current graph instance");
      }
    }
    /** Actual configured ports and parameters, shared by lookup and mutation. */
    describeNode(handle) {
      this.assertHandle(handle);
      const node2 = __privateGet(this, _nodes).get(handle.id);
      return stable({ ...copy(node2), ...copy(nodePorts(node2)), parameters: copy(nodeParameters(node2)) });
    }
    add(type, { id, config = {} } = {}) {
      getPrimitive(type);
      if (!Number.isInteger(id) || id < 1 || id > 4294967295 || __privateGet(this, _nodes).has(id)) {
        fail("invalid-id", "Node ID must be an unused integer in the unsigned 32-bit node ID format", { id });
      }
      if (type === "output" || id === 1 || id === 3) {
        fail("reserved-boundary", "Input and output boundary nodes have fixed IDs");
      }
      const node2 = configuredNode(type, { id, type, ...PORT_CATALOG[type].args }, config);
      const handle = __privateMethod(this, _GraphWorkspace_instances, insert_fn).call(this, id, type);
      __privateGet(this, _nodes).set(id, node2);
      if (type === "mixer") {
        const supported = new Set(nodeParameters(node2).map((parameter2) => parameter2.id));
        for (const [key, parameter2] of __privateGet(this, _parameters)) {
          if (parameter2.nodeId === id && !supported.has(parameter2.id)) __privateGet(this, _parameters).delete(key);
        }
        for (const parameter2 of nodeParameters(node2)) {
          const key = `${id}:${parameter2.id}`;
          if (!__privateGet(this, _parameters).has(key)) __privateGet(this, _parameters).set(key, { nodeId: id, id: parameter2.id, value: parameter2.default });
        }
      }
      __privateWrapper(this, _revision)._++;
      return handle;
    }
    /** Structural configuration: publish through a graph transaction while running. */
    configure(handle, config) {
      this.assertHandle(handle);
      const previous = __privateGet(this, _nodes).get(handle.id), next = configuredNode(handle.type, previous, config);
      if (Object.keys(next).some((key) => next[key] !== previous[key])) {
        if (handle.type === "mixer") {
          const supported = new Set(nodeParameters(next).map((parameter2) => parameter2.id));
          if ([...__privateGet(this, _edges).values()].some((edge) => edge.to === handle.id && edge.inputPort >= next.a) || [...__privateGet(this, _endpoints).values(), ...__privateGet(this, _hostBindings).values()].some((entry) => entry.nodeId === handle.id && !supported.has(entry.id))) {
            fail("configuration-in-use", "Remove cables and published parameters before removing their ports");
          }
          for (const [key, parameter2] of __privateGet(this, _parameters)) if (parameter2.nodeId === handle.id && !supported.has(parameter2.id)) {
            __privateGet(this, _parameters).delete(key);
            __privateGet(this, _omittedParameters).delete(key);
          }
          for (const parameter2 of nodeParameters(next)) {
            const key = `${handle.id}:${parameter2.id}`;
            if (!__privateGet(this, _parameters).has(key)) __privateGet(this, _parameters).set(key, { nodeId: handle.id, id: parameter2.id, value: parameter2.default });
          }
        }
        __privateGet(this, _nodes).set(handle.id, next);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    /** Capture rings only; PCM, staging and other kernels add host-specific costs. */
    captureRingBytes(sampleRate) {
      if (!Number.isFinite(sampleRate) || sampleRate <= 1 || !Number.isFinite(Math.fround(sampleRate))) {
        fail("invalid-sample-rate", "Resource preparation requires a finite sample rate");
      }
      let bytes = 0;
      for (const node2 of __privateGet(this, _nodes).values()) if (["loop-capture", "retrospective-capture"].includes(node2.type)) {
        bytes += Math.max(1, Math.round(Math.fround(Math.fround(sampleRate) * Math.fround(node2.a)))) * 8;
        if (!Number.isSafeInteger(bytes)) fail("resource-size-overflow", "Capture storage size cannot be represented");
      }
      return bytes;
    }
    find(id) {
      const node2 = __privateGet(this, _nodes).get(id);
      return node2 ? new NodeHandle(this, id, __privateGet(this, _generations).get(id), node2.type) : void 0;
    }
    connect(from, to) {
      __privateMethod(this, _GraphWorkspace_instances, assertPort_fn).call(this, from, "outputs");
      __privateMethod(this, _GraphWorkspace_instances, assertPort_fn).call(this, to, "inputs");
      if (from.signal !== to.signal) {
        fail(
          "signal-mismatch",
          `${from.signal} cannot connect to ${to.signal}`,
          { from: from.nodeId, to: to.nodeId, inputPort: to.index }
        );
      }
      const key = `${to.nodeId}:${to.index}`;
      if (__privateGet(this, _edges).has(key)) fail("occupied-input", "Graph input is already connected", { to: to.nodeId, inputPort: to.index });
      const descendants = /* @__PURE__ */ new Set([to.nodeId]);
      const queue = [to.nodeId];
      for (let i2 = 0; i2 < queue.length; i2++) {
        for (const edge of __privateGet(this, _edges).values()) {
          if (edge.from === queue[i2] && !descendants.has(edge.to) && __privateGet(this, _nodes).get(edge.to)?.type !== "cv-feedback") {
            descendants.add(edge.to);
            queue.push(edge.to);
          }
        }
      }
      if (descendants.has(from.nodeId) && __privateGet(this, _nodes).get(to.nodeId).type !== "cv-feedback") fail("cycle", "Connection would create a graph cycle");
      __privateGet(this, _edges).set(key, { from: from.nodeId, outputPort: from.index, to: to.nodeId, inputPort: to.index });
      __privateWrapper(this, _revision)._++;
      return this;
    }
    disconnect(to) {
      __privateMethod(this, _GraphWorkspace_instances, assertPort_fn).call(this, to, "inputs");
      if (__privateGet(this, _edges).delete(`${to.nodeId}:${to.index}`)) __privateWrapper(this, _revision)._++;
      return this;
    }
    remove(handle) {
      this.assertHandle(handle);
      if (__privateGet(this, _io) && (__privateGet(this, _io).inputBindings.some((b) => b.nodeId === handle.id) || __privateGet(this, _io).outputBindings.some((b) => b?.nodeId === handle.id))) {
        fail("io-in-use", "Remove host channel bindings before removing this node");
      }
      if (handle.id === 1 || handle.id === 3) fail("reserved-boundary", "Boundary nodes cannot be removed");
      for (const [slot, binding] of __privateGet(this, _hostBindings)) if (binding.nodeId === handle.id) {
        const endpoint = this.listParameters().find((p) => p.nodeId === handle.id && p.id === binding.id);
        if (!__privateGet(this, _hostAssignments).has(slot)) this.reserveHostSlots([{ slot, ...endpoint ? { path: endpoint.path } : {} }]);
      }
      __privateGet(this, _nodes).delete(handle.id);
      if (__privateGet(this, _captureSources).some((source14) => source14.nodeId === handle.id)) {
        __privateSet(this, _captureSources, __privateGet(this, _captureSources).filter((source14) => source14.nodeId !== handle.id));
        if (__privateGet(this, _defaultCaptureSourceId) !== null && !__privateGet(this, _captureSources).some((source14) => source14.id === __privateGet(this, _defaultCaptureSourceId))) {
          __privateSet(this, _defaultCaptureSourceId, __privateGet(this, _captureSources)[0]?.id ?? null);
        }
        if (__privateGet(this, _selectedCaptureSourceId) !== null && !__privateGet(this, _captureSources).some((source14) => source14.id === __privateGet(this, _selectedCaptureSourceId))) {
          __privateSet(this, _selectedCaptureSourceId, __privateGet(this, _defaultCaptureSourceId));
        }
        __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source14) => source14.id === __privateGet(this, _selectedCaptureSourceId))?.nodeId ?? null);
      }
      if (__privateGet(this, _selectedCaptureNodeId) === handle.id) __privateSet(this, _selectedCaptureNodeId, null);
      __privateGet(this, _assets).delete(handle.id);
      for (const key of __privateGet(this, _targets).keys()) {
        if (key.startsWith(`${handle.id}:`)) __privateGet(this, _targets).delete(key);
      }
      for (const [target, source14] of __privateGet(this, _sampleBindings)) {
        if (source14 === handle.id || target === handle.id) __privateGet(this, _sampleBindings).delete(target);
      }
      for (const key of __privateGet(this, _parameters).keys()) {
        if (key.startsWith(`${handle.id}:`)) {
          __privateGet(this, _parameters).delete(key);
          __privateGet(this, _omittedParameters).delete(key);
        }
      }
      for (const [path, endpoint] of __privateGet(this, _endpoints)) {
        if (endpoint.nodeId === handle.id) __privateGet(this, _endpoints).delete(path);
      }
      for (const [slot, binding] of __privateGet(this, _hostBindings)) {
        if (binding.nodeId === handle.id) __privateGet(this, _hostBindings).delete(slot);
      }
      for (const [path, nodeId] of __privateGet(this, _instances)) {
        if (nodeId === handle.id) __privateGet(this, _instances).delete(path);
      }
      for (const [key, edge] of __privateGet(this, _edges)) {
        if (edge.from === handle.id || edge.to === handle.id) __privateGet(this, _edges).delete(key);
      }
      __privateWrapper(this, _revision)._++;
      return this;
    }
    setParameter(handle, id, value) {
      this.assertHandle(handle);
      const spec = nodeParameters(__privateGet(this, _nodes).get(handle.id)).find((parameter2) => parameter2.id === id);
      if (!spec || !Number.isFinite(value) || spec.discrete && !Number.isInteger(value) || (spec.choices ? !Number.isInteger(value) || !(spec.choiceValues ?? spec.choices.map((_, index) => index)).includes(value) : value < spec.min || value > spec.max)) {
        fail("invalid-parameter", `Invalid ${handle.type} parameter ${id}`, { nodeId: handle.id, id, value });
      }
      const key = `${handle.id}:${id}`;
      const endpoint = [...__privateGet(this, _endpoints).values()].find((entry) => entry.nodeId === handle.id && entry.id === id);
      if (endpoint && (value < endpoint.min || value > endpoint.max)) {
        fail("invalid-parameter", `Value exceeds published range for ${endpoint.path}`);
      }
      const wasOmitted = __privateGet(this, _omittedParameters).delete(key);
      if (__privateGet(this, _parameters).get(key).value !== value || wasOmitted) {
        __privateGet(this, _parameters).set(key, { nodeId: handle.id, id, value });
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    registerParameter(path, handle, id, { min, max, default: defaultValue }) {
      this.assertHandle(handle);
      if (__privateGet(this, _controls).has(path)) fail("duplicate-endpoint", `Path already belongs to a project control: ${path}`);
      const endpoint = { path, kind: "parameter", nodeId: handle.id, id, min, max, default: defaultValue };
      const checked = validateParameterEndpoints(this.snapshot(), [...__privateGet(this, _endpoints).values(), endpoint]);
      __privateSet(this, _endpoints, new Map(checked.map((entry) => [entry.path, entry])));
      __privateWrapper(this, _revision)._++;
      return this;
    }
    findParameter(path) {
      return __privateGet(this, _endpoints).get(path) ?? null;
    }
    listParameters() {
      return stable([...__privateGet(this, _endpoints).values()].sort(comparePath).map(copy));
    }
    registerInstance(path, handle) {
      this.assertHandle(handle);
      const checked = validateNamedInstances(this.snapshot(), [
        ...this.listInstances(),
        { path, nodeId: handle.id }
      ]);
      __privateSet(this, _instances, new Map(checked.map((entry) => [entry.path, entry.nodeId])));
      __privateWrapper(this, _revision)._++;
      return this;
    }
    findInstance(path) {
      const id = __privateGet(this, _instances).get(path);
      return id === void 0 ? void 0 : this.find(id);
    }
    listInstances() {
      return stable([...__privateGet(this, _instances)].map(([path, nodeId]) => ({ path, nodeId })).sort(comparePath));
    }
    unregisterInstance(path) {
      if (__privateGet(this, _instances).delete(path)) __privateWrapper(this, _revision)._++;
      return this;
    }
    unregisterParameter(path) {
      if (__privateGet(this, _endpoints).delete(path)) __privateWrapper(this, _revision)._++;
      return this;
    }
    bindHostSlot(slot, handle, id) {
      this.assertHandle(handle);
      const candidate = { slot, nodeId: handle.id, id };
      const checked = validateHostBindings(this.snapshot(), [...__privateGet(this, _hostBindings).values(), candidate]);
      const endpoint = this.listParameters().find((p) => p.nodeId === handle.id && p.id === id);
      if (endpoint) this.reserveHostSlots([{ slot, path: endpoint.path }]);
      else if (__privateGet(this, _hostAssignments).has(slot)) fail("reserved-host-slot", "Automation slot is reserved");
      __privateSet(this, _explicitHostBindings, true);
      __privateSet(this, _hostBindings, new Map(checked.map((entry) => [entry.slot, entry])));
      __privateWrapper(this, _revision)._++;
      return this;
    }
    hostSlotForPath(path) {
      const endpoint = this.findParameter(path);
      if (!endpoint) return null;
      const explicit = [...__privateGet(this, _hostBindings).values()].find((binding) => binding.nodeId === endpoint.nodeId && binding.id === endpoint.id);
      if (explicit) return explicit.slot;
      if (__privateGet(this, _explicitHostBindings)) return null;
      const occupied = new Set(__privateGet(this, _hostBindings).keys());
      const targets = new Set([...__privateGet(this, _hostBindings).values()].map((binding) => `${binding.nodeId}:${binding.id}`));
      for (const parameter2 of this.snapshot().initialParameters) {
        const key = `${parameter2.nodeId}:${parameter2.id}`;
        if (targets.has(key)) continue;
        let slot = 0;
        while (occupied.has(slot)) slot++;
        if (parameter2.nodeId === endpoint.nodeId && parameter2.id === endpoint.id) return slot;
        occupied.add(slot);
      }
      return null;
    }
    reserveHostSlots(assignments) {
      const merged = new Map(__privateGet(this, _hostAssignments));
      for (const entry of validateHostAssignments(assignments)) {
        const previous = merged.get(entry.slot);
        if (previous && previous.path !== entry.path)
          fail("reserved-host-slot", `Automation slot belongs to ${previous.path}`);
        merged.set(entry.slot, entry);
      }
      const checked = validateHostAssignments([...merged.values()]);
      __privateSet(this, _hostAssignments, new Map(checked.map((entry) => [entry.slot, entry])));
      __privateSet(this, _explicitHostBindings, true);
      return this;
    }
    listHostAssignments() {
      return stable([...__privateGet(this, _hostAssignments).values()].sort((a2, b) => a2.slot - b.slot).map(copy));
    }
    listHostBindings() {
      return stable([...__privateGet(this, _hostBindings).values()].sort((a2, b) => a2.slot - b.slot).map(copy));
    }
    unbindHostSlot(slot) {
      if (__privateGet(this, _hostBindings).has(slot) && !__privateGet(this, _hostAssignments).has(slot)) {
        const binding = __privateGet(this, _hostBindings).get(slot);
        const endpoint = this.listParameters().find((p) => p.nodeId === binding.nodeId && p.id === binding.id);
        this.reserveHostSlots([{ slot, ...endpoint ? { path: endpoint.path } : {} }]);
      }
      if (__privateGet(this, _hostBindings).delete(slot)) __privateWrapper(this, _revision)._++;
      return this;
    }
    registerControl(path, { min, max, default: defaultValue, discrete = false }) {
      const control = { path, min, max, default: defaultValue, value: defaultValue, discrete };
      const checked = validateProjectControls([...__privateGet(this, _controls).values(), control], this.listParameters());
      __privateSet(this, _controls, new Map(checked.map((entry) => [entry.path, entry])));
      __privateWrapper(this, _revision)._++;
      return this;
    }
    setControl(path, value) {
      const previous = __privateGet(this, _controls).get(path);
      if (!previous) fail("unknown-control", `Unknown project control: ${path}`);
      const [next] = validateProjectControls([{ ...previous, value }]);
      if (previous.value !== next.value) {
        __privateGet(this, _controls).set(path, next);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    findControl(path) {
      return __privateGet(this, _controls).get(path) ?? null;
    }
    listControls() {
      return stable([...__privateGet(this, _controls).values()].sort(comparePath).map(copy));
    }
    unregisterControl(path) {
      if (__privateGet(this, _controls).delete(path)) __privateWrapper(this, _revision)._++;
      return this;
    }
    snapshot() {
      return stable({
        revision: __privateGet(this, _revision),
        nodes: [...__privateGet(this, _nodes).values()].sort((a2, b) => a2.id - b.id).map(copy),
        connections: [...__privateGet(this, _edges).values()].sort(compareEdge).map(copy),
        initialParameters: [...__privateGet(this, _parameters).values()].sort((a2, b) => a2.nodeId - b.nodeId || a2.id - b.id).map(copy),
        endpoints: this.listParameters(),
        hostBindings: this.listHostBindings(),
        hostAssignments: this.listHostAssignments(),
        controls: this.listControls(),
        instances: this.listInstances()
      });
    }
    toProject({ inputSource = __privateGet(this, _inputSource) } = {}) {
      if (!["external", "none"].includes(inputSource)) fail("invalid-input-source", "Input source must be external or none");
      const graph = this.snapshot();
      if (__privateGet(this, _io)) validateIoLayout(__privateGet(this, _io), graph.nodes);
      else {
        if (graph.nodes.filter((n) => n.type === "input.raw").length !== 1) fail("invalid-io", "Additional input nodes need an explicit I/O layout");
        if (!graph.connections.some((edge) => edge.to === 3)) fail("unconnected-output", "Connect an audio source to the output before export");
      }
      return stable({
        format: "manifold.project",
        schemaVersion: 1,
        projectId: "manifold.graph-workspace",
        signal: {
          inputs: __privateGet(this, _io) ? __privateGet(this, _io).inputs.reduce((sum, b) => sum + b.channels, 0) : 2,
          outputs: __privateGet(this, _io) ? __privateGet(this, _io).outputs.reduce((sum, b) => sum + b.channels, 0) : 2,
          ...!__privateGet(this, _io) ? { inputSource } : {},
          ...__privateGet(this, _io) ? { io: __privateGet(this, _io) } : {},
          ...__privateGet(this, _io) || __privateGet(this, _sidechainSource) === void 0 ? {} : { sidechainSource: __privateGet(this, _sidechainSource) },
          nodes: graph.nodes.map(copy),
          connections: graph.connections.map(copy),
          initialParameters: graph.initialParameters.filter((entry) => !__privateGet(this, _omittedParameters).has(`${entry.nodeId}:${entry.id}`)).map(copy),
          ...copy(__privateGet(this, _captureWindow)),
          ...__privateGet(this, _captureSources).length ? {
            captureSources: this.listCaptureSources(),
            defaultCaptureSourceId: __privateGet(this, _defaultCaptureSourceId),
            selectedCaptureSourceId: __privateGet(this, _selectedCaptureSourceId),
            selectedCaptureNodeId: __privateGet(this, _selectedCaptureNodeId)
          } : __privateGet(this, _selectedCaptureNodeId) === null ? {} : {
            selectedCaptureNodeId: __privateGet(this, _selectedCaptureNodeId)
          }
        },
        ...graph.endpoints.length ? { endpoints: graph.endpoints.map(copy) } : {},
        ...__privateGet(this, _explicitHostBindings) || graph.hostBindings.length ? { hostBindings: graph.hostBindings.map(copy) } : {},
        ...graph.hostAssignments.length ? { hostAssignments: graph.hostAssignments.map(copy) } : {},
        ...graph.controls.length ? { controls: graph.controls.map(copy) } : {},
        ...graph.instances.length ? { instances: graph.instances.map(copy) } : {},
        ...__privateGet(this, _assets).size ? { assets: this.listSampleAssets() } : {},
        ...__privateGet(this, _targets).size ? { targets: this.listPartialTargets() } : {},
        ...__privateGet(this, _sampleBindings).size ? { sampleBindings: this.listSampleBindings() } : {}
      });
    }
  };
  _nodes = new WeakMap();
  _edges = new WeakMap();
  _parameters = new WeakMap();
  _omittedParameters = new WeakMap();
  _endpoints = new WeakMap();
  _hostBindings = new WeakMap();
  _hostAssignments = new WeakMap();
  _explicitHostBindings = new WeakMap();
  _controls = new WeakMap();
  _instances = new WeakMap();
  _assets = new WeakMap();
  _targets = new WeakMap();
  _sampleBindings = new WeakMap();
  _generations = new WeakMap();
  _revision = new WeakMap();
  _inputSource = new WeakMap();
  _captureSources = new WeakMap();
  _defaultCaptureSourceId = new WeakMap();
  _selectedCaptureSourceId = new WeakMap();
  _selectedCaptureNodeId = new WeakMap();
  _sidechainSource = new WeakMap();
  _captureWindow = new WeakMap();
  _io = new WeakMap();
  _GraphWorkspace_instances = new WeakSet();
  insert_fn = function(id, type) {
    const generation = (__privateGet(this, _generations).get(id) ?? 0) + 1;
    __privateGet(this, _generations).set(id, generation);
    __privateGet(this, _nodes).set(id, { id, type, ...copy(PORT_CATALOG[type].args) });
    for (const parameter2 of WORKSPACE_TYPES[type].parameters ?? []) {
      __privateGet(this, _parameters).set(`${id}:${parameter2.id}`, { nodeId: id, id: parameter2.id, value: parameter2.default });
    }
    return new NodeHandle(this, id, generation, type);
  };
  assertPort_fn = function(ref2, direction) {
    if (!(ref2 instanceof PortRef) || ref2.graph !== this || ref2.direction !== direction || __privateGet(this, _generations).get(ref2.nodeId) !== ref2.generation || !__privateGet(this, _nodes).has(ref2.nodeId) || nodePorts(__privateGet(this, _nodes).get(ref2.nodeId))[direction][ref2.index]?.name !== ref2.name) {
      fail("stale-port", `Expected a current ${direction} port from this graph`);
    }
  };
  var GraphWorkspace = _GraphWorkspace;
  var MAX_TEMPORAL_FRAMES = 128;
  var PARTIAL_TARGET_TYPES = Object.freeze({
    "sine-bank": [0],
    "main-voice-bank": [0, 1],
    "partial-set": [0],
    "temporal-resynth": Object.freeze(Array.from({ length: MAX_TEMPORAL_FRAMES }, (_, frame) => frame))
  });
  var MAX_PARTIALS = 32;
  function validatePartialTarget(node2, entry) {
    const targets = PARTIAL_TARGET_TYPES[node2.type];
    const target = entry?.target ?? 0;
    if (!targets) fail("invalid-target-node", `${node2.type} does not play partial sets`);
    if (!targets.includes(target)) fail("invalid-target-node", `${node2.type} has no partial target ${target}`);
    const fundamental = entry?.fundamental;
    if (!Number.isFinite(fundamental) || fundamental <= 0 || fundamental > 24e3) fail("invalid-target", "Partial fundamental must be 0\u201324000 Hz");
    const values = entry?.values;
    if (!Array.isArray(values) || values.length === 0 || values.length % 4 !== 0 || values.length > MAX_PARTIALS * 4 || values.some((value) => !Number.isFinite(value))) fail("invalid-target", `Partial values are 1\u2013${MAX_PARTIALS} finite (frequency, amplitude, phase, decay) rows`);
    for (let row = 0; row < values.length; row += 4) {
      if (values[row] < 0 || values[row] > 24e3 || values[row + 1] < 0 || values[row + 3] < 0) fail("invalid-target", "Partial frequency 0\u201324000 Hz, amplitude and decay non-negative");
    }
    return Object.freeze({ nodeId: node2.id, target, fundamental, values: Object.freeze(values.map(Number)) });
  }
  function createGraphWorkspace() {
    return new GraphWorkspace();
  }
  var _graph, _applyRoute, _applyParameter, _applyParameterBatch, _applyGraph, _readPublishedParameters, _pending, _revision2, _LiveGraphSession_instances, enqueue_fn, adoptParameters_fn, routeChange_fn, parameterBatch_fn, parameterChange_fn;
  var LiveGraphSession = class {
    constructor(graph, applyRoute, applyParameter = null, applyGraph = null, applyParameterBatch = null, readPublishedParameters = null) {
      __privateAdd(this, _LiveGraphSession_instances);
      __privateAdd(this, _graph);
      __privateAdd(this, _applyRoute);
      __privateAdd(this, _applyParameter);
      __privateAdd(this, _applyParameterBatch);
      __privateAdd(this, _applyGraph);
      __privateAdd(this, _readPublishedParameters);
      __privateAdd(this, _pending, Promise.resolve());
      __privateAdd(this, _revision2, 0);
      if (!(graph instanceof GraphWorkspace) || typeof applyRoute !== "function") {
        fail("invalid-live-session", "Live routing needs an authored graph and a host route adapter");
      }
      if (applyParameter !== null && typeof applyParameter !== "function") {
        fail("invalid-live-session", "Parameter adapter must be a function");
      }
      if (applyGraph !== null && typeof applyGraph !== "function") {
        fail("invalid-live-session", "Graph publication adapter must be a function");
      }
      if (applyParameterBatch !== null && typeof applyParameterBatch !== "function") {
        fail("invalid-live-session", "Parameter batch adapter must be a function");
      }
      if (readPublishedParameters !== null && typeof readPublishedParameters !== "function") {
        fail("invalid-live-session", "Published parameter reader must be a function");
      }
      graph.toProject();
      __privateSet(this, _graph, graph.fork());
      __privateSet(this, _applyRoute, applyRoute);
      __privateSet(this, _applyParameter, applyParameter);
      __privateSet(this, _applyGraph, applyGraph);
      __privateSet(this, _applyParameterBatch, applyParameterBatch);
      __privateSet(this, _readPublishedParameters, readPublishedParameters);
    }
    snapshot() {
      return stable({ ...__privateGet(this, _graph).snapshot(), revision: __privateGet(this, _revision2) });
    }
    toProject() {
      return __privateGet(this, _graph).toProject();
    }
    forkGraph() {
      return __privateGet(this, _graph).fork();
    }
    /** Save new PCM only after the prepared host accepts the same shared source. */
    sampleAsset(nodeId, stereo2, sourceRate, label2, applySample) {
      if (typeof applySample !== "function") fail("sample-unavailable", "Prepared host has no sample adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, async () => {
        const staged = __privateGet(this, _graph).fork();
        const node2 = staged.find(nodeId);
        if (!node2) fail("missing-node", `Sample node ${nodeId} is unavailable`);
        staged.setSampleAsset(node2, stereo2, sourceRate, label2);
        const project = staged.toProject();
        const bindingTargets = staged.listSampleBindings().filter((binding) => binding.sourceNodeId === nodeId).map((binding) => binding.nodeId);
        const accepted = await applySample(nodeId, sourceRate, stereo2, bindingTargets);
        if (accepted === false) fail("host-rejected-sample", "Prepared host rejected the Sample source");
        __privateSet(this, _graph, staged);
        __privateWrapper(this, _revision2)._++;
        return project;
      });
    }
    configureCaptureWindow(settings) {
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => {
        const staged = __privateGet(this, _graph).fork();
        staged.configureCaptureWindow(settings);
        const project = staged.toProject();
        __privateSet(this, _graph, staged);
        __privateWrapper(this, _revision2)._++;
        return project;
      });
    }
    selectCaptureSource(id) {
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => {
        const staged = __privateGet(this, _graph).fork();
        staged.selectCaptureSource(id);
        const project = staged.toProject();
        __privateSet(this, _graph, staged);
        __privateWrapper(this, _revision2)._++;
        return project;
      });
    }
    /** Adopt DSP targets already accepted by this host; never submit audio work.
     * Queue with edits so a host snapshot cannot overwrite a pending transaction.
     * Authored controls, instance paths, routes and script-local state survive.
     */
    adoptPublishedParameters(edits) {
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, adoptParameters_fn).call(this, edits));
    }
    route({ to, input, from = null, output: output2 } = {}) {
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, routeChange_fn).call(this, { to, input, from, output: output2 }));
    }
    /** Commit one saved project control with the route acknowledged by a prepared host. */
    routeWithControl(route, { path, value } = {}) {
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, routeChange_fn).call(this, route, { path, value }));
    }
    parameter({ nodeId, id, value } = {}) {
      if (!__privateGet(this, _applyParameter)) fail("parameter-unavailable", "Prepared host has no parameter adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, parameterChange_fn).call(this, nodeId, id, value));
    }
    /** Commit a project control and its derived DSP parameter after host acknowledgement. */
    parameterWithControl(parameter2, { path, value } = {}) {
      if (!__privateGet(this, _applyParameter)) fail("parameter-unavailable", "Prepared host has no parameter adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, parameterChange_fn).call(this, parameter2?.nodeId, parameter2?.id, parameter2?.value, { path, value }));
    }
    /** Apply a bounded group between blocks and save its control on one host acknowledgement. */
    parametersWithControl(edits, { path, value } = {}) {
      return __privateMethod(this, _LiveGraphSession_instances, parameterBatch_fn).call(this, edits, { path, value });
    }
    /** Apply direct parameter targets as one acknowledged, bounded group. */
    parameters(edits) {
      return __privateMethod(this, _LiveGraphSession_instances, parameterBatch_fn).call(this, edits);
    }
    parameterPath(path, value) {
      if (!__privateGet(this, _applyParameter)) fail("parameter-unavailable", "Prepared host has no parameter adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => {
        const endpoint = __privateGet(this, _graph).findParameter(path);
        if (!endpoint) fail("unknown-parameter-path", `Unknown project parameter: ${path}`);
        if (!Number.isFinite(value) || value < endpoint.min || value > endpoint.max) {
          fail("invalid-parameter", `Invalid project parameter: ${path}`);
        }
        return __privateMethod(this, _LiveGraphSession_instances, parameterChange_fn).call(this, endpoint.nodeId, endpoint.id, value);
      });
    }
    transaction(edit) {
      if (!__privateGet(this, _applyGraph)) fail("structural-unavailable", "Prepared host has no graph publication adapter");
      if (typeof edit !== "function") fail("invalid-graph-edit", "Graph edit must be a function");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, async () => {
        const staged = __privateGet(this, _graph).fork();
        await edit(staged);
        const project = staged.toProject();
        const accepted = await __privateGet(this, _applyGraph).call(this, project);
        if (accepted === false) fail("host-rejected-graph", "Prepared host rejected the graph transaction");
        __privateSet(this, _graph, staged);
        __privateWrapper(this, _revision2)._++;
        return project;
      });
    }
  };
  _graph = new WeakMap();
  _applyRoute = new WeakMap();
  _applyParameter = new WeakMap();
  _applyParameterBatch = new WeakMap();
  _applyGraph = new WeakMap();
  _readPublishedParameters = new WeakMap();
  _pending = new WeakMap();
  _revision2 = new WeakMap();
  _LiveGraphSession_instances = new WeakSet();
  enqueue_fn = function(change) {
    const result = __privateGet(this, _pending).then(async () => {
      if (__privateGet(this, _readPublishedParameters)) {
        __privateMethod(this, _LiveGraphSession_instances, adoptParameters_fn).call(this, await __privateGet(this, _readPublishedParameters).call(this));
      }
      const changed = await change();
      if (__privateGet(this, _readPublishedParameters)) {
        __privateMethod(this, _LiveGraphSession_instances, adoptParameters_fn).call(this, await __privateGet(this, _readPublishedParameters).call(this));
      }
      return changed?.format === "manifold.project" ? __privateGet(this, _graph).toProject() : changed;
    });
    __privateSet(this, _pending, result.then(() => {
    }, () => {
    }));
    return result;
  };
  adoptParameters_fn = function(edits) {
    if (!Array.isArray(edits)) fail("invalid-parameter-snapshot", "Published parameters must be an array");
    const staged = __privateGet(this, _graph).fork();
    const seen = /* @__PURE__ */ new Set();
    for (const { nodeId, id, value } of edits) {
      const key = `${nodeId}:${id}`;
      if (seen.has(key)) fail("invalid-parameter-snapshot", `Duplicate published parameter: ${key}`);
      seen.add(key);
      const node2 = staged.find(nodeId);
      if (!node2) fail("missing-node", `Published parameter node ${nodeId} is unavailable`);
      staged.setParameter(node2, id, value);
    }
    const project = staged.toProject();
    if (JSON.stringify(project.signal.initialParameters) !== JSON.stringify(__privateGet(this, _graph).toProject().signal.initialParameters)) {
      __privateSet(this, _graph, staged);
      __privateWrapper(this, _revision2)._++;
    }
    return __privateGet(this, _graph).toProject();
  };
  routeChange_fn = async function({ to, input, from = null, output: output2 } = {}, control = null) {
    const staged = __privateGet(this, _graph).fork();
    if (control) staged.setControl(control.path, control.value);
    const target = staged.find(to);
    if (!target) fail("missing-node", `Target node ${to} is unavailable`);
    const targetPort = target.input(input);
    staged.disconnect(targetPort);
    let sourcePort;
    if (from !== null) {
      const source14 = staged.find(from);
      if (!source14) fail("missing-node", `Source node ${from} is unavailable`);
      sourcePort = source14.output(output2);
      staged.connect(sourcePort, targetPort);
    }
    staged.toProject();
    const accepted = await __privateGet(this, _applyRoute).call(this, {
      to,
      inputPort: targetPort.index,
      from,
      outputPort: sourcePort?.index ?? 0
    });
    if (accepted === false) fail("host-rejected-route", "Prepared host rejected the route");
    __privateSet(this, _graph, staged);
    __privateWrapper(this, _revision2)._++;
    return __privateGet(this, _graph).toProject();
  };
  parameterBatch_fn = function(edits, control = null) {
    if (!__privateGet(this, _applyParameterBatch)) fail("batch-unavailable", "Prepared host has no parameter batch adapter");
    return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, async () => {
      if (!Array.isArray(edits) || edits.length < 1) {
        fail("invalid-parameter-batch", "Parameter batch must contain at least one edit");
      }
      const staged = __privateGet(this, _graph).fork();
      if (control) staged.setControl(control.path, control.value);
      for (const edit of edits) {
        const node2 = staged.find(edit.nodeId);
        if (!node2) fail("missing-node", `Parameter node ${edit.nodeId} is unavailable`);
        staged.setParameter(node2, edit.id, edit.value);
      }
      const project = staged.toProject();
      const accepted = await __privateGet(this, _applyParameterBatch).call(this, edits.map((edit) => ({
        nodeId: edit.nodeId,
        id: edit.id,
        value: edit.value
      })));
      if (accepted === false) fail("host-rejected-parameter-batch", "Prepared host rejected the parameter batch");
      __privateSet(this, _graph, staged);
      __privateWrapper(this, _revision2)._++;
      return project;
    });
  };
  parameterChange_fn = async function(nodeId, id, value, control = null) {
    const staged = __privateGet(this, _graph).fork();
    if (control) staged.setControl(control.path, control.value);
    const node2 = staged.find(nodeId);
    if (!node2) fail("missing-node", `Parameter node ${nodeId} is unavailable`);
    staged.setParameter(node2, id, value);
    const project = staged.toProject();
    const accepted = await __privateGet(this, _applyParameter).call(this, { nodeId, id, value });
    if (accepted === false) fail("host-rejected-parameter", "Prepared host rejected the parameter");
    __privateSet(this, _graph, staged);
    __privateWrapper(this, _revision2)._++;
    return project;
  };
  function createLiveGraphSession(graph, applyRoute, applyParameter, applyGraph, applyParameterBatch, readPublishedParameters) {
    return new LiveGraphSession(graph, applyRoute, applyParameter, applyGraph, applyParameterBatch, readPublishedParameters);
  }

  // packages/manifold/primitives.js
  var primitives_exports = {};
  __export(primitives_exports, {
    adsr: () => adsr,
    allpass: () => allpass,
    attenuverterBias: () => attenuverterBias,
    audioFm: () => audioFm,
    audioSwitch: () => audioSwitch,
    audioSync: () => audioSync,
    bitCrusher: () => bitCrusher,
    chorus: () => chorus,
    clock: () => clock,
    comb: () => comb,
    compressor: () => compressor,
    constant: () => constant,
    controlInput: () => controlInput,
    controlValue: () => controlValue,
    crossfader: () => crossfader,
    cvCompare: () => cvCompare,
    cvConvert: () => cvConvert,
    cvCurve: () => cvCurve,
    cvFeedback: () => cvFeedback,
    cvMath: () => cvMath,
    cvMix: () => cvMix,
    cvRange: () => cvRange,
    cvSelect: () => cvSelect,
    distortion: () => distortion,
    edgeDetector: () => edgeDetector,
    effectSlotLegacy: () => effectSlotLegacy,
    envelopeControl: () => envelopeControl,
    envelopeFollower: () => envelopeFollower,
    eq8: () => eq8,
    extendedOscillator: () => extendedOscillator,
    fftSpectrum: () => fftSpectrum,
    fixedGain: () => fixedGain,
    formantFilter: () => formantFilter,
    forwardCommitScheduler: () => forwardCommitScheduler,
    frequencyShift: () => frequencyShift,
    gain: () => gain,
    granulator: () => granulator,
    inputRaw: () => inputRaw,
    inputSidechain: () => inputSidechain,
    keytrack: () => keytrack,
    legacyFilter: () => legacyFilter,
    lfo: () => lfo,
    limiter: () => limiter,
    linearBlend: () => linearBlend,
    linkClock: () => linkClock,
    loopCapture: () => loopCapture,
    loopLayer: () => loopLayer,
    mainVoiceBank: () => mainVoiceBank,
    midSide: () => midSide,
    midiArpeggiator: () => midiArpeggiator,
    midiBend: () => midiBend,
    midiCc: () => midiCc,
    midiInput: () => midiInput,
    midiNoteFilter: () => midiNoteFilter,
    midiScaleQuantizer: () => midiScaleQuantizer,
    midiTranspose: () => midiTranspose,
    midiVelocityMapper: () => midiVelocityMapper,
    mixer: () => mixer,
    mixer9: () => mixer9,
    modulatedGain: () => modulatedGain,
    modulatedSvf: () => modulatedSvf,
    multitapDelay: () => multitapDelay,
    musicalQuantizer: () => musicalQuantizer,
    noise: () => noise,
    oscillator: () => oscillator,
    output: () => output,
    partialDrive: () => partialDrive,
    partialMorph: () => partialMorph,
    partialSet: () => partialSet,
    partialShape: () => partialShape,
    phaseVocoder: () => phaseVocoder,
    phaser: () => phaser,
    phraseGain: () => phraseGain,
    pitchMotion: () => pitchMotion,
    pitchShifter: () => pitchShifter,
    playbackGate: () => playbackGate,
    pulseOscillator: () => pulseOscillator,
    ramp: () => ramp,
    recordModePolicy: () => recordModePolicy,
    recordState: () => recordState,
    resonator: () => resonator,
    retrospectiveCapture: () => retrospectiveCapture,
    reverb: () => reverb,
    reverseDelay: () => reverseDelay,
    ringModulator: () => ringModulator,
    sampleHold: () => sampleHold,
    sampleInstrument: () => sampleInstrument,
    sampleRegion: () => sampleRegion,
    shimmer: () => shimmer,
    signalAnalysis: () => signalAnalysis,
    sineBank: () => sineBank,
    slewAudio: () => slewAudio,
    slewControl: () => slewControl,
    spectrumAnalyzer: () => spectrumAnalyzer,
    stereoDelay: () => stereoDelay,
    stereoWidener: () => stereoWidener,
    stutter: () => stutter,
    sum2: () => sum2,
    svf: () => svf,
    tempoInference: () => tempoInference,
    temporalResynth: () => temporalResynth,
    threeBandEq: () => threeBandEq,
    transientShaper: () => transientShaper,
    transportState: () => transportState,
    voiceAllocator: () => voiceAllocator,
    voiceSynth: () => voiceSynth,
    waveShaper: () => waveShaper
  });
  var adsr = getPrimitive("adsr");
  var allpass = getPrimitive("allpass");
  var attenuverterBias = getPrimitive("attenuverter-bias");
  var audioFm = getPrimitive("audio-fm");
  var audioSwitch = getPrimitive("audio-switch");
  var audioSync = getPrimitive("audio-sync");
  var bitCrusher = getPrimitive("bit-crusher");
  var chorus = getPrimitive("chorus");
  var clock = getPrimitive("clock");
  var comb = getPrimitive("comb");
  var compressor = getPrimitive("compressor");
  var constant = getPrimitive("constant");
  var controlInput = getPrimitive("control-input");
  var controlValue = getPrimitive("control-value");
  var crossfader = getPrimitive("crossfader");
  var cvCompare = getPrimitive("cv-compare");
  var cvConvert = getPrimitive("cv-convert");
  var cvCurve = getPrimitive("cv-curve");
  var cvFeedback = getPrimitive("cv-feedback");
  var cvMath = getPrimitive("cv-math");
  var cvMix = getPrimitive("cv-mix");
  var cvRange = getPrimitive("cv-range");
  var cvSelect = getPrimitive("cv-select");
  var distortion = getPrimitive("distortion");
  var edgeDetector = getPrimitive("edge-detector");
  var effectSlotLegacy = getPrimitive("effect-slot-legacy");
  var envelopeControl = getPrimitive("envelope-control");
  var envelopeFollower = getPrimitive("envelope-follower");
  var eq8 = getPrimitive("eq8");
  var extendedOscillator = getPrimitive("extended-oscillator");
  var fftSpectrum = getPrimitive("fft-spectrum");
  var fixedGain = getPrimitive("fixed-gain");
  var formantFilter = getPrimitive("formant-filter");
  var forwardCommitScheduler = getPrimitive("forward-commit-scheduler");
  var frequencyShift = getPrimitive("frequency-shift");
  var gain = getPrimitive("gain");
  var granulator = getPrimitive("granulator");
  var inputRaw = getPrimitive("input.raw");
  var inputSidechain = getPrimitive("input.sidechain");
  var keytrack = getPrimitive("keytrack");
  var legacyFilter = getPrimitive("legacy-filter");
  var lfo = getPrimitive("lfo");
  var limiter = getPrimitive("limiter");
  var linearBlend = getPrimitive("linear-blend");
  var linkClock = getPrimitive("link-clock");
  var loopCapture = getPrimitive("loop-capture");
  var loopLayer = getPrimitive("loop-layer");
  var mainVoiceBank = getPrimitive("main-voice-bank");
  var midSide = getPrimitive("mid-side");
  var midiArpeggiator = getPrimitive("midi-arpeggiator");
  var midiBend = getPrimitive("midi-bend");
  var midiCc = getPrimitive("midi-cc");
  var midiInput = getPrimitive("midi-input");
  var midiNoteFilter = getPrimitive("midi-note-filter");
  var midiScaleQuantizer = getPrimitive("midi-scale-quantizer");
  var midiTranspose = getPrimitive("midi-transpose");
  var midiVelocityMapper = getPrimitive("midi-velocity-mapper");
  var mixer = getPrimitive("mixer");
  var mixer9 = getPrimitive("mixer9");
  var modulatedGain = getPrimitive("modulated-gain");
  var modulatedSvf = getPrimitive("modulated-svf");
  var multitapDelay = getPrimitive("multitap-delay");
  var musicalQuantizer = getPrimitive("musical-quantizer");
  var noise = getPrimitive("noise");
  var oscillator = getPrimitive("oscillator");
  var output = getPrimitive("output");
  var partialDrive = getPrimitive("partial-drive");
  var partialMorph = getPrimitive("partial-morph");
  var partialSet = getPrimitive("partial-set");
  var partialShape = getPrimitive("partial-shape");
  var phaseVocoder = getPrimitive("phase-vocoder");
  var phaser = getPrimitive("phaser");
  var phraseGain = getPrimitive("phrase-gain");
  var pitchMotion = getPrimitive("pitch-motion");
  var pitchShifter = getPrimitive("pitch-shifter");
  var playbackGate = getPrimitive("playback-gate");
  var pulseOscillator = getPrimitive("pulse-oscillator");
  var ramp = getPrimitive("ramp");
  var recordModePolicy = getPrimitive("record-mode-policy");
  var recordState = getPrimitive("record-state");
  var resonator = getPrimitive("resonator");
  var retrospectiveCapture = getPrimitive("retrospective-capture");
  var reverb = getPrimitive("reverb");
  var reverseDelay = getPrimitive("reverse-delay");
  var ringModulator = getPrimitive("ring-modulator");
  var sampleHold = getPrimitive("sample-hold");
  var sampleInstrument = getPrimitive("sample-instrument");
  var sampleRegion = getPrimitive("sample-region");
  var shimmer = getPrimitive("shimmer");
  var signalAnalysis = getPrimitive("signal-analysis");
  var sineBank = getPrimitive("sine-bank");
  var slewAudio = getPrimitive("slew-audio");
  var slewControl = getPrimitive("slew-control");
  var spectrumAnalyzer = getPrimitive("spectrum-analyzer");
  var stereoDelay = getPrimitive("stereo-delay");
  var stereoWidener = getPrimitive("stereo-widener");
  var stutter = getPrimitive("stutter");
  var sum2 = getPrimitive("sum2");
  var svf = getPrimitive("svf");
  var tempoInference = getPrimitive("tempo-inference");
  var temporalResynth = getPrimitive("temporal-resynth");
  var threeBandEq = getPrimitive("three-band-eq");
  var transientShaper = getPrimitive("transient-shaper");
  var transportState = getPrimitive("transport-state");
  var voiceAllocator = getPrimitive("voice-allocator");
  var voiceSynth = getPrimitive("voice-synth");
  var waveShaper = getPrimitive("wave-shaper");

  // packages/manifold/audio-graphs.js
  var AUDIO_CATALOG = Object.fromEntries(
    listPrimitives().map((p) => [p.type, { ...p, parameters: p.parameters ?? [] }])
  );
  var configuredCatalog = /* @__PURE__ */ new Map();
  var constructorConfig = (node2, catalog = AUDIO_CATALOG) => Object.fromEntries(
    Object.entries(catalog[node2.type].configuration ?? {}).map(([name3, field2]) => [
      name3,
      node2[field2.argument]
    ])
  );
  function primitiveSpec(node2) {
    const config = node2.config ?? {}, key = JSON.stringify([node2.type, config]);
    if (!Object.keys(AUDIO_CATALOG[node2.type].configuration ?? {}).length)
      return AUDIO_CATALOG[node2.type];
    if (!configuredCatalog.has(key)) {
      const graph = createGraphWorkspace();
      const described = graph.describeNode(graph.add(node2.type, { id: 4, config }));
      if (configuredCatalog.size >= 256) configuredCatalog.clear();
      configuredCatalog.set(key, {
        ...AUDIO_CATALOG[node2.type],
        inputs: described.inputs,
        outputs: described.outputs,
        parameters: described.parameters
      });
    }
    return configuredCatalog.get(key);
  }
  var clone = (value) => structuredClone(value);
  var fail2 = (message) => {
    throw new Error(message);
  };
  var name = (value) => typeof value === "string" && /^[a-zA-Z][a-zA-Z0-9_-]{0,63}$/.test(value);
  var label = (value) => typeof value === "string" && !!value.trim() && value.length <= 128;
  var hash = (value) => {
    let h = 2166136261;
    for (const c of value) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
    return h >>> 0;
  };
  var graphCanvasId = (path) => 1073741824 + (hash(path) & 1073741823);
  var leafId = (path) => 4 + hash(path) % 65532;
  var empty2 = () => ({ version: 1, definitions: [], instances: [] });
  var namedPort = (ports, value) => ports.find((p) => p.name === value) ?? fail2(`Unknown audio graph port ${value}`);
  function validateAudioGraphs(value = empty2()) {
    const audio2 = clone(value);
    if (audio2.version !== 1 || !Array.isArray(audio2.definitions) || !Array.isArray(audio2.instances))
      fail2("Expected version 1 audio graphs with definitions and instances");
    const defs = /* @__PURE__ */ new Map();
    for (const d of audio2.definitions) {
      if (!name(d.id) || defs.has(d.id) || !label(d.label))
        fail2("Audio graph definitions need unique IDs and labels");
      if (!Array.isArray(d.nodes) || !d.nodes.length || !Array.isArray(d.connections) || !Array.isArray(d.inputs) || !Array.isArray(d.outputs) || !Array.isArray(d.parameters ?? []))
        fail2("Expected audio graph nodes, connections and interface arrays");
      defs.set(d.id, d);
      const keys = /* @__PURE__ */ new Set();
      for (const n of d.nodes) {
        if (!name(n.key) || keys.has(n.key) || Boolean(n.type) === Boolean(n.definition))
          fail2("Audio graph children need unique keys and a primitive type or graph definition");
        if (n.type && (!AUDIO_CATALOG[n.type] || ["input.raw", "output", "monitor", "input.sidechain"].includes(n.type)))
          fail2(`Unsupported contained audio primitive ${n.type}`);
        keys.add(n.key);
      }
      for (const direction of ["inputs", "outputs", "parameters"]) {
        const names = /* @__PURE__ */ new Set();
        for (const p of d[direction] ?? []) {
          if (!name(p.name) || names.has(p.name) || !keys.has(p.node) && !(direction !== "parameters" && p.node === null && typeof p.signal === "string") || typeof p[direction === "parameters" ? "parameter" : "port"] !== "string")
            fail2(`Invalid audio graph ${direction} binding`);
          names.add(p.name);
        }
      }
      const destinations = /* @__PURE__ */ new Set();
      for (const e of d.connections) {
        if (!keys.has(e.from) || !keys.has(e.to) || typeof e.input !== "string" || typeof e.output !== "string")
          fail2("Audio graph cable needs named children and ports");
        const key = e.to + ":" + e.input;
        if (destinations.has(key)) fail2("An audio input accepts only one source");
        destinations.add(key);
      }
      const inputs = /* @__PURE__ */ new Set();
      for (const p of d.inputs) {
        if (p.node === null) continue;
        const key = p.node + ":" + p.port;
        if (inputs.has(key) || destinations.has(key))
          fail2("An exposed audio input cannot also have an inner source");
        inputs.add(key);
      }
    }
    const depths = /* @__PURE__ */ new Map();
    const visit = (id, stack = []) => {
      if (stack.includes(id)) fail2("Recursive audio graph");
      if (depths.has(id)) return depths.get(id);
      const d = defs.get(id) ?? fail2(`Unknown audio graph definition ${id}`);
      let depth = 1;
      for (const n of d.nodes)
        if (n.definition) depth = Math.max(depth, 1 + visit(n.definition, [...stack, id]));
      depths.set(id, depth);
      return depth;
    };
    for (const id of defs.keys()) visit(id);
    const paths = /* @__PURE__ */ new Set();
    for (const instance of audio2.instances) {
      if (typeof instance.path !== "string" || !/^\/[a-zA-Z0-9_-]+(?:\/[a-zA-Z0-9_-]+)*$/.test(instance.path) || paths.has(instance.path) || !defs.has(instance.definition) || instance.label !== void 0 && !label(instance.label))
        fail2("Audio graph instances need unique absolute paths and a definition");
      paths.add(instance.path);
    }
    return audio2;
  }
  function expand(value, project = {}) {
    const audio2 = validateAudioGraphs(value), defs = new Map(audio2.definitions.map((d) => [d.id, d]));
    const roots = [], groups = [], leaves = [], ids = /* @__PURE__ */ new Set(), paths = /* @__PURE__ */ new Set();
    const previous = new Map((project.instances ?? []).map((node2) => [node2.path, node2.nodeId]));
    const occupied = /* @__PURE__ */ new Set([
      1,
      3,
      ...(project.signal?.nodes ?? []).map((node2) => node2.id),
      ...audio2.instances.flatMap((root) => Object.values(root.nodes ?? {}).map((node2) => node2.id))
    ]);
    const available = (preferred) => {
      let id = preferred;
      while (occupied.has(id) || ids.has(id)) {
        id = id === 4294967295 ? 4 : id + 1;
        if (id === preferred) fail2("The node ID format has no unused identity");
      }
      return id;
    };
    function reserve(id, path) {
      if (ids.has(id) || paths.has(path))
        fail2("Audio graph identity collision; use a different instance path");
      ids.add(id);
      paths.add(path);
    }
    function group(definition2, path, scope, root, prefix = "") {
      const d = defs.get(definition2), g = {
        id: available(graphCanvasId(path)),
        path,
        scope,
        definition: definition2,
        root,
        prefix,
        children: /* @__PURE__ */ new Map(),
        inputs: [],
        outputs: [],
        parameters: [],
        wires: []
      };
      reserve(g.id, path);
      groups.push(g);
      for (const n of d.nodes) {
        const key = prefix + n.key;
        if (n.definition) {
          g.children.set(n.key, group(n.definition, path + "/" + n.key, path, root, key + "/"));
          continue;
        }
        const binding = root.nodes?.[key];
        const leaf = {
          ...n,
          id: binding?.id ?? previous.get(root.path + "/" + key) ?? available(leafId(root.path + "/" + key)),
          path: binding?.path ?? root.path + "/" + key,
          scope: path,
          root,
          key,
          adopt: binding?.adopt === true
        };
        if (!Number.isInteger(leaf.id) || leaf.id < 4 || leaf.id > 4294967295 || typeof leaf.path !== "string")
          fail2("Audio graph leaf needs a stable DSP ID and path");
        reserve(leaf.id, leaf.path);
        leaves.push(leaf);
        g.children.set(n.key, leaf);
      }
      const port2 = (key, direction, portName) => {
        const child = g.children.get(key) ?? fail2("Missing audio graph child");
        if (child.children) return namedPort(child[direction], portName).target;
        const spec = namedPort(primitiveSpec(child)[direction], portName);
        return { id: child.id, port: spec.name, signal: spec.signal, leaf: child };
      };
      for (const direction of ["inputs", "outputs"])
        for (const p of d[direction])
          g[direction].push({
            ...p,
            target: p.node === null ? null : port2(p.node, direction, p.port)
          });
      for (const p of d.parameters ?? []) {
        const child = g.children.get(p.node);
        let target;
        if (child.children) target = namedPort(child.parameters, p.parameter).target;
        else {
          const spec = namedPort(primitiveSpec(child).parameters, p.parameter);
          target = { leaf: child, spec };
        }
        g.parameters.push({ ...p, target });
      }
      for (const e of d.connections)
        g.wires.push({ from: port2(e.from, "outputs", e.output), to: port2(e.to, "inputs", e.input) });
      for (const wire of g.wires)
        if (wire.from && wire.to && wire.from.signal !== wire.to.signal)
          fail2("Incompatible audio graph port types");
      return g;
    }
    for (const root of audio2.instances) roots.push(group(root.definition, root.path, "", root));
    return { audio: audio2, defs, roots, groups, leaves };
  }
  function applyAudioGraphs(graph, value) {
    const snapshot = graph.snapshot();
    const result = expand(value, { instances: snapshot.instances, signal: { nodes: snapshot.nodes } });
    for (const leaf of result.leaves) {
      let handle = graph.find(leaf.id);
      if (leaf.adopt) {
        if (!handle || handle.type !== leaf.type || graph.findInstance(leaf.path)?.id !== leaf.id)
          fail2(`The adopted audio node ${leaf.path} no longer matches its graph definition`);
        graph.configure(handle, leaf.config ?? {});
      } else {
        if (handle || graph.findInstance(leaf.path))
          fail2(`Audio graph DSP identity collision at ${leaf.path}`);
        handle = graph.add(leaf.type, { id: leaf.id, config: leaf.config ?? {} });
        graph.registerInstance(leaf.path, handle);
        for (const p of leaf.values ?? []) handle.parameter(p.name).set(p.value);
      }
      for (const p of graph.describeNode(handle).inputs) graph.disconnect(handle.input(p.name));
    }
    for (const g of result.groups)
      for (const e of g.wires)
        if (e.from && e.to)
          graph.connect(
            graph.find(e.from.id).output(e.from.port),
            graph.find(e.to.id).input(e.to.port)
          );
    for (const g of result.roots)
      for (const p of g.parameters) {
        const { leaf, spec } = p.target;
        if (leaf.adopt) continue;
        if (graph.listParameters().some((e) => e.nodeId === leaf.id && e.id === spec.id)) continue;
        graph.find(leaf.id).parameter(spec.name).expose({
          path: `${g.path}/${p.name}`,
          min: p.min ?? spec.min,
          max: p.max ?? spec.max,
          default: p.default ?? spec.default
        });
      }
    return new Map(
      result.groups.map((g) => [
        g.path,
        {
          input: (port2) => {
            const t = namedPort(g.inputs, port2).target;
            return t ? graph.find(t.id).input(t.port) : null;
          },
          output: (port2) => {
            const t = namedPort(g.outputs, port2).target;
            return t ? graph.find(t.id).output(t.port) : null;
          }
        }
      ])
    );
  }
  function primitiveDescriptor(node2, project, catalog, layout) {
    const spec = primitiveSpec({ type: node2.type, config: constructorConfig(node2, catalog) }), instance = project.instances?.find((i2) => i2.nodeId === node2.id)?.path ?? `/${node2.type}/${node2.id}`;
    const placement = layout.find((p) => p.path === instance);
    return {
      id: node2.id,
      type: node2.type,
      label: spec.label ?? node2.type,
      category: spec.category,
      description: spec.description,
      instance,
      domain: "audio",
      scope: "",
      inputs: spec.inputs,
      outputs: node2.type === "output" ? [{ name: "analysis", signal: "analysis" }] : spec.outputs,
      parameters: spec.parameters.map((p) => {
        const endpoint = project.endpoints?.find((e) => e.nodeId === node2.id && e.id === p.id);
        return {
          ...p,
          label: p.label ?? p.name,
          min: endpoint?.min ?? p.min,
          max: endpoint?.max ?? p.max,
          default: project.signal.initialParameters.find((v) => v.nodeId === node2.id && v.id === p.id)?.value ?? p.default,
          path: endpoint?.path ?? ""
        };
      }),
      position: placement ? [placement.x, placement.y] : null,
      positionSpace: placement?.space ?? ""
    };
  }
  function audioGraphPresentation(value, project, catalog, layout = []) {
    const io = project.signal.io;
    const usedNodes = new Set(project.signal.connections.flatMap((e) => [e.from, e.to]));
    for (const binding of io?.inputBindings ?? [])
      if (binding.channels.some((channel) => channel !== null)) usedNodes.add(binding.nodeId);
    for (const binding of io?.outputBindings ?? []) if (binding) usedNodes.add(binding.nodeId);
    const authoredNodes = new Set(project.instances?.map((instance) => instance.nodeId));
    const x = expand(value, project), nodes = project.signal.nodes.filter((n) => n.type !== "monitor").filter(
      (n) => !io || authoredNodes.has(n.id) || usedNodes.has(n.id) || !["input.raw", "input.sidechain", "output"].includes(n.type)
    ).map((n) => primitiveDescriptor(n, project, catalog, layout));
    const byId = new Map(nodes.map((n) => [n.id, n]));
    const sourceLink = [
      { role: "definition", label: "Audio graph definition", path: "/audio-graphs.json" }
    ];
    for (const g of x.groups)
      if (nodes.some((n) => n.instance === g.path)) fail2("Audio graph instance path already exists");
    const interfaceIds = new Set(nodes.map((n) => n.id));
    for (const leaf of x.leaves) {
      const n = byId.get(leaf.id) ?? fail2(`Missing contained DSP node ${leaf.id}`);
      n.scope = leaf.scope;
      n.ownerDefinition = x.groups.find((g) => g.path === leaf.scope).definition;
      if (!leaf.adopt)
        n.sourceLinks = sourceLink.map((link) => ({
          ...link,
          sharedInstances: x.groups.filter((g) => g.definition === n.ownerDefinition).length
        }));
    }
    for (const g of x.groups) {
      const d = x.defs.get(g.definition), placement = layout.find((p) => p.path === g.path);
      const parameters2 = g.parameters.map((p) => {
        const { leaf, spec } = p.target;
        const actual = byId.get(leaf.id).parameters.find((v) => v.name === spec.name);
        return { ...actual, name: p.name, label: p.label ?? p.name };
      });
      const sharedInstances = x.groups.filter((other) => other.definition === g.definition).length;
      nodes.push({
        id: g.id,
        type: g.definition,
        label: g.scope ? d.label : g.root.label ?? d.label,
        instance: g.path,
        domain: "audio",
        scope: g.scope,
        implementationKind: "composition",
        ownerDefinition: g.scope ? x.groups.find((p) => p.path === g.scope).definition : "",
        parameters: parameters2,
        inputs: g.inputs.map((p) => ({ name: p.name, signal: p.target?.signal ?? p.signal })),
        outputs: g.outputs.map((p) => ({ name: p.name, signal: p.target?.signal ?? p.signal })),
        sourceLinks: sourceLink.map((l) => ({ ...l, sharedInstances })),
        position: placement ? [placement.x, placement.y] : null,
        positionSpace: placement?.space ?? ""
      });
      for (const direction of ["inputs", "outputs"]) {
        const path = g.path + (direction === "inputs" ? "/@inputs" : "/@outputs"), id = graphCanvasId(path);
        if (interfaceIds.has(id) || x.groups.some((g2) => g2.id === id))
          fail2("Audio graph canvas identity collision");
        interfaceIds.add(id);
        g[direction + "Id"] = id;
        nodes.push({
          id,
          type: "audio-interface",
          label: direction === "inputs" ? "Graph inputs" : "Graph outputs",
          instance: path,
          domain: "audio",
          scope: g.path,
          implementationKind: direction === "inputs" ? "interface-input" : "interface-output",
          parameters: [],
          ownerDefinition: g.definition,
          inputs: direction === "outputs" ? g.outputs.map((p) => ({ name: p.name, signal: p.target?.signal ?? p.signal })) : [],
          outputs: direction === "inputs" ? g.inputs.map((p) => ({ name: p.name, signal: p.target?.signal ?? p.signal })) : [],
          sourceLinks: sourceLink
        });
      }
    }
    const edges = [];
    for (const g of x.groups) {
      const d = x.defs.get(g.definition);
      const child = (key, direction, port2) => {
        const c = g.children.get(key);
        return {
          id: c.id,
          index: (c.children ? c[direction] : primitiveSpec(c)[direction]).findIndex(
            (p) => p.name === port2
          )
        };
      };
      for (const e of d.connections) {
        const a2 = child(e.from, "outputs", e.output), b = child(e.to, "inputs", e.input);
        edges.push({ from: a2.id, outputPort: a2.index, to: b.id, inputPort: b.index });
      }
      g.inputs.forEach((p, i2) => {
        if (p.node === null) return;
        const b = child(p.node, "inputs", p.port);
        edges.push({ from: g.inputsId, outputPort: i2, to: b.id, inputPort: b.index });
      });
      g.outputs.forEach((p, i2) => {
        if (p.node === null) return;
        const a2 = child(p.node, "outputs", p.port);
        edges.push({ from: a2.id, outputPort: a2.index, to: g.outputsId, inputPort: i2 });
      });
    }
    const owner = new Map(
      x.leaves.map((leaf) => [leaf.id, x.roots.find((g) => g.root === leaf.root)])
    );
    const projectPort = (id, direction, index) => catalog[project.signal.nodes.find((n) => n.id === id).type][direction][index]?.name;
    for (const e of project.signal.connections) {
      const from = owner.get(e.from), to = owner.get(e.to);
      if (from && from === to) continue;
      const boundary = (g, direction, id, index) => g[direction].findIndex(
        (p) => p.target?.id === id && p.target.port === projectPort(id, direction, index)
      );
      const outputPort = from ? boundary(from, "outputs", e.from, e.outputPort) : e.outputPort, inputPort = to ? boundary(to, "inputs", e.to, e.inputPort) : e.inputPort;
      if (outputPort < 0 || inputPort < 0)
        fail2("Audio cable crosses a graph boundary without an exposed port");
      edges.push({ from: from?.id ?? e.from, outputPort, to: to?.id ?? e.to, inputPort });
    }
    let channelOffset = 0;
    for (const bus of io?.outputs ?? []) {
      const bindings = io.outputBindings.slice(channelOffset, channelOffset + bus.channels);
      channelOffset += bus.channels;
      const combined = bindings.every(
        (b, index) => b && b.nodeId === bindings[0]?.nodeId && b.outputPort === bindings[0]?.outputPort && b.channel === index
      );
      const instance = `/@outputs/${bus.id}`, id = graphCanvasId(instance);
      if (nodes.some((node2) => node2.id === id)) fail2("Audio output canvas identity collision");
      nodes.push({
        id,
        type: "audio-interface",
        label: `Output \xB7 ${bus.name}`,
        instance,
        domain: "audio",
        scope: "",
        implementationKind: "interface-output",
        parameters: [],
        inputs: (combined ? ["audio"] : Array.from({ length: bus.channels }, (_, i2) => `channel-${i2 + 1}`)).map((name3) => ({ name: name3, signal: "audio" })),
        outputs: bus === io.outputs[0] ? [{ name: "analysis", signal: "analysis" }] : [],
        sourceLinks: [{ role: "declaration", label: "Device source", path: "/project.mjs" }]
      });
      (combined ? bindings.slice(0, 1) : bindings).forEach((binding, inputPort) => {
        if (!binding) return;
        const group = owner.get(binding.nodeId);
        const outputPort = group ? group.outputs.findIndex(
          (port2) => port2.target?.id === binding.nodeId && port2.target.port === projectPort(binding.nodeId, "outputs", binding.outputPort)
        ) : binding.outputPort;
        if (outputPort < 0) fail2("Audio output crosses a graph boundary without an exposed port");
        edges.push({ from: group?.id ?? binding.nodeId, outputPort, to: id, inputPort });
      });
    }
    return {
      audioNodes: nodes,
      audioEdges: edges,
      audioPalette: x.audio.definitions.map((d) => ({
        type: d.id,
        label: d.label,
        kind: "audio-graph",
        origin: "project",
        inputs: d.inputs.length,
        outputs: d.outputs.length,
        parameters: d.parameters?.length ?? 0,
        input_ports: d.inputs.map((p) => ({ name: p.name })),
        output_ports: d.outputs.map((p) => ({ name: p.name }))
      }))
    };
  }
  function writeBindings(x) {
    for (const root of x.audio.instances) {
      root.nodes = {};
      for (const leaf of x.leaves.filter((l) => l.root.path === root.path))
        root.nodes[leaf.key] = {
          id: leaf.id,
          path: leaf.path,
          ...leaf.adopt ? { adopt: true } : {}
        };
    }
  }
  function uniqueName(base, used) {
    base = base.replace(/[^a-zA-Z0-9_-]/g, "-").slice(0, 52);
    if (!/^[a-zA-Z]/.test(base)) base = "graph-" + base;
    let n = base, i2 = 2;
    while (used.has(n)) n = base + "-" + i2++;
    used.add(n);
    return n;
  }
  function extract(nodes, connections, inputs, outputs, parameters2, selected, id, label2) {
    const d = {
      id,
      label: label2,
      nodes: nodes.filter((n) => selected.has(n.key)),
      connections: connections.filter((e) => selected.has(e.from) && selected.has(e.to)),
      inputs: [],
      outputs: [],
      parameters: []
    };
    const inNames = /* @__PURE__ */ new Set(), outNames = /* @__PURE__ */ new Set(), paramNames = /* @__PURE__ */ new Set();
    const bind = (direction, node2, port2, signal) => {
      const found = d[direction].find((p) => p.node === node2 && p.port === port2);
      if (found) {
        if (signal) found.signal = signal;
        return found.name;
      }
      const n = uniqueName(node2 + "-" + port2, direction === "inputs" ? inNames : outNames);
      d[direction].push({ name: n, node: node2, port: port2, ...signal ? { signal } : {} });
      return n;
    };
    for (const e of connections) {
      if (selected.has(e.to) && !selected.has(e.from)) bind("inputs", e.to, e.input);
      if (selected.has(e.from) && !selected.has(e.to)) bind("outputs", e.from, e.output);
    }
    for (const p of inputs) if (selected.has(p.node)) bind("inputs", p.node, p.port, p.signal);
    for (const p of outputs) if (selected.has(p.node)) bind("outputs", p.node, p.port, p.signal);
    for (const p of parameters2)
      if (selected.has(p.node)) d.parameters.push({ ...p, name: uniqueName(p.name, paramNames) });
    return { d, bind };
  }
  function editAudioGraphs(edits, command, project, catalog = AUDIO_CATALOG) {
    const x = expand(edits.audioGraphs, project), view = audioGraphPresentation(edits.audioGraphs, project, catalog, edits.layout), nodes = view.audioNodes;
    const get = (path) => nodes.find(
      (n) => n.instance === path || path === "@input" && n.id === 1 || path === "@output" && n.id === 3
    );
    const selected = command.ids?.map((id) => nodes.find((n) => n.id === id));
    const persist = () => {
      edits.audioGraphs = validateAudioGraphs(x.audio);
    };
    if (command.operation === "graph.audio.replace") {
      edits.audioGraphs = validateAudioGraphs(command.value);
      return true;
    }
    if (command.operation === "graph.addInstance") {
      if (!x.defs.has(command.definitionId)) fail2("Unknown reusable audio graph");
      if (command.scope) {
        const d = x.defs.get(command.scope) ?? fail2("Unknown containing audio graph");
        d.nodes.push({
          key: uniqueName(command.definitionId, new Set(d.nodes.map((n) => n.key))),
          definition: command.definitionId
        });
        persist();
        return true;
      }
      const used = new Set(x.audio.instances.map((i3) => i3.path));
      let i2 = 1, path = command.path;
      if (!path) {
        do {
          path = `/audio/${command.definitionId}/${i2++}`;
        } while (used.has(path));
      }
      if (used.has(path)) fail2("Audio graph instance path already exists");
      x.audio.instances.push({
        definition: command.definitionId,
        path,
        label: command.label ?? `${x.defs.get(command.definitionId).label} ${x.audio.instances.filter((i3) => i3.definition === command.definitionId).length + 1}`
      });
      persist();
      return true;
    }
    if (command.operation === "graph.add" && command.scope) {
      const d = x.defs.get(command.scope) ?? fail2("Unknown containing audio graph");
      d.nodes.push({
        key: uniqueName(command.type, new Set(d.nodes.map((n) => n.key))),
        type: command.type
      });
      persist();
      return true;
    }
    if (command.operation === "graph.wrap") {
      if (!selected?.length || selected.some(
        (n) => !n || n.id === 1 || n.id === 3 || n.implementationKind?.startsWith("interface-")
      ) || new Set(command.ids).size !== selected.length || selected.some((n) => n.scope !== selected[0].scope))
        fail2("Select audio nodes from one graph to wrap");
      const labels = new Set(x.audio.definitions.map((d) => d.id));
      const id = command.definitionId ?? uniqueName((command.label ?? "audio-graph").toLowerCase(), new Set(labels));
      if (!name(id) || labels.has(id)) fail2("Use a new audio graph definition ID");
      const label2 = command.label?.trim() || "Audio graph";
      const scope = selected[0].scope, parent = x.groups.find((g) => g.path === scope);
      writeBindings(x);
      if (parent) {
        const d = x.defs.get(parent.definition), keys = new Set(
          [...parent.children].filter(([, c]) => selected.some((n) => n.id === c.id)).map(([k]) => k)
        );
        const { d: inner, bind } = extract(
          d.nodes,
          d.connections,
          d.inputs,
          d.outputs,
          d.parameters ?? [],
          keys,
          id,
          label2
        );
        for (const direction of ["inputs", "outputs"])
          for (const p of inner[direction]) {
            const child = parent.children.get(p.node), port2 = namedPort(
              child.children ? child[direction] : primitiveSpec(child)[direction],
              p.port
            );
            p.signal = port2.target?.signal ?? port2.signal;
          }
        const key = uniqueName(id, new Set(d.nodes.map((n) => n.key)));
        for (const g of x.groups.filter((g2) => g2.definition === parent.definition)) {
          const root = x.audio.instances.find((r) => r.path === g.root.path), next = {};
          for (const [k, b] of Object.entries(root.nodes)) {
            const local = k.startsWith(g.prefix) ? k.slice(g.prefix.length) : null;
            next[local !== null && keys.has(local.split("/")[0]) ? g.prefix + key + "/" + local : k] = b;
          }
          root.nodes = next;
        }
        d.nodes = [...d.nodes.filter((n) => !keys.has(n.key)), { key, definition: id }];
        d.connections = d.connections.filter((e) => !(keys.has(e.from) && keys.has(e.to))).map((e) => ({
          ...e,
          ...keys.has(e.from) ? { from: key, output: bind("outputs", e.from, e.output) } : {},
          ...keys.has(e.to) ? { to: key, input: bind("inputs", e.to, e.input) } : {}
        }));
        for (const direction of ["inputs", "outputs"])
          d[direction] = d[direction].map(
            (p) => keys.has(p.node) ? { ...p, node: key, port: bind(direction, p.node, p.port, p.signal) } : p
          );
        d.parameters = (d.parameters ?? []).map(
          (p) => keys.has(p.node) ? {
            ...p,
            node: key,
            parameter: inner.parameters.find(
              (v) => v.node === p.node && v.parameter === p.parameter
            ).name
          } : p
        );
        x.audio.definitions.push(inner);
      } else {
        const rootNodes = nodes.filter((n) => !n.scope), keyOf = (n) => "n" + n.id, keys = new Set(selected.map(keyOf));
        const defs = selected.map((n) => {
          const g = x.roots.find((g2) => g2.id === n.id);
          if (g) return { key: keyOf(n), definition: g.definition };
          const actual = project.signal.nodes.find((v) => v.id === n.id);
          if (project.assets?.some?.((a2) => a2.nodeId === n.id) || project.sampleBindings?.some?.(
            (a2) => a2.nodeId === n.id || a2.sourceNodeId === n.id || a2.targetNodeId === n.id
          ) || project.signal.captureSources?.some((a2) => a2.nodeId === n.id) || project.signal.selectedCaptureNodeId === n.id || project.signal.io?.inputBindings?.some((b) => b.nodeId === n.id) || project.signal.io?.outputBindings?.some((b) => b.nodeId === n.id))
            fail2(
              "Resource and host-channel bound nodes need explicit resource authoring before cloning"
            );
          return {
            key: keyOf(n),
            type: actual.type,
            config: constructorConfig(actual, catalog),
            values: n.parameters.map((p) => ({
              name: p.name,
              value: project.signal.initialParameters.find((v) => v.nodeId === n.id && v.id === p.id)?.value ?? p.default
            }))
          };
        });
        const rootIds = new Map(rootNodes.map((n) => [n.id, n]));
        const edges = view.audioEdges.filter((e) => rootIds.has(e.from) && rootIds.has(e.to));
        const connections = edges.map((e) => ({
          from: keyOf(rootIds.get(e.from)),
          output: rootIds.get(e.from).outputs[e.outputPort].name,
          to: keyOf(rootIds.get(e.to)),
          input: rootIds.get(e.to).inputs[e.inputPort].name
        }));
        const inputs = [], outputs = [], parameters2 = [];
        for (const n of selected) {
          for (const p of n.inputs)
            if (!(p.parameter !== void 0 && !view.audioEdges.some((e) => e.to === n.id && n.inputs[e.inputPort] === p)) && !connections.some((e) => e.to === keyOf(n) && e.input === p.name && keys.has(e.from)))
              inputs.push({ node: keyOf(n), port: p.name, signal: p.signal });
          for (const p of n.outputs)
            if (!connections.some((e) => e.from === keyOf(n) && e.output === p.name) || connections.some((e) => e.from === keyOf(n) && e.output === p.name && !keys.has(e.to)))
              outputs.push({ node: keyOf(n), port: p.name, signal: p.signal });
          for (const p of n.parameters.filter((p2) => p2.path))
            parameters2.push({
              name: keyOf(n) + "-" + p.name,
              node: keyOf(n),
              parameter: p.name,
              label: p.label,
              min: p.min,
              max: p.max,
              default: p.default,
              ...p.choices ? { choices: p.choices } : {},
              ...p.choiceValues ? { choiceValues: p.choiceValues } : {}
            });
        }
        const { d, bind } = extract(defs, connections, inputs, outputs, parameters2, keys, id, label2);
        const path = "/audio/" + id + "/1";
        if (x.audio.instances.some((i2) => i2.path === path))
          fail2("Audio graph instance path already exists");
        const instance = { path, definition: id, nodes: {} };
        for (const n of selected) {
          const g = x.roots.find((g2) => g2.id === n.id);
          if (g) {
            for (const [key, binding] of Object.entries(g.root.nodes))
              instance.nodes[keyOf(n) + "/" + key] = binding;
          } else instance.nodes[keyOf(n)] = { id: n.id, path: n.instance, adopt: true };
        }
        x.audio.instances = x.audio.instances.filter(
          (i2) => !selected.some((n) => n.instance === i2.path)
        );
        x.audio.instances.push(instance);
        x.audio.definitions.push(d);
        const reference2 = (n) => n.id === 1 ? "@input" : n.id === 3 ? "@output" : n.instance;
        edits.connections = [];
        for (const n of rootNodes)
          for (const p of n.inputs) {
            const e = connections.find((e2) => e2.to === keyOf(n) && e2.input === p.name);
            if (p.parameter !== void 0 && !e) continue;
            if (keys.has(keyOf(n)) && e && keys.has(e.from)) continue;
            const from = e && rootNodes.find((n2) => keyOf(n2) === e.from);
            edits.connections.push({
              to: keys.has(keyOf(n)) ? path : reference2(n),
              input: keys.has(keyOf(n)) ? bind("inputs", keyOf(n), p.name, p.signal) : p.name,
              from: from ? keys.has(keyOf(from)) ? path : reference2(from) : null,
              ...from ? {
                output: keys.has(keyOf(from)) ? bind(
                  "outputs",
                  keyOf(from),
                  e.output,
                  from.outputs.find((p2) => p2.name === e.output).signal
                ) : e.output
              } : {}
            });
          }
      }
      persist();
      return true;
    }
    const node2 = nodes.find((n) => n.id === command.id || n.instance === command.path);
    if (command.operation === "graph.position" && node2 && (node2.scope || node2.implementationKind === "composition")) {
      const world = command.space === "world";
      if (command.space && !world) fail2("Unknown graph position space");
      if (!Number.isFinite(command.x) || !Number.isFinite(command.y) || ![command.x, command.y].every((v) => world ? Math.abs(v) <= 1e6 : v >= 0 && v <= 1))
        fail2("Invalid graph position");
      edits.layout = [
        ...edits.layout.filter((p) => p.path !== node2.instance),
        {
          path: node2.instance,
          x: command.x,
          y: command.y,
          ...command.space ? { space: command.space } : {}
        }
      ];
      return true;
    }
    if (["graph.connect", "graph.disconnect"].includes(command.operation)) {
      const to = get(command.to), from = command.from && get(command.from);
      if (!to?.scope && !from?.scope) return false;
      if (!to?.scope || from && from.scope !== to.scope)
        fail2("Connect through the audio graph interface");
      const g = x.groups.find((g2) => g2.path === to.scope), d = x.defs.get(g.definition);
      const key = (n) => [...g.children].find(([, c]) => c.id === n?.id)?.[0];
      if (to.implementationKind === "interface-output") {
        const p = namedPort(d.outputs, command.input);
        if (command.operation === "graph.disconnect") p.node = null;
        else {
          if (!key(from)) fail2("Connect a child output to the graph output");
          p.node = key(from);
          p.port = command.output;
        }
      } else {
        if (!key(to)) fail2("Select an audio input");
        d.connections = d.connections.filter((e) => e.to !== key(to) || e.input !== command.input);
        const bound = d.inputs.find((p) => p.node === key(to) && p.port === command.input);
        if (bound) bound.node = null;
        if (from?.implementationKind === "interface-input") {
          const p = namedPort(d.inputs, command.output);
          p.node = key(to);
          p.port = command.input;
        } else if (command.operation === "graph.connect") {
          if (!key(from)) fail2("Select an audio output");
          d.connections.push({
            from: key(from),
            output: command.output,
            to: key(to),
            input: command.input
          });
        }
      }
      persist();
      return true;
    }
    if (command.operation === "graph.remove" && node2 && (node2.scope || node2.implementationKind === "composition")) {
      if (node2.implementationKind?.startsWith("interface-"))
        fail2("Edit the named interface in audio-graphs.json");
      let removed = [];
      if (node2.scope) {
        const g = x.groups.find((g2) => g2.path === node2.scope), d = x.defs.get(g.definition);
        const key = [...g.children].find(([, c]) => c.id === node2.id)[0];
        removed = x.leaves.filter(
          (l) => x.groups.some(
            (p) => p.definition === g.definition && l.root === p.root && (l.key === p.prefix + key || l.key.startsWith(p.prefix + key + "/"))
          )
        );
        d.nodes = d.nodes.filter((n) => n.key !== key);
        d.connections = d.connections.filter((e) => e.from !== key && e.to !== key);
        for (const direction of ["inputs", "outputs"])
          for (const p of d[direction]) if (p.node === key) p.node = null;
        d.parameters = (d.parameters ?? []).filter((p) => p.node !== key);
      } else {
        removed = x.leaves.filter((l) => l.root.path === node2.instance);
        x.audio.instances = x.audio.instances.filter((i2) => i2.path !== node2.instance);
        edits.connections = edits.connections.filter(
          (e) => e.from !== node2.instance && e.to !== node2.instance
        );
      }
      for (const leaf of removed) {
        if (leaf.adopt) {
          if (edits.nodes.some((n) => n.path === leaf.path))
            edits.nodes = edits.nodes.filter((n) => n.path !== leaf.path);
          else if (!edits.removed.includes(leaf.path)) edits.removed.push(leaf.path);
        }
        for (const instance of x.audio.instances)
          if (instance.path === leaf.root.path) delete instance.nodes?.[leaf.key];
      }
      edits.layout = edits.layout.filter(
        (p) => p.path !== node2.instance && !removed.some((l) => l.path === p.path)
      );
      persist();
      return true;
    }
    return false;
  }

  // packages/manifold/device.js
  var devices = /* @__PURE__ */ new WeakMap();
  var references = /* @__PURE__ */ new WeakMap();
  var fail3 = (message) => {
    throw new GraphContractError("invalid-device", message);
  };
  var named = (value) => {
    if (typeof value !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(value))
      fail3("Use a stable name containing letters, digits, underscores or hyphens");
    return value;
  };
  var ordered = (map) => [...map.entries()].sort(([a2], [b]) => a2 < b ? -1 : a2 > b ? 1 : 0);
  var reference = (data2, visible) => {
    const ref2 = Object.freeze(visible);
    references.set(ref2, data2);
    return ref2;
  };
  var ownerOf = (ref2, owner) => {
    const data2 = references.get(ref2);
    if (!data2 || data2.owner !== owner) fail3("References must belong to this device");
    return data2;
  };
  var audioKind = (channels) => Object.freeze({ signal: "audio", channels });
  var mono = audioKind(1);
  var stereo = audioKind(2);
  var lanesOf = (ref2) => {
    const data2 = references.get(ref2);
    if (data2.lanes) return data2.lanes;
    const count = data2.boundary ? data2.channels : 2;
    return Array.from({ length: count }, (_, channel) => ({ ref: ref2, channel }));
  };
  var select = (ref2) => (...channels) => {
    const data2 = references.get(ref2);
    const lanes = lanesOf(ref2);
    if (!channels.length || channels.some((c) => !Number.isInteger(c) || c < 0 || c >= lanes.length))
      fail3(`Select channels 0 to ${lanes.length - 1} of ${data2.key ?? data2.name}`);
    return audioReference(
      { owner: data2.owner, direction: data2.direction, signal: "audio", lanes: channels.map((c) => lanes[c]) },
      { channels: channels.length }
    );
  };
  var audioReference = (data2, visible) => {
    const ref2 = reference(data2, { ...visible, select: (...channels) => select(ref2)(...channels) });
    return ref2;
  };
  var isInputLane = (lane) => references.get(lane.ref).boundary === "inputs";
  var isDefaultPair = (pair2) => pair2[0] && pair2[1] && pair2[0].ref === pair2[1].ref && pair2[0].channel === 0 && pair2[1].channel === 1 && references.get(pair2[0].ref).channels === 2;
  var inputNodeName = (pair2) => isDefaultPair(pair2) ? references.get(pair2[0].ref).key : pair2.map((l) => l ? `${references.get(l.ref).key}/${l.channel}` : "silent").join("/");
  var audio = Object.freeze({
    mono,
    stereo,
    /** A bus of any width; one and two channels are mono and stereo. */
    channels(count) {
      if (!Number.isInteger(count) || count < 1) fail3("An audio bus has a whole number of channels, at least one");
      return count === 1 ? mono : count === 2 ? stereo : audioKind(count);
    },
    /** Channels of several sources as one source, for example a stereo pair from two mono buses. */
    join(...sources) {
      const datas = sources.map((ref2) => references.get(ref2));
      if (!datas.length || datas.some((d) => !d || d.signal !== "audio" || d.direction !== "outputs" || d.owner !== datas[0].owner))
        fail3("Join audio sources of one Device");
      return audioReference(
        { owner: datas[0].owner, direction: "outputs", signal: "audio", lanes: sources.flatMap(lanesOf) },
        { channels: sources.reduce((n, ref2) => n + lanesOf(ref2).length, 0) }
      );
    }
  });
  var midi = Object.freeze({ events: Object.freeze({ signal: "midi" }) });
  var lowPassFilter = Object.freeze({
    ...svf,
    label: "Low-pass filter",
    defaults: Object.freeze({ mode: 0 })
  });
  var sawOscillator = Object.freeze({
    ...oscillator,
    label: "Saw oscillator",
    defaults: Object.freeze({ waveform: 1 })
  });
  var sineOscillator = Object.freeze({
    ...oscillator,
    label: "Sine oscillator",
    defaults: Object.freeze({ waveform: 0 })
  });
  function createDevice({ id, name: name3 } = {}) {
    named(id);
    if (typeof name3 !== "string" || !name3.trim() || name3 !== name3.trim())
      fail3("Give the device a display name");
    const state = {
      id,
      name: name3,
      nodes: /* @__PURE__ */ new Map(),
      inputs: /* @__PURE__ */ new Map(),
      outputs: /* @__PURE__ */ new Map(),
      controls: /* @__PURE__ */ new Map(),
      connections: [],
      layout: [],
      groups: [],
      network: null,
      onNetwork: null,
      // The face in declaration order: controls and labels.
      face: [],
      paint: null,
      webView: null
    };
    const boundary = (direction, key, kind, options = {}) => {
      named(key);
      const isAudio = kind?.signal === "audio" && Number.isInteger(kind.channels) && kind.channels >= 1;
      if (!isAudio && kind !== midi.events)
        fail3("Device boundaries are audio buses (audio.mono, audio.stereo, audio.channels(n)) or MIDI events");
      if (direction === "outputs" && !isAudio)
        fail3("MIDI output lowering is not implemented");
      const allowed = isAudio ? direction === "inputs" ? ["name", "optional"] : ["name"] : [];
      if (!options || typeof options !== "object" || Object.keys(options).some((k) => !allowed.includes(k)))
        fail3(allowed.length ? `Bus options are ${allowed.join(" and ")}` : "MIDI inputs take no options");
      if (options.name !== void 0 && (typeof options.name !== "string" || !options.name.trim()))
        fail3("Give the bus a display name");
      if (options.optional !== void 0 && typeof options.optional !== "boolean")
        fail3("optional is true or false");
      if (state[direction].has(key)) fail3(`Duplicate ${direction} name: ${key}`);
      if (kind === midi.events && [...state.inputs.values()].some((ref3) => ref3.signal === "midi"))
        fail3("The current host exposes one MIDI event input");
      const data2 = {
        owner: device,
        boundary: direction,
        key,
        direction: direction === "inputs" ? "outputs" : "inputs",
        signal: kind.signal,
        ...isAudio ? { channels: kind.channels, label: options.name ?? key, optional: options.optional ?? false } : {}
      };
      const ref2 = isAudio ? audioReference(data2, { name: key, ...kind }) : reference(data2, { name: key, ...kind });
      state[direction].set(key, ref2);
      return ref2;
    };
    const device = Object.freeze({
      id,
      name: name3,
      get inputs() {
        return Object.freeze(Object.fromEntries(state.inputs));
      },
      get outputs() {
        return Object.freeze(Object.fromEntries(state.outputs));
      },
      input: (key, kind, options) => boundary("inputs", key, kind, options),
      output: (key, kind, options) => boundary("outputs", key, kind, options),
      add(key, definition2, options = {}) {
        named(key);
        if (state.nodes.has(key)) fail3(`Duplicate processor name: ${key}`);
        if (devices.has(definition2)) {
          if (Object.keys(options).length)
            fail3("Configure a nested Device through its instance.configure method");
          return addDevice(device, state, key, definition2);
        }
        if (!definition2 || typeof definition2 !== "object" || typeof definition2.type !== "string")
          fail3("Import a processor definition and pass it directly to add");
        const canonical = getPrimitive(definition2.type);
        if (definition2.code !== canonical.code) fail3("Expected a known rich processor definition");
        if (["input.raw", "input.sidechain", "midi-input", "output"].includes(definition2.type))
          fail3("Declare device boundaries with input/output");
        const config = options.config ?? {};
        if (Object.keys(options).some((key2) => key2 !== "config")) fail3("Unknown processor option");
        const described = new GraphWorkspace();
        const spec = described.describeNode(described.add(canonical.type, { id: 4, config }));
        const node2 = {
          key,
          definition: canonical,
          config: structuredClone(config),
          values: { ...definition2.defaults ?? {} },
          partials: [],
          sample: null
        };
        const parameters2 = Object.fromEntries(
          (spec.parameters ?? []).filter((p) => p.name).map((p) => [p.name, reference({ owner: device, node: node2, parameter: p.name }, { ...p })])
        );
        const ports = (direction) => Object.freeze(
          Object.fromEntries(
            spec[direction].map((port2) => [
              port2.name,
              (port2.signal === "audio" ? audioReference : reference)(
                { owner: device, node: node2, direction, name: port2.name, signal: port2.signal },
                { ...port2 }
              )
            ])
          )
        );
        const instance = Object.freeze({
          name: key,
          definition: definition2,
          parameters: Object.freeze(parameters2),
          inputs: ports("inputs"),
          outputs: ports("outputs"),
          configure(values) {
            if (!values || Array.isArray(values) || typeof values !== "object")
              fail3("configure expects named initial parameter values");
            for (const name4 of Object.keys(values))
              if (!Object.hasOwn(parameters2, name4)) fail3(`Unknown ${key} parameter: ${name4}`);
            Object.assign(node2.values, values);
            return instance;
          },
          // Authored data for partial-set and sine-bank processors; one entry per target.
          partials(set) {
            if (!set || Array.isArray(set) || typeof set !== "object")
              fail3("partials expects { fundamental, values } or { fundamental, partials }");
            const target = set.target ?? 0;
            node2.partials = [
              ...node2.partials.filter((entry) => (entry.target ?? 0) !== target),
              structuredClone(set)
            ];
            return instance;
          },
          // Stereo-interleaved PCM owned by this sample or loop processor.
          sample(pcm, { rate, label: label2 = "" } = {}) {
            if (!(pcm instanceof Float32Array) || !Number.isFinite(rate) || typeof label2 !== "string")
              fail3("sample expects interleaved stereo Float32Array PCM and { rate, label }");
            node2.sample = { pcm: new Float32Array(pcm), rate, label: label2 };
            return instance;
          }
        });
        references.set(instance, { owner: device, node: node2 });
        state.nodes.set(key, node2);
        return instance;
      },
      control(key, parameter2, options) {
        named(key);
        if (state.controls.has(key)) fail3(`Duplicate control name: ${key}`);
        const target = ownerOf(parameter2, device);
        if (!target.parameter) fail3("Controls target processor parameters");
        options ?? (options = references.get(parameter2)?.options);
        if (options && references.get(parameter2)?.options === options)
          options = Object.fromEntries(
            Object.entries(options).filter(
              ([key2]) => ["label", "min", "max", "default", "unit", "group", "style"].includes(key2)
            )
          );
        if ([...state.controls.values()].some(
          (c) => c.target.node === target.node && c.target.parameter === target.parameter
        ))
          fail3("Reuse the existing control reference for this parameter");
        if (!options || typeof options.label !== "string" || !options.label.trim())
          fail3("Give the control a label");
        if (Object.keys(options).some(
          (k) => !["label", "min", "max", "default", "unit", "group", "style"].includes(k)
        ))
          fail3("Unknown control option");
        if (options.unit !== void 0 && typeof options.unit !== "string")
          fail3("Control units must be text");
        if (options.group !== void 0 && (typeof options.group !== "string" || !options.group.trim()))
          fail3("Control groups must be non-empty text");
        if (options.style !== void 0 && (!options.style || typeof options.style !== "object" || Array.isArray(options.style) || Object.entries(options.style).some(
          ([key2, value]) => !["accent", "background", "text"].includes(key2) || typeof value !== "string" || !/^#[0-9a-f]{6}$/i.test(value)
        )))
          fail3("Style accepts accent, background and text as six-digit hex colors");
        options = {
          ...options,
          ...options.style ? { style: Object.freeze({ ...options.style }) } : {}
        };
        const control = reference(
          { owner: device, target },
          { id: key, path: `/${key}`, parameter: parameter2, ...options }
        );
        state.controls.set(key, { target, control });
        state.face.push({ control: key });
        return control;
      },
      group(id2, instances, { label: label2 } = {}) {
        named(id2);
        if (!Array.isArray(instances) || instances.length < 2 || new Set(instances).size !== instances.length || typeof label2 !== "string" || !label2.trim() || state.groups.some((group) => group.id === id2))
          fail3("Group needs a unique name, label and at least two distinct processors");
        const keys = instances.map((instance) => ownerOf(instance, device).node?.key);
        if (keys.some((key) => !key)) fail3("Group members must be processors in this Device");
        state.groups.push({ id: id2, label: label2, keys });
        return device;
      },
      place(instance, position) {
        const { node: node2 } = ownerOf(instance, device);
        if (!node2 || !position || ![position.x, position.y].every(Number.isFinite) || Math.abs(position.x) > 1e6 || Math.abs(position.y) > 1e6 || position.space !== void 0 && position.space !== "world")
          fail3("Place a processor with finite world coordinates");
        state.layout = [
          ...state.layout.filter((item) => item.key !== node2.key),
          { key: node2.key, ...position, space: "world" }
        ];
        return device;
      },
      // Host networking this device needs: tcp, udp, osc, oscQuery addresses and
      // Link. The optional handler turns incoming messages into control changes:
      // (event, live) => ({ set: [[control, value], ...], reply }) or null.
      network(settings, onEvent) {
        if (!settings || Array.isArray(settings) || typeof settings !== "object")
          fail3("network expects host network settings");
        if (onEvent !== void 0 && typeof onEvent !== "function")
          fail3("The network handler must be a function");
        state.network = structuredClone(settings);
        state.onNetwork = onEvent ?? null;
        return device;
      },
      // A heading or text on the device's face, placed among its controls.
      label(id2, text, { group, fontSize, style } = {}) {
        named(id2);
        if (typeof text !== "string" || !text.trim()) fail3("A label needs text");
        if (state.face.some((entry) => entry.label?.id === id2) || state.controls.has(id2))
          fail3(`Duplicate face name: ${id2}`);
        if (group !== void 0 && (typeof group !== "string" || !group.trim()))
          fail3("Label groups must be non-empty text");
        if (fontSize !== void 0 && !Number.isFinite(fontSize)) fail3("fontSize must be a number");
        state.face.push({
          label: {
            id: id2,
            text,
            ...group ? { group } : {},
            ...fontSize !== void 0 ? { fontSize } : {},
            ...style ? { style: Object.freeze({ ...style }) } : {}
          }
        });
        return device;
      },
      // A face drawn every frame: (ui, live) => { ui.control(cutoff); ... }.
      present(paint) {
        if (typeof paint !== "function") fail3("present expects a paint function");
        state.paint = paint;
        return device;
      },
      // A custom web face: a module with a default createView export, its exact
      // dependency versions, height and optional layout.
      webView(view) {
        if (!view || typeof view !== "object" || typeof view.source !== "string")
          fail3("webView expects { source, dependencies, height }");
        state.webView = { version: 1, ...view };
        return device;
      },
      connect(from, to) {
        const source14 = ownerOf(from, device), target = ownerOf(to, device);
        if (source14.direction !== "outputs" || target.direction !== "inputs" || source14.signal !== target.signal)
          fail3("Connect an output to an input of the same signal type");
        if (target.lanes && !target.lanes.every((l) => references.get(l.ref).boundary === "outputs"))
          fail3("Select channels of Device outputs; a processor input takes a whole stereo source");
        if (source14.signal === "audio") {
          const [a2, b] = [lanesOf(from).length, lanesOf(to).length];
          if (a2 !== b) fail3(`Connect ${a2} channel${a2 === 1 ? "" : "s"} to ${b}; select or join channels to match`);
          const taken = state.connections.filter((e) => references.get(e.to).signal === "audio").flatMap((e) => lanesOf(e.to));
          if (lanesOf(to).some((l) => taken.some((t) => t.ref === l.ref && t.channel === l.channel)))
            fail3("Input is already connected");
        } else if (state.connections.some((edge) => edge.to === to)) fail3("Input is already connected");
        state.connections.push({ from, to });
        return device;
      }
    });
    devices.set(device, state);
    return device;
  }
  function createEffect(identity) {
    const device = createDevice(identity);
    device.input("audio", audio.stereo);
    device.output("audio", audio.stereo);
    return device;
  }
  function createInstrument(identity) {
    const device = createDevice(identity);
    device.input("midi", midi.events);
    device.output("audio", audio.stereo);
    return device;
  }
  var isDevice = (value) => devices.has(value);
  function addDevice(owner, state, key, definition2) {
    const child = devices.get(definition2);
    const node2 = { key, device: definition2, values: {} };
    const ports = (direction) => Object.freeze(
      Object.fromEntries(
        ordered(child[direction]).map(([name3, ref2]) => [
          name3,
          reference(
            { owner, node: node2, direction, name: name3, signal: ref2.signal },
            { name: name3, signal: ref2.signal }
          )
        ])
      )
    );
    const controls = Object.freeze(
      Object.fromEntries(
        ordered(child.controls).map(([name3, entry]) => {
          const data2 = { owner, node: node2, parameter: name3, options: entry.control };
          const parameter2 = reference(data2, { name: name3, ...entry.control });
          return [
            name3,
            reference(
              { ...data2, target: data2 },
              { ...entry.control, id: name3, path: `/${key}/${name3}`, parameter: parameter2 }
            )
          ];
        })
      )
    );
    const instance = Object.freeze({
      name: key,
      definition: definition2,
      inputs: ports("inputs"),
      outputs: ports("outputs"),
      controls,
      parameters: controls,
      configure(values) {
        if (!values || Array.isArray(values) || typeof values !== "object" || Object.keys(values).some((name3) => !Object.hasOwn(controls, name3)))
          fail3("Configure a nested Device using its declared control names");
        for (const [name3, value] of Object.entries(values)) {
          const control = controls[name3];
          if (!Number.isFinite(value) || value < control.min || value > control.max)
            fail3(`Invalid initial value for ${name3}`);
        }
        Object.assign(node2.values, values);
        return instance;
      }
    });
    references.set(instance, { owner, node: node2 });
    state.nodes.set(key, node2);
    return instance;
  }
  function deviceControlPath(device, control) {
    const state = devices.get(device);
    if (state && [...state.controls.values()].some((entry) => entry.control === control))
      return control.path;
    const ref2 = references.get(control);
    if (ref2?.owner === device && ref2.node?.device && ref2.target) return control.path;
    fail3("Use a control declared by the device prepared in this host");
  }
  function lowerDevice(device, { previous } = {}) {
    const state = devices.get(device);
    if (!state) fail3("Expected a Device declaration");
    if (previous) GraphWorkspace.fromProject(previous);
    const graph = new GraphWorkspace();
    const oldIds = new Map((previous?.instances ?? []).map((i2) => [i2.path, i2.nodeId]));
    const occupied = /* @__PURE__ */ new Set([1, 3, ...(previous?.signal.nodes ?? []).map((n) => n.id)]);
    let nextId = 4;
    const allocate = (path) => {
      if (oldIds.has(path)) return oldIds.get(path);
      while (occupied.has(nextId)) nextId++;
      const id = nextId++;
      if (id > 4294967295) fail3("Device node identity capacity exceeded");
      occupied.add(id);
      return id;
    };
    const contexts = [], declarations = [], definitions2 = /* @__PURE__ */ new Map();
    function expand2(value, path, parent = null, instance = null, ancestors = []) {
      if (ancestors.includes(value)) fail3("A Device cannot contain itself recursively");
      const state2 = devices.get(value);
      if (definitions2.has(state2.id) && definitions2.get(state2.id) !== value)
        fail3("Different Device definitions need distinct IDs");
      definitions2.set(state2.id, value);
      const context = {
        state: state2,
        path,
        parent,
        instance,
        children: /* @__PURE__ */ new Map(),
        handles: /* @__PURE__ */ new Map(),
        inputs: /* @__PURE__ */ new Map()
      };
      contexts.push(context);
      if (parent) {
        for (const ref2 of [...state2.inputs.values(), ...state2.outputs.values()])
          if (references.get(ref2).signal === "audio" && references.get(ref2).channels !== 2)
            fail3("A Device used inside another Device has stereo audio boundaries");
        if (state2.connections.some((e) => references.get(e.from).lanes || references.get(e.to).lanes))
          fail3("Select and join channels on the outer Device");
      }
      for (const [key, node2] of ordered(state2.nodes)) {
        if (node2.device)
          context.children.set(
            node2,
            expand2(node2.device, `${path}/processors/${key}`, context, node2, [...ancestors, value])
          );
        else
          declarations.push({
            context,
            node: node2,
            path: `${path}/processors/${key}`,
            type: node2.definition.type,
            config: node2.config
          });
      }
      if (!parent) {
        for (const [key, ref2] of ordered(state2.inputs))
          if (references.get(ref2).signal !== "audio" || references.get(ref2).channels === 2)
            declarations.push({
              context,
              ref: ref2,
              path: `${path}/inputs/${key}`,
              type: ref2.signal === "audio" ? "input.raw" : "midi-input"
            });
      }
      return context;
    }
    const root = expand2(device, `/device/${state.id}`);
    const isRootOutput = (ref2) => lanesOf(ref2).every((l) => references.get(l.ref).boundary === "outputs");
    const outputPairs = (lanes) => {
      const carried = lanes.filter(isInputLane), pairs = [];
      for (let i2 = 0; i2 < carried.length; i2 += 2) pairs.push([carried[i2], carried[i2 + 1] ?? null]);
      return pairs;
    };
    const selected = /* @__PURE__ */ new Map();
    const needInputNode = (pair2) => {
      if (isDefaultPair(pair2)) return;
      const name3 = inputNodeName(pair2);
      if (!selected.has(name3)) {
        selected.set(name3, { pair: pair2, handle: null });
        declarations.push({ context: root, selection: name3, path: `${root.path}/inputs/${name3}`, type: "input.raw" });
      }
    };
    for (const edge of root.state.connections) {
      if (references.get(edge.from).signal !== "audio") continue;
      const lanes = lanesOf(edge.from);
      if (isRootOutput(edge.to)) outputPairs(lanes).forEach(needInputNode);
      else if (lanes.some(isInputLane)) {
        if (!lanes.every(isInputLane))
          fail3("A processor input takes channels from Device inputs or one processor output, not both");
        needInputNode(lanes);
      }
    }
    const inputNode = (pair2) => isDefaultPair(pair2) ? root.inputs.get(pair2[0].ref) : selected.get(inputNodeName(pair2)).handle;
    for (const declaration of declarations.sort(
      (a2, b) => a2.path < b.path ? -1 : a2.path > b.path ? 1 : 0
    )) {
      const handle = graph.add(declaration.type, {
        id: allocate(declaration.path),
        config: declaration.config ?? {}
      });
      graph.registerInstance(declaration.path, handle);
      if (declaration.node) {
        declaration.context.handles.set(declaration.node, handle);
        for (const [name3, value] of Object.entries(declaration.node.values))
          handle.parameter(name3).set(value);
        for (const set of declaration.node.partials) graph.partials(handle, set);
        if (declaration.node.sample) {
          const { pcm, rate, label: label2 } = declaration.node.sample;
          graph.setSampleAsset(handle, pcm, rate, label2);
        }
      } else if (declaration.selection) selected.get(declaration.selection).handle = handle;
      else declaration.context.inputs.set(declaration.ref, handle);
    }
    const incoming = (context, ref2) => context.state.connections.find((edge) => edge.to === ref2)?.from;
    function source14(context, ref2, visiting = /* @__PURE__ */ new Set()) {
      if (!ref2) return null;
      const token = context.path + ":" + context.state.connections.findIndex((e) => e.from === ref2);
      if (visiting.has(token)) fail3("Recursive Device boundary connection");
      const trail = /* @__PURE__ */ new Set([...visiting, token]);
      const data2 = references.get(ref2);
      if (data2.lanes) {
        const [a2, b] = data2.lanes;
        if (data2.lanes.every(isInputLane)) return inputNode(data2.lanes).output("out");
        if (data2.lanes.length === 2 && a2.ref === b.ref && a2.channel === 0 && b.channel === 1)
          return source14(context, a2.ref, trail);
        fail3("Selected processor channels can feed Device outputs; a processor input takes a whole output");
      }
      if (data2.boundary === "inputs") {
        if (!context.parent) return context.inputs.get(ref2).output("out");
        const edge = context.parent.state.connections.find((e) => {
          const to = references.get(e.to);
          return to.node === context.instance && to.name === data2.key;
        });
        return source14(context.parent, edge?.from, trail);
      }
      if (data2.node?.device) {
        const child = context.children.get(data2.node);
        return source14(child, incoming(child, child.state.outputs.get(data2.name)), trail);
      }
      return context.handles.get(data2.node).output(data2.name);
    }
    function parameter2(context, target) {
      if (target.node.device) {
        const child = context.children.get(target.node);
        return parameter2(child, child.state.controls.get(target.parameter).target);
      }
      return context.handles.get(target.node).parameter(target.parameter);
    }
    for (const context of contexts) {
      for (const edge of context.state.connections) {
        const to = references.get(edge.to);
        if (to.boundary || to.lanes || to.node.device) continue;
        const from = source14(context, edge.from);
        if (from) graph.connect(from, context.handles.get(to.node).input(to.name));
      }
    }
    const audioInputs = [...state.inputs].filter(([, ref2]) => ref2.signal === "audio");
    const outputs = [...state.outputs];
    const busIndex = (ref2) => audioInputs.findIndex(([, input]) => input === ref2);
    const declared = (ref2) => references.get(ref2);
    const outputChannels = new Map(outputs.map(([, ref2]) => [ref2, Array(declared(ref2).channels).fill(null)]));
    for (const edge of root.state.connections) {
      if (references.get(edge.from).signal !== "audio" || !isRootOutput(edge.to)) continue;
      const lanes = lanesOf(edge.from), targets = lanesOf(edge.to), carried = /* @__PURE__ */ new Map();
      for (const pair2 of outputPairs(lanes))
        pair2.forEach((lane, channel) => lane && carried.set(lane, { node: inputNode(pair2), channel }));
      lanes.forEach((lane, index) => {
        const target = targets[index];
        if (carried.has(lane)) {
          const { node: node2, channel } = carried.get(lane);
          outputChannels.get(target.ref)[target.channel] = { nodeId: node2.id, outputPort: 0, channel };
        } else {
          const from = source14(root, lane.ref);
          outputChannels.get(target.ref)[target.channel] = from ? { nodeId: from.nodeId, outputPort: from.index, channel: lane.channel } : null;
        }
      });
    }
    graph.setIoLayout({
      version: 1,
      inputs: audioInputs.map(([id, ref2]) => ({ id, name: declared(ref2).label, channels: declared(ref2).channels, optional: declared(ref2).optional })),
      outputs: outputs.map(([id, ref2]) => ({ id, name: declared(ref2).label, channels: declared(ref2).channels, optional: false })),
      inputBindings: [
        { nodeId: graph.input.id, channels: [null, null] },
        ...audioInputs.filter(([, ref2]) => declared(ref2).channels === 2).map(([, ref2]) => ({
          nodeId: root.inputs.get(ref2).id,
          channels: [0, 1].map((channel) => ({ bus: busIndex(ref2), channel }))
        })),
        ...[...selected.values()].map(({ pair: pair2, handle }) => ({
          nodeId: handle.id,
          channels: pair2.map((lane) => lane ? { bus: busIndex(lane.ref), channel: lane.channel } : null)
        }))
      ],
      outputBindings: outputs.flatMap(([, ref2]) => outputChannels.get(ref2))
    });
    const assignments = new Map((previous?.hostAssignments ?? []).filter((a2) => a2.path !== void 0).map((a2) => [a2.path, a2.slot]));
    for (const endpoint of previous?.endpoints ?? []) {
      const binding = previous.hostBindings?.find((b) => b.nodeId === endpoint.nodeId && b.id === endpoint.id);
      if (binding && !assignments.has(endpoint.path)) assignments.set(endpoint.path, binding.slot);
    }
    const anonymousSlots = new Set((previous?.hostAssignments ?? []).filter((a2) => a2.path === void 0).map((a2) => a2.slot));
    for (const binding of previous?.hostBindings ?? []) if (![...assignments.values()].includes(binding.slot)) anonymousSlots.add(binding.slot);
    graph.reserveHostSlots([...assignments].map(([path, slot]) => ({ slot, path })).concat([...anonymousSlots].map((slot) => ({ slot }))));
    const oldSlots = assignments;
    const usedSlots = /* @__PURE__ */ new Set([...assignments.values(), ...anonymousSlots, ...(previous?.hostBindings ?? []).map((b) => b.slot)]);
    const view = [], exposed = /* @__PURE__ */ new Set();
    for (const context of contexts) {
      const controlPrefix = context === root ? "" : context.path.slice(root.path.length).replaceAll("/processors/", "/");
      for (const [key, { target, control }] of ordered(context.state.controls)) {
        const targetParameter = parameter2(context, target);
        const targetKey = targetParameter.node.id + ":" + targetParameter.description.id;
        if (exposed.has(targetKey)) continue;
        exposed.add(targetKey);
        const initial = context.instance?.values[key] ?? control.default;
        const path = `${controlPrefix}/${key}`;
        const definition2 = { ...control, path, default: initial };
        targetParameter.expose(definition2);
        const previousEndpoint = previous?.endpoints?.find((endpoint) => endpoint.path === path);
        const intentionallyUnbound = previousEndpoint && Object.hasOwn(previous, "hostBindings") && !previous.hostBindings.some((binding) => binding.nodeId === previousEndpoint.nodeId && binding.id === previousEndpoint.id);
        let slot = oldSlots.get(path);
        if (slot === void 0) {
          slot = 0;
          while (usedSlots.has(slot)) slot++;
        }
        if (!intentionallyUnbound) {
          usedSlots.add(slot);
          graph.bindHostSlot(slot, targetParameter.node, targetParameter.description.id);
        }
        view.push({
          order: [contexts.indexOf(context), context.state.face.findIndex((entry) => entry.control === key)],
          id: controlPrefix ? path : control.id,
          type: "parameter",
          path,
          label: control.label,
          ...targetParameter.description.choices ? {
            choices: [...targetParameter.description.choices],
            choiceValues: targetParameter.description.choices.map((_, index) => targetParameter.description.choiceValues?.[index] ?? index),
            disabledChoices: targetParameter.description.choices.flatMap((_, index) => {
              const value = targetParameter.description.choiceValues?.[index] ?? index;
              return value < control.min || value > control.max ? [index] : [];
            })
          } : {},
          ...control.unit ? { unit: control.unit } : {},
          ...control.group ? { group: control.group } : {},
          ...control.style ? { style: { ...control.style } } : {}
        });
      }
    }
    root.state.face.forEach((entry, index) => {
      if (entry.label)
        view.push({ order: [0, index], ...entry.label, type: "label", label: entry.label.text, text: void 0 });
    });
    for (const entry of view) delete entry.text;
    view.sort((a2, b) => a2.order[0] - b.order[0] || a2.order[1] - b.order[1]);
    for (const entry of view) delete entry.order;
    for (const context of contexts)
      if (context !== root && context.state.network)
        fail3("Declare networking on the outer Device");
    const project = graph.toProject();
    const layout = contexts.flatMap(
      (context) => context.state.layout.map(({ key, ...position }) => ({
        path: `${context.path}/processors/${key}`,
        ...position
      }))
    );
    const hierarchy = contexts.map((context) => ({
      path: context.path,
      scope: context.parent?.path === root.path ? "" : context.parent?.path ?? "",
      root: context === root,
      definition: context.state.id,
      label: context.state.name,
      inputs: ordered(context.state.inputs).map(([name3, ref2]) => ({ name: name3, signal: ref2.signal })),
      outputs: ordered(context.state.outputs).map(([name3, ref2]) => ({ name: name3, signal: ref2.signal })),
      nodes: ordered(context.state.nodes).map(([key, node2]) => ({
        key,
        path: `${context.path}/processors/${key}`,
        id: node2.device ? graphCanvasId(`${context.path}/processors/${key}`) : context.handles.get(node2).id,
        definition: node2.device ? devices.get(node2.device).id : null
      })),
      edges: context.state.connections.map((edge) => {
        const endpoint = (ref2) => {
          const data2 = references.get(ref2);
          if (data2.lanes)
            return data2.lanes.length === 2 && data2.lanes.every(isInputLane) ? { boundary: "inputs", name: inputNodeName(data2.lanes) } : null;
          if (data2.boundary) return data2.channels === void 0 || data2.channels === 2 ? { boundary: data2.boundary, name: data2.key } : null;
          return { key: data2.node.key, direction: data2.direction, name: data2.name };
        };
        return { from: endpoint(edge.from), to: endpoint(edge.to) };
      }).filter((edge) => edge.from && edge.to)
    }));
    if ([...root.state.inputs.values()].some((ref2) => ref2.signal === "midi")) {
      view.push({ id: "keyboard", type: "keyboard", firstNote: 48, noteCount: 25, group: "Play" });
    }
    return {
      graph,
      project,
      view,
      editorGraph: {
        deviceHierarchy: hierarchy,
        layout,
        groups: contexts.flatMap(
          (context) => context.state.groups.map(({ keys, ...group }) => ({
            ...group,
            id: context.path + "/" + group.id,
            paths: keys.map((key) => `${context.path}/processors/${key}`)
          }))
        )
      },
      network: state.network ? structuredClone(state.network) : null,
      ...state.onNetwork ? { onNetwork: networkHandler(device, state.onNetwork, view) } : {},
      ...state.paint ? { paint: presenter(device, state.paint, view) } : {},
      ...state.webView ? { webView: structuredClone(state.webView) } : {},
      identity: Object.freeze({ id: state.id, name: state.name })
    };
  }
  function liveValues(device, view, snapshot) {
    const state = devices.get(device);
    const byPath = new Map([...state.controls.values()].map(({ control }) => [control.path, control]));
    return Object.freeze({
      value: (control) => parameterValue(snapshot.graph, deviceControlPath(device, control)),
      control: (path) => byPath.get(path) ?? null
    });
  }
  function presenter(device, paint, view) {
    return (ui, snapshot) => {
      const drawn = /* @__PURE__ */ new Set();
      const surface = Object.freeze({
        control(control, options = {}) {
          const path = deviceControlPath(device, control);
          const declared = view.find((component) => component.path === path) ?? {};
          drawn.add(path);
          ui.parameter(path, { ...declared, ...options });
        },
        label: (text, { id, ...options } = {}) => ui.label(text, id, options),
        curve: (options) => ui.curve(options),
        keyboard: (options = {}) => ui.keyboard(options),
        // The response of a filter whose controls are named type, cutoff and resonance.
        filterResponse: (id = "response") => ui.filterResponse("", id)
      });
      const result = paint(surface, liveValues(device, view, snapshot));
      for (const component of view)
        if (component.type === "parameter" && !drawn.has(component.path))
          ui.parameter(component.path, component);
      return result;
    };
  }
  function networkHandler(device, handler, view) {
    return (event, snapshot) => {
      const result = handler(event, liveValues(device, view, snapshot));
      if (!result) return null;
      if (result.then) fail3("Network handlers must be synchronous");
      const edits = (result.set ?? []).map(([control, value]) => ({
        path: deviceControlPath(device, control),
        value
      }));
      if (!edits.length) return null;
      return {
        command: edits.length === 1 ? { operation: "parameter.set", ...edits[0] } : { operation: "parameter.batch", edits },
        ...result.reply !== void 0 ? { reply: result.reply } : {}
      };
    };
  }

  // packages/manifold/network-definition.js
  var _handler;
  var NetworkDefinition = class {
    constructor(settings) {
      __privateAdd(this, _handler, null);
      this.settings = settings;
    }
    onEvent(handler) {
      if (typeof handler !== "function") throw new TypeError("Network event handler must be a function");
      __privateSet(this, _handler, handler);
      return this;
    }
    get handler() {
      return __privateGet(this, _handler);
    }
  };
  _handler = new WeakMap();
  function defineNetwork(settings) {
    return new NetworkDefinition(settings);
  }
  function unpackNetwork(value) {
    return value instanceof NetworkDefinition ? { settings: value.settings, handler: value.handler } : null;
  }

  // packages/manifold/examples/main-voice-control.mjs
  function chooseMainVoice(voices) {
    const idle = voices.findIndex((v) => !v.active || v.envelopeStage === "idle");
    if (idle >= 0) return idle;
    let release = -1;
    for (let index = 0; index < voices.length; index++) {
      if (voices[index].envelopeStage === "release" && (release < 0 || voices[index].envelopeLevel < voices[release].envelopeLevel))
        release = index;
    }
    if (release >= 0) return release;
    return voices.reduce((oldest, v, index) => v.stamp < voices[oldest].stamp ? index : oldest, 0);
  }

  // packages/manifold/examples/oscillator-preview.mjs
  var previewClamp = (v, a2, b) => Math.max(a2, Math.min(b, v));
  var previewFract = (v) => v - Math.floor(v);
  function oscillatorPreviewWave(type, p, width) {
    p = previewFract(p);
    switch (type) {
      case 0:
        return Math.sin(p * 2 * Math.PI);
      case 1:
        return 2 * p - 1;
      case 2:
        return p < 0.5 ? 1 : -1;
      case 3:
        return p < 0.5 ? 4 * p - 1 : 3 - 4 * p;
      case 4:
        return (2 * p - 1 + Math.sin(p * 2 * Math.PI)) * 0.5;
      case 5:
        return (previewFract(Math.sin(p * 43758.5453)) * 2 - 1) * 0.5;
      case 6:
        return p < width ? 1 : -1;
      case 7:
        return (2 * p - 1 + (2 * previewFract(p * 1.01) - 1) * 0.5 + (2 * previewFract(p * 0.99) - 1) * 0.5) * 0.5;
    }
    return 0;
  }
  function oscillatorPreviewRecipe(type, width) {
    const out = [], add = (ratio, amplitude, phase = 0) => {
      if (amplitude > 1e-6 && out.length < 12) out.push({ ratio, amplitude, phase });
    };
    if (type === 0) add(1, 1);
    else if (type === 1 || type === 4)
      for (let h = 1; h <= 12; h++) add(h, type === 1 ? 1 / h : (h === 1 ? 0.45 : 0) + 0.55 / h);
    else if (type === 2 || type === 3)
      for (let i2 = 0; i2 < 12; i2++) {
        const h = 2 * i2 + 1;
        add(h, type === 2 ? 1 / h : 1 / (h * h), type === 2 ? 0 : (i2 % 2 ? 1 : -1) * Math.PI * 0.5);
      }
    else if (type === 5) {
      const r = [1, 1.37, 1.93, 2.58, 3.11, 3.93, 5.17, 6.44, 8.13, 10.37, 13.11, 16.51], a2 = [1, 0.91, 0.82, 0.74, 0.67, 0.6, 0.52, 0.45, 0.38, 0.31, 0.25, 0.2], p = [0, 0.63, 1.42, 2.17, 0.88, 2.74, 1.11, 2.49, 0.37, 1.96, 2.81, 0.94];
      r.forEach((v, i2) => add(v, a2[i2], p[i2]));
    } else if (type === 6)
      for (let h = 1; h <= 12; h++) {
        const c = Math.sin(Math.PI * h * width);
        add(h, Math.abs(c) / h, c < 0 ? Math.PI : 0);
      }
    else if (type === 7) {
      const d = [-18, -7, 0, 8, 19], g = [0.55, 0.82, 1, 0.79, 0.5], p = [0.17, 0.51, 0, 0.33, 0.74];
      d.forEach((v, i2) => add(2 ** (v / 1200), g[i2], p[i2]));
    }
    return out;
  }
  function oscillatorPreviewDrive(x, drive, shape, bias) {
    const clip = (v) => previewClamp(v, -1, 1);
    if (drive <= 1e-4) return clip(x);
    const transfer = (value) => {
      if (shape === 1) {
        const g2 = 1 + drive * 1.35;
        return Math.atan(value * g2) / Math.atan(g2);
      }
      if (shape === 2) return clip(value * (1 + drive * 1.2));
      if (shape === 3) {
        let v = previewClamp(value * (1 + drive * 1.1), -32, 32);
        while (v > 1 || v < -1) v = v > 1 ? 2 - v : -2 - v;
        return v;
      }
      const g = 1 + drive * 0.85;
      return Math.tanh(value * g) / Math.tanh(g);
    };
    const offset2 = bias * 0.75, center = transfer(offset2), normal = Math.max(
      1e-6,
      Math.abs(transfer(1 + offset2) - center),
      Math.abs(transfer(-1 + offset2) - center)
    );
    return clip((transfer(x + offset2) - center) / normal);
  }
  function oscillatorPreviewCurves(controls) {
    const type = controls.waveform ?? 1, width = controls.pulseWidth ?? 0.5, add = controls.renderMode === 1;
    const recipe = oscillatorPreviewRecipe(type, width).slice(
      0,
      Math.max(1, Math.round(controls.additivePartials ?? 8))
    );
    const tilt = controls.additiveTilt ?? 0, drift = controls.additiveDrift ?? 0;
    const partials = recipe.map((p) => ({
      ratio: Math.max(
        0.1,
        p.ratio * (1 + Math.sin(p.ratio * 2.173 + type * 0.53) * drift * 0.035 * (1 + p.ratio * 0.05))
      ),
      phase: p.phase + Math.sin(p.ratio * 1.618 + type * 0.37) * drift * 0.85,
      amp: p.amplitude * Math.max(0.12, p.ratio ** (tilt * 0.85))
    }));
    const sum = partials.reduce((s, p) => s + p.amp, 0), trim = [1, 0.96, 0.98, 1.06, 0.94, 0.78, 1, 0.84][type];
    const shape = (x) => oscillatorPreviewDrive(
      x,
      controls.drive ?? 0,
      controls.driveShape ?? 0,
      controls.driveBias ?? 0
    );
    const count = add ? 96 : 200, wave = Array.from({ length: count + 1 }, (_, i2) => {
      const x = i2 / count;
      const sample = add ? sum > 1e-6 ? partials.reduce(
        (s, p) => s + Math.sin(2 * Math.PI * x * p.ratio + p.phase) * p.amp,
        0
      ) / sum * trim : 0 : oscillatorPreviewWave(type, x, width);
      return [x, 0.5 - shape(sample) * 0.425];
    });
    const drive = Array.from({ length: 129 }, (_, i2) => [i2 / 128, 0.5 - shape(i2 / 64 - 1) * 0.5]);
    return {
      wave,
      drive,
      color: ["#7dd3fc", "#38bdf8", "#22d3ee", "#2dd4bf", "#a78bfa", "#94a3b8", "#f472b6", "#fbbf24"][type],
      label: ["SINE", "SAW", "SQUARE", "TRIANGLE", "BLEND", "NOISE", "PULSE", "SUPERSAW"][type] + (add ? " ADD" : "") + " MODE"
    };
  }

  // packages/manifold/creative.js
  var creative_exports = {};
  __export(creative_exports, {
    adsr: () => adsr,
    allpass: () => allpass,
    attenuverterBias: () => attenuverterBias,
    audio: () => audio,
    audioFm: () => audioFm,
    audioSwitch: () => audioSwitch,
    audioSync: () => audioSync,
    bitCrusher: () => bitCrusher,
    chorus: () => chorus,
    clock: () => clock,
    comb: () => comb,
    compressor: () => compressor,
    constant: () => constant,
    controlInput: () => controlInput,
    controlValue: () => controlValue,
    createDevice: () => createDevice,
    createEffect: () => createEffect,
    createInstrument: () => createInstrument,
    crossfader: () => crossfader,
    cvCompare: () => cvCompare,
    cvConvert: () => cvConvert,
    cvCurve: () => cvCurve,
    cvFeedback: () => cvFeedback,
    cvMath: () => cvMath,
    cvMix: () => cvMix,
    cvRange: () => cvRange,
    cvSelect: () => cvSelect,
    distortion: () => distortion,
    edgeDetector: () => edgeDetector,
    effectSlotLegacy: () => effectSlotLegacy,
    envelopeControl: () => envelopeControl,
    envelopeFollower: () => envelopeFollower,
    eq8: () => eq8,
    extendedOscillator: () => extendedOscillator,
    fftSpectrum: () => fftSpectrum,
    fixedGain: () => fixedGain,
    formantFilter: () => formantFilter,
    forwardCommitScheduler: () => forwardCommitScheduler,
    frequencyShift: () => frequencyShift,
    gain: () => gain,
    granulator: () => granulator,
    imageFrames: () => imageFrames,
    imageLayer: () => imageLayer,
    inputRaw: () => inputRaw,
    inputSidechain: () => inputSidechain,
    keytrack: () => keytrack,
    legacyFilter: () => legacyFilter,
    lfo: () => lfo,
    limiter: () => limiter,
    linearBlend: () => linearBlend,
    linkClock: () => linkClock,
    loopCapture: () => loopCapture,
    loopLayer: () => loopLayer,
    lowPassFilter: () => lowPassFilter,
    mainVoiceBank: () => mainVoiceBank,
    midSide: () => midSide,
    midi: () => midi,
    midiArpeggiator: () => midiArpeggiator,
    midiBend: () => midiBend,
    midiCc: () => midiCc,
    midiInput: () => midiInput,
    midiNoteFilter: () => midiNoteFilter,
    midiScaleQuantizer: () => midiScaleQuantizer,
    midiTranspose: () => midiTranspose,
    midiVelocityMapper: () => midiVelocityMapper,
    mixer: () => mixer,
    mixer9: () => mixer9,
    modulatedGain: () => modulatedGain,
    modulatedSvf: () => modulatedSvf,
    multitapDelay: () => multitapDelay,
    musicalQuantizer: () => musicalQuantizer,
    noise: () => noise,
    oscillator: () => oscillator,
    output: () => output,
    partialDrive: () => partialDrive,
    partialMorph: () => partialMorph,
    partialSet: () => partialSet,
    partialShape: () => partialShape,
    phaseVocoder: () => phaseVocoder,
    phaser: () => phaser,
    phraseGain: () => phraseGain,
    pitchMotion: () => pitchMotion,
    pitchShifter: () => pitchShifter,
    playbackGate: () => playbackGate,
    pulseOscillator: () => pulseOscillator,
    ramp: () => ramp,
    recordModePolicy: () => recordModePolicy,
    recordState: () => recordState,
    resonator: () => resonator,
    retrospectiveCapture: () => retrospectiveCapture,
    reverb: () => reverb,
    reverseDelay: () => reverseDelay,
    ringModulator: () => ringModulator,
    sampleHold: () => sampleHold,
    sampleInstrument: () => sampleInstrument,
    sampleRegion: () => sampleRegion,
    sawOscillator: () => sawOscillator,
    selectImageFrame: () => selectImageFrame,
    shimmer: () => shimmer,
    signalAnalysis: () => signalAnalysis,
    sineBank: () => sineBank,
    sineOscillator: () => sineOscillator,
    slewAudio: () => slewAudio,
    slewControl: () => slewControl,
    spectrumAnalyzer: () => spectrumAnalyzer,
    stereoDelay: () => stereoDelay,
    stereoWidener: () => stereoWidener,
    stutter: () => stutter,
    sum2: () => sum2,
    svf: () => svf,
    tempoInference: () => tempoInference,
    temporalResynth: () => temporalResynth,
    threeBandEq: () => threeBandEq,
    transformImage: () => transformImage,
    transientShaper: () => transientShaper,
    transportState: () => transportState,
    voiceAllocator: () => voiceAllocator,
    voiceSynth: () => voiceSynth,
    waveShaper: () => waveShaper
  });

  // packages/manifold/visual-primitives.js
  var freeze = (value) => {
    for (const child of Object.values(value)) if (child && typeof child === "object") freeze(child);
    return Object.freeze(value);
  };
  var equivalent = (left, right) => {
    if (left === right) return true;
    if (!left || !right || typeof left !== "object" || typeof right !== "object" || Array.isArray(left) !== Array.isArray(right))
      return false;
    const keys = Object.keys(left);
    return keys.length === Object.keys(right).length && keys.every((key) => Object.hasOwn(right, key) && equivalent(left[key], right[key]));
  };
  var port = (name3, type, unit) => ({ name: name3, type, ...unit ? { unit } : {} });
  var parameter = (name3, label2, min, max, value) => ({ name: name3, label: label2, min, max, default: value });
  var definition = (name3, label2, description, inputs, outputs, parameters2) => ({
    id: `manifold-${name3}`,
    version: 1,
    label: label2,
    description,
    category: "Colour & layers",
    keywords: ["image", "animation", "asset"],
    implementation: { kind: "visual-primitive", name: name3 },
    inputs,
    outputs,
    parameters: parameters2
  });
  function imageFrames({
    id = "manifold-image-frames",
    label: label2 = "Image frames",
    frames = []
  } = {}) {
    return {
      ...definition(
        "image-frames",
        label2,
        "Provides an ordered set of project images. Connect it to Select image frame to choose the visible pose.",
        [],
        [port("frames", "image-sequence")],
        []
      ),
      id,
      implementation: { kind: "visual-primitive", name: "image-frames", frames: [...frames] }
    };
  }
  var selectImageFrame = definition(
    "select-image-frame",
    "Select image frame",
    "Chooses one image from a sequence. Frame 0 is the first image; a connected value overrides the Frame control.",
    [port("frames", "image-sequence"), port("frame", "scalar")],
    [port("image", "image2d")],
    [parameter("frame", "Frame", 0, 255, 0)]
  );
  var transformImage = definition(
    "transform-image",
    "Transform image",
    "Moves, rotates, scales and fades an image. Connected values override the matching controls. Position is measured in image widths.",
    [
      port("image", "image2d"),
      port("rotation", "scalar", "\xB0"),
      port("scale", "scalar"),
      port("opacity", "scalar")
    ],
    [port("image", "image2d")],
    [
      parameter("x", "Horizontal position", -2, 2, 0),
      parameter("y", "Vertical position", -2, 2, 0),
      parameter("rotation", "Rotation \xB7 degrees", -180, 180, 0),
      parameter("scale", "Scale", 0, 4, 1),
      parameter("opacity", "Opacity", 0, 1, 1)
    ]
  );
  var imageLayer = definition(
    "image-layer",
    "Image layer",
    "Draws a connected image in the Presenter, preserving its aspect ratio and transparency. Its output carries the same image for reuse and inspection.",
    [port("image", "image2d")],
    [port("image", "image2d")],
    []
  );
  var visualPrimitives = freeze([
    imageFrames(),
    selectImageFrame,
    transformImage,
    imageLayer
  ]);
  var isImageType = (type) => type === "image2d" || type === "image-sequence";
  var isVisualSurface = (definition2) => definition2.implementation.kind === "web-surface" || definition2.implementation.kind === "visual-primitive" && definition2.implementation.name === "image-layer";
  function validateVisualPrimitive(value, files) {
    const canonical = visualPrimitives.find(
      (item) => item.implementation.name === value.implementation.name
    );
    if (!canonical) throw new Error("Unknown Manifold visual primitive");
    for (const key of ["inputs", "outputs", "parameters"])
      if (!equivalent(value[key], canonical[key]))
        throw new Error(`${canonical.label}: ${key} must match the library definition`);
    const frames = value.implementation.frames;
    if (canonical.implementation.name !== "image-frames") {
      if (frames !== void 0) throw new Error("Only Image frames declares asset paths");
      return;
    }
    if (!Array.isArray(frames))
      throw new Error("Expected image frames");
    for (const path of frames) {
      projectFilePath(path);
      if (!files.some((file) => file.path === path && file.mediaType.startsWith("image/")))
        throw new Error(`Missing project image: ${path}`);
    }
  }

  // packages/manifold/creative-graph.js
  var creative_graph_exports = {};
  __export(creative_graph_exports, {
    GraphContractError: () => GraphContractError,
    GraphWorkspace: () => GraphWorkspace,
    LiveGraphSession: () => LiveGraphSession,
    MAX_PARTIALS: () => MAX_PARTIALS,
    MAX_TEMPORAL_FRAMES: () => MAX_TEMPORAL_FRAMES,
    NodeHandle: () => NodeHandle,
    PARTIAL_TARGET_TYPES: () => PARTIAL_TARGET_TYPES,
    ParameterRef: () => ParameterRef,
    createGraphWorkspace: () => createGraphWorkspace,
    createLiveGraphSession: () => createLiveGraphSession,
    decodeSampleAsset: () => decodeSampleAsset,
    encodeSampleAsset: () => encodeSampleAsset,
    getPrimitive: () => getPrimitive,
    listPrimitives: () => listPrimitives,
    lowerDevice: () => lowerDevice,
    parameterValue: () => parameterValue,
    validateHostAssignments: () => validateHostAssignments,
    validateHostBindings: () => validateHostBindings,
    validateIoLayout: () => validateIoLayout,
    validateNamedInstances: () => validateNamedInstances,
    validateParameterEndpoints: () => validateParameterEndpoints,
    validatePartialTarget: () => validatePartialTarget,
    validateProjectControls: () => validateProjectControls
  });

  // packages/manifold/device-presentation.js
  function devicePresentation(editor, project, catalog) {
    const base = audioGraphPresentation(void 0, project, catalog, editor.layout);
    const nodes = base.audioNodes;
    const processors = [...nodes];
    const contexts = editor.deviceHierarchy;
    const used = new Set(nodes.map((n) => n.id));
    const add = (node2) => {
      if (used.has(node2.id)) throw new Error("Device canvas identity collision");
      used.add(node2.id);
      nodes.push(node2);
    };
    const link = (path, definition2) => [
      {
        role: "declaration",
        label: "Device source",
        path: "/project.mjs",
        declarationPath: `/device/${definition2}/processors/${path.split("/").at(-1)}`
      }
    ];
    const rootPath = contexts.find((c) => c.root)?.path;
    for (const node2 of nodes) {
      const segments = node2.instance?.startsWith(`${rootPath}/inputs/`) ? node2.instance.slice(rootPath.length + "/inputs/".length).split("/") : [];
      if (segments.length < 2) continue;
      const lanes = [];
      for (let i2 = 0; i2 < segments.length; )
        if (segments[i2] === "silent") {
          lanes.push("silent");
          i2 += 1;
        } else {
          lanes.push(`${segments[i2]} ${Number(segments[i2 + 1]) + 1}`);
          i2 += 2;
        }
      node2.label = `Input \xB7 ${lanes.join(", ")}`;
    }
    for (const context of contexts) {
      const scope = context.root ? "" : context.path;
      for (const child of context.nodes) {
        const leaf = nodes.find((n) => n.id === child.id);
        if (leaf) {
          leaf.scope = scope;
          leaf.ownerDefinition = context.root ? "" : context.definition;
          leaf.label = child.key;
          leaf.sourceLinks = link(child.path, context.definition);
        }
      }
      if (context.root) continue;
      const placement = editor.layout.find((p) => p.path === context.path);
      add({
        id: graphCanvasId(context.path),
        type: context.definition,
        label: context.label,
        instance: context.path,
        scope: context.scope,
        domain: "audio",
        implementationKind: "composition",
        ownerDefinition: context.scope ? contexts.find((c) => c.path === context.scope)?.definition ?? "" : "",
        inputs: context.inputs,
        outputs: context.outputs,
        parameters: processors.filter((n) => n.instance.startsWith(context.path + "/processors/")).flatMap((n) => n.parameters),
        sourceLinks: link(
          context.path,
          contexts.find((c) => c.nodes.some((n) => n.path === context.path)).definition
        ),
        position: placement ? [placement.x, placement.y] : null,
        positionSpace: placement?.space ?? ""
      });
      for (const direction of ["inputs", "outputs"])
        add({
          id: graphCanvasId(context.path + "/@" + direction),
          type: "audio-interface",
          label: direction === "inputs" ? "Device inputs" : "Device outputs",
          instance: context.path + "/@" + direction,
          scope: context.path,
          domain: "audio",
          implementationKind: direction === "inputs" ? "interface-input" : "interface-output",
          inputs: direction === "outputs" ? context.outputs : [],
          outputs: direction === "inputs" ? context.inputs : [],
          parameters: [],
          sourceLinks: link(context.path, context.definition)
        });
    }
    const edges = [];
    for (const context of contexts) {
      const endpoint = (value) => {
        if (value.boundary) {
          if (context.root) {
            const node3 = nodes.find(
              (n) => n.instance === (value.boundary === "inputs" ? `${context.path}/inputs/${value.name}` : `/@outputs/${value.name}`)
            );
            return { id: node3.id, index: 0 };
          }
          return {
            id: graphCanvasId(context.path + "/@" + value.boundary),
            index: context[value.boundary].findIndex((p) => p.name === value.name)
          };
        }
        const child = context.nodes.find((n) => n.key === value.key), node2 = nodes.find((n) => n.id === child.id);
        return { id: child.id, index: node2[value.direction].findIndex((p) => p.name === value.name) };
      };
      for (const edge of context.edges) {
        const from = endpoint(edge.from), to = endpoint(edge.to);
        edges.push({ from: from.id, outputPort: from.index, to: to.id, inputPort: to.index });
      }
    }
    const outputIds = new Set(nodes.filter((n) => n.instance?.startsWith("/@outputs/")).map((n) => n.id));
    const same = (a2, b) => a2.from === b.from && a2.outputPort === b.outputPort && a2.to === b.to && a2.inputPort === b.inputPort;
    for (const edge of base.audioEdges)
      if (outputIds.has(edge.to) && !edges.some((existing) => same(existing, edge))) edges.push(edge);
    return {
      audioNodes: nodes,
      audioEdges: edges,
      audioPalette: [
        ...new Map(
          contexts.filter((c) => !c.root).map((c) => [
            c.definition,
            {
              type: c.definition,
              label: c.label,
              kind: "audio-graph",
              origin: "project",
              inputs: c.inputs.length,
              outputs: c.outputs.length,
              parameters: 0,
              input_ports: c.inputs,
              output_ports: c.outputs
            }
          ])
        ).values()
      ]
    };
  }

  // packages/manifold/project-source.js
  function evaluateSource(source14, modules, legacyBindings, fail7) {
    const tree2 = parse3(source14, {
      ecmaVersion: 2022,
      sourceType: "module",
      allowReturnOutsideFunction: true
    });
    const isModule = tree2.body.some((node2) => node2.type.startsWith("Import") || node2.type.startsWith("Export"));
    if (!isModule) return new Function("manifold", `"use strict";
${source14}
`)(legacyBindings);
    parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
    const unsupported = (node2) => {
      if (node2.type === "ImportExpression" || node2.type === "MetaProperty") {
        fail7("unsupported-import", "Live modules currently support static built-in imports; dynamic imports and import.meta need a module host");
      }
      for (const value of Object.values(node2)) {
        if (Array.isArray(value)) value.forEach((child) => {
          if (child?.type) unsupported(child);
        });
        else if (value?.type) unsupported(value);
      }
    };
    unsupported(tree2);
    let entry = "__manifoldProjectDefault";
    while (source14.includes(entry)) entry += "_";
    let resolver = "__manifoldResolveImport";
    while (source14.includes(resolver)) resolver += "_";
    const replacements = [];
    let hasDefault = false;
    for (const node2 of tree2.body) {
      if (node2.type === "ImportDeclaration") {
        const name3 = node2.source.value;
        if (!Object.hasOwn(modules, name3)) fail7("unsupported-import", `Live module ${name3} is unavailable; supported: ${Object.keys(modules).join(", ")}`);
        const bindings = modules[name3];
        const lines = node2.specifiers.map((specifier) => {
          if (specifier.type === "ImportNamespaceSpecifier") return `const ${specifier.local.name} = ${resolver}(${JSON.stringify(name3)});`;
          const imported = specifier.type === "ImportDefaultSpecifier" ? "default" : specifier.imported.name ?? specifier.imported.value;
          if (!Object.hasOwn(bindings, imported)) fail7("unknown-import", `${name3} does not export ${imported}`);
          return `const ${specifier.local.name} = ${resolver}(${JSON.stringify(name3)})[${JSON.stringify(imported)}];`;
        });
        replacements.push({ start: node2.start, end: node2.end, text: lines.join("\n") });
      } else if (node2.type === "ExportDefaultDeclaration") {
        hasDefault = true;
        const declaration = node2.declaration;
        if (declaration.type === "FunctionDeclaration" && declaration.id) {
          replacements.push({ start: node2.start, end: declaration.start, text: "" });
          replacements.push({ start: node2.end, end: node2.end, text: `
const ${entry} = ${declaration.id.name};` });
        } else {
          replacements.push({ start: node2.start, end: declaration.start, text: `const ${entry} = ` });
          replacements.push({ start: node2.end, end: node2.end, text: ";" });
        }
      } else if (node2.type === "ExportNamedDeclaration" && node2.declaration) {
        replacements.push({ start: node2.start, end: node2.declaration.start, text: "" });
      } else if (node2.type.startsWith("Export")) {
        fail7("unsupported-export", "Live modules use a default project factory and optional exported declarations; re-exports are not yet supported");
      }
    }
    if (!hasDefault) fail7("missing-project-export", "Export a default synchronous project factory");
    let body = source14;
    for (const replacement of replacements.sort((a2, b) => b.start - a2.start)) {
      body = body.slice(0, replacement.start) + replacement.text + body.slice(replacement.end);
    }
    const result = new Function(resolver, `"use strict";
${body}
return typeof ${entry} === 'function' ? ${entry}() : ${entry};`)((name3) => modules[name3]);
    if (result?.then) fail7("async-project", "Project factories must return synchronously; prepare resources through host services");
    return result;
  }

  // packages/manifold/midi-control.js
  function decodeMidiControl(data2, owner = "midi") {
    const status = data2[0], a2 = data2[1] ?? 0, b = data2[2] ?? 0;
    if (!Number.isInteger(status) || status < 128 || status >= 240) return null;
    const channel = status & 15, type = status & 240;
    if ([128, 144, 176, 224].includes(type) && (data2[1] === void 0 || data2[2] === void 0)) return null;
    if (!Number.isInteger(a2) || a2 < 0 || a2 > 127 || !Number.isInteger(b) || b < 0 || b > 127) return null;
    if (type === 144 && b > 0) return { type: "note-on", note: a2, velocity: b, channel, owner };
    if (type === 128 || type === 144) return { type: "note-off", note: a2, channel, owner };
    if (type === 224) return { type: "pitch-bend", value: a2 | b << 7, channel, owner };
    if (type === 176 && a2 === 64) return { type: "sustain", down: b >= 64, channel, owner };
    if (type === 176 && a2 === 120) return { type: "panic", channel, owner };
    if (type === 176 && a2 === 123) return { type: "all-notes-off", channel, owner };
    if (type === 176) return { type: "control-change", controller: a2, value: b, channel, owner };
    return null;
  }

  // packages/manifold/midi-event.js
  function encodeMidiEvent(nodeId, event) {
    const kind = { noteOn: 0, noteOff: 1, allNotesOff: 2, pitchBend: 3, controlChange: 4, control: 5 }[event?.type];
    if (!Number.isInteger(nodeId) || nodeId < 1 || kind === void 0)
      throw new Error("Use a declared MIDI input and a named MIDI event");
    let { channel = 0, note = 0, velocity = event.type === "noteOn" ? 100 : 0, offset: offset2 = 0 } = event;
    let value = 0;
    if (event.type === "control") {
      const { index = 0 } = event;
      if (!Number.isInteger(index) || index < 0 || index > 127 || !Number.isFinite(event.value))
        throw new Error("Control events use a lane index 0\u2013127 and a finite value");
      note = index;
      value = Math.fround(event.value);
    }
    if (event.type === "pitchBend") {
      if (!Number.isInteger(event.value) || event.value < 0 || event.value > 16383)
        throw new Error("Pitch bend uses a 14-bit value from 0 to 16383; 8192 is the centre");
      note = event.value & 127;
      velocity = event.value >> 7;
    }
    if (event.type === "controlChange") {
      if (!Number.isInteger(event.controller) || event.controller < 0 || event.controller > 127 || !Number.isInteger(event.value) || event.value < 0 || event.value > 127)
        throw new Error("Control change uses a controller number and a value from 0 to 127");
      note = event.controller;
      velocity = event.value;
    }
    if (!Number.isInteger(channel) || channel < 0 || channel > 15 || !Number.isInteger(note) || note < 0 || note > 127 || !Number.isInteger(velocity) || velocity < 0 || velocity > 127 || !Number.isInteger(offset2) || offset2 < 0 || offset2 > 4096)
      throw new Error("MIDI needs channel 0\u201315, note and velocity 0\u2013127, and frame offset 0\u20134096");
    return { nodeId, kind, channel, note, velocity, offset: offset2, value };
  }

  // packages/manifold/device-midi.js
  var _notes, _pedals;
  var DeviceMidiInput = class {
    constructor() {
      __privateAdd(this, _notes, /* @__PURE__ */ new Map());
      __privateAdd(this, _pedals, /* @__PURE__ */ new Set());
      /** Performance events received, for hosts that show activity as it happens. */
      __publicField(this, "events", 0);
    }
    /** Notes sounding now (held or sustained), by owner: keyboard, device or agent. */
    held() {
      return [...__privateGet(this, _notes).values()].map(({ owner, channel, note }) => ({ owner, channel, note }));
    }
    async send(host, nodeId, event) {
      if (!event || typeof event !== "object") throw new Error("Expected a MIDI event");
      this.events++;
      const { owner = "studio", channel = 0, offset: offset2 = 0 } = event;
      if (typeof owner !== "string" || !owner || owner.length > 128 || owner.includes("\0"))
        throw new Error("Give the performance input a short owner name");
      encodeMidiEvent(nodeId, { type: "noteOff", channel, offset: offset2 });
      const pedal = `${owner}\0${channel}`;
      const key = `${pedal}\0${event.note}`;
      const send = async (value) => {
        if (!host?.ready || !host.sendEvent) throw new Error("Start audio before playing MIDI");
        if (await host.sendEvent(encodeMidiEvent(nodeId, value)) === false)
          throw new Error("Audio host rejected the MIDI event");
      };
      const release = async (key2, note) => {
        const other = [...__privateGet(this, _notes)].some(
          ([id, n]) => id !== key2 && n.channel === note.channel && n.note === note.note
        );
        if (!other && host?.ready)
          await send({ type: "noteOff", note: note.note, channel: note.channel, offset: offset2 });
        __privateGet(this, _notes).delete(key2);
      };
      if (event.type === "note-on" && event.velocity !== 0) {
        if (!__privateGet(this, _notes).has(key) && __privateGet(this, _notes).size >= 512)
          throw new Error("Release held notes before adding another performance owner");
        await send({ ...event, type: "noteOn" });
        __privateGet(this, _notes).set(key, { owner, channel, note: event.note, held: true });
      } else if (event.type === "note-off" || event.type === "note-on") {
        encodeMidiEvent(nodeId, { ...event, type: "noteOff" });
        const note = __privateGet(this, _notes).get(key);
        if (!note) return;
        if (__privateGet(this, _pedals).has(pedal)) note.held = false;
        else await release(key, note);
      } else if (event.type === "sustain") {
        if (typeof event.down !== "boolean") throw new Error("Sustain needs a boolean down value");
        if (event.down) {
          if (__privateGet(this, _pedals).size >= 512 && !__privateGet(this, _pedals).has(pedal))
            throw new Error("Too many sustain owners");
          __privateGet(this, _pedals).add(pedal);
        } else {
          for (const [key2, note] of __privateGet(this, _notes))
            if (note.owner === owner && note.channel === channel && !note.held)
              await release(key2, note);
          __privateGet(this, _pedals).delete(pedal);
        }
      } else if (event.type === "panic" || event.type === "all-notes-off") {
        const matches = (note) => (event.owner === void 0 || note.owner === owner) && (event.channel === void 0 || note.channel === channel);
        for (const [key2, note] of __privateGet(this, _notes)) if (matches(note)) await release(key2, note);
        for (const pedal2 of __privateGet(this, _pedals)) {
          const [heldOwner, heldChannel] = pedal2.split("\0");
          if (matches({ owner: heldOwner, channel: Number(heldChannel) })) __privateGet(this, _pedals).delete(pedal2);
        }
      } else if (event.type === "pitch-bend") {
        await send({ ...event, type: "pitchBend" });
      } else if (event.type === "control-change") {
        await send({ ...event, type: "controlChange" });
      } else throw new Error("Device MIDI supports notes, sustain, pitch bend, control change and panic");
    }
  };
  _notes = new WeakMap();
  _pedals = new WeakMap();

  // packages/manifold/studio-graph.js
  var parsedSources = /* @__PURE__ */ new Map();
  function studioTree(source14) {
    if (parsedSources.has(source14)) return parsedSources.get(source14);
    const tree2 = parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
    if (parsedSources.size >= 2) parsedSources.delete(parsedSources.keys().next().value);
    parsedSources.set(source14, tree2);
    return tree2;
  }
  function validateStudioModule(definition2) {
    if (!definition2 || typeof definition2 !== "object" || Array.isArray(definition2) || !/^[a-z][a-z0-9-]{0,63}$/.test(definition2.id ?? "") || typeof definition2.label !== "string" || !definition2.label.trim() || !Number.isInteger(definition2.version) || definition2.version < 1 || !Array.isArray(definition2.nodes) || definition2.nodes.length < 1 || !Array.isArray(definition2.connections) || !Array.isArray(definition2.inputs) || !Array.isArray(definition2.outputs) || !Array.isArray(definition2.parameters ?? []))
      throw new Error("Module needs an ID, label, version, 1\u201332 primitive nodes and declared ports");
    const keys = /* @__PURE__ */ new Set();
    for (const node2 of definition2.nodes) {
      if (!/^[a-z][a-z0-9-]{0,31}$/.test(node2.key ?? "") || keys.has(node2.key) || typeof node2.type !== "string") throw new Error("Module primitive keys must be unique names");
      keys.add(node2.key);
    }
    for (const edge of definition2.connections) if (!keys.has(edge.from) || !keys.has(edge.to) || typeof edge.output !== "string" || typeof edge.input !== "string")
      throw new Error("Module cable must reference named primitive ports");
    for (const [ports, direction] of [[definition2.inputs, "input"], [definition2.outputs, "output"]]) {
      const names = /* @__PURE__ */ new Set();
      for (const port2 of ports) {
        if (!/^[a-z][a-zA-Z0-9]{0,31}$/.test(port2.name ?? "") || names.has(port2.name) || !keys.has(port2.node) || typeof port2.port !== "string")
          throw new Error(`Module ${direction} ports need unique names and primitive targets`);
        names.add(port2.name);
      }
    }
    for (const parameter2 of definition2.parameters ?? []) if (!keys.has(parameter2.node) || typeof parameter2.name !== "string" || typeof parameter2.parameter !== "string" || !Number.isFinite(parameter2.min) || !Number.isFinite(parameter2.max) || !Number.isFinite(parameter2.default)) throw new Error("Module parameters need valid primitive bindings");
    return structuredClone(definition2);
  }
  function applyStudioGraph(graph, edits) {
    for (const path of edits.removed ?? []) {
      const node2 = graph.findInstance(path);
      if (!node2) throw new Error(`Unknown graph instance ${path}`);
      graph.remove(node2);
    }
    for (const { type, id, path } of edits.nodes ?? []) {
      const node2 = graph.add(type, { id });
      graph.registerInstance(path, node2);
    }
    const modules = /* @__PURE__ */ new Map();
    for (const item of edits.modules ?? []) {
      const definition2 = validateStudioModule(item.definition);
      const children = /* @__PURE__ */ new Map();
      for (const [index, node2] of definition2.nodes.entries()) {
        const handle = graph.add(node2.type, { id: item.id + index, config: node2.config ?? {} });
        graph.registerInstance(`${item.path}/${node2.key}`, handle);
        children.set(node2.key, handle);
      }
      for (const edge of definition2.connections)
        graph.connect(children.get(edge.from).output(edge.output), children.get(edge.to).input(edge.input));
      for (const parameter2 of definition2.parameters ?? []) {
        children.get(parameter2.node).parameter(parameter2.parameter).expose({
          path: `${item.path}/${parameter2.name}`,
          label: parameter2.label ?? parameter2.name,
          min: parameter2.min,
          max: parameter2.max,
          default: parameter2.default,
          ...parameter2.choices ? { choices: parameter2.choices } : {}
        });
      }
      modules.set(item.path, { definition: definition2, children });
    }
    const audioGraphs = applyAudioGraphs(graph, edits.audioGraphs);
    const reference2 = (path, direction, port2) => {
      if (audioGraphs.has(path)) return audioGraphs.get(path)[direction === "inputs" ? "input" : "output"](port2);
      const module = modules.get(path);
      if (module) {
        const binding = module.definition[direction].find((item) => item.name === port2);
        if (!binding) throw new Error(`Unknown module port ${path}:${port2}`);
        return module.children.get(binding.node)[direction === "inputs" ? "input" : "output"](binding.port);
      }
      const instance = path === "@input" ? graph.input : path === "@output" ? graph.output : graph.findInstance(path);
      if (!instance) throw new Error(`Unknown graph instance ${path}`);
      return instance[direction === "inputs" ? "input" : "output"](port2);
    };
    for (const edge of edits.connections ?? []) {
      const input = reference2(edge.to, "inputs", edge.input);
      if (!input) continue;
      graph.disconnect(input);
      if (edge.from !== null) {
        const output2 = reference2(edge.from, "outputs", edge.output);
        if (output2) graph.connect(output2, input);
      }
    }
    return graph;
  }
  function literal2(node2) {
    if (node2.type === "Literal") return node2.value;
    if (node2.type === "UnaryExpression" && (node2.operator === "-" || node2.operator === "+") && node2.argument.type === "Literal" && typeof node2.argument.value === "number")
      return node2.operator === "-" ? -node2.argument.value : node2.argument.value;
    if (node2.type === "ArrayExpression") return node2.elements.map(literal2);
    if (node2.type === "ObjectExpression") return Object.fromEntries(node2.properties.map((property2) => {
      if (property2.type !== "Property" || property2.computed || property2.method || property2.kind !== "init")
        throw new Error("Visual graph edits require a literal studioGraph declaration");
      return [property2.key.name ?? property2.key.value, literal2(property2.value)];
    }));
    throw new Error("Visual graph edits require a literal studioGraph declaration");
  }
  function readStudioGraph(source14) {
    const tree2 = studioTree(source14);
    const declaration = tree2.body.flatMap((node2) => node2.declarations ?? []).find((node2) => node2.id.name === "studioGraph");
    if (!declaration?.init) throw new Error("Add a literal studioGraph declaration and call applyStudioGraph(graph, studioGraph) before returning your project");
    let applied = false;
    const walk2 = (node2) => {
      if (!node2 || typeof node2 !== "object") return;
      if (node2.type === "CallExpression" && node2.callee?.name === "applyStudioGraph" && node2.arguments?.[1]?.name === "studioGraph") applied = true;
      for (const value2 of Object.values(node2)) {
        if (Array.isArray(value2)) value2.forEach(walk2);
        else if (value2 && typeof value2 === "object") walk2(value2);
      }
    };
    walk2(tree2);
    if (!applied) throw new Error("Call applyStudioGraph(graph, studioGraph) in the project factory before returning the graph");
    const value = literal2(declaration.init);
    if (!value || Array.isArray(value) || typeof value !== "object") throw new Error("studioGraph must be an object");
    for (const key of ["nodes", "connections", "removed", "layout"]) {
      if (!Array.isArray(value[key])) throw new Error(`studioGraph.${key} must be an array`);
    }
    return { declaration, value };
  }
  function studioGraphMetadataOnly(source14) {
    const tree2 = studioTree(source14);
    let safe = true;
    const walk2 = (node2, parent) => {
      if (!node2 || typeof node2 !== "object") return;
      if (node2.type === "Identifier" && node2.name === "studioGraph") {
        const declaration = parent?.type === "VariableDeclarator" && parent.id === node2;
        const graphApplication = parent?.type === "CallExpression" && parent.callee?.name === "applyStudioGraph" && parent.arguments?.[1] === node2;
        const editorSnapshot = parent?.type === "Property" && parent.value === node2 && !parent.computed && (parent.key?.name ?? parent.key?.value) === "editorGraph";
        if (!declaration && !graphApplication && !editorSnapshot) safe = false;
      }
      for (const value of Object.values(node2)) {
        if (Array.isArray(value)) value.forEach((child) => walk2(child, node2));
        else if (value && typeof value === "object") walk2(value, node2);
      }
    };
    walk2(tree2, null);
    return safe;
  }
  function planStudioGraphEdit(source14, command, project) {
    const { declaration, value } = readStudioGraph(source14);
    const next = structuredClone(value);
    next.modules ?? (next.modules = []);
    next.groups ?? (next.groups = []);
    if (editAudioGraphs(next, command, project)) {
      return source14.slice(0, declaration.init.start) + JSON.stringify(next, null, 2) + source14.slice(declaration.init.end);
    }
    const pathOf = (id) => id === 1 ? "@input" : id === 3 ? "@output" : project.instances?.find((item) => item.nodeId === id)?.path;
    const placement = () => {
      if (command.x === void 0 !== (command.y === void 0)) throw new Error("Provide both graph position coordinates");
      if (command.x === void 0) return null;
      const values = [command.x, command.y];
      const world = command.space === "world";
      if (command.space && !world) throw new Error("Unknown graph position space");
      if (!values.every((value2) => typeof value2 === "number" && Number.isFinite(value2) && (world ? Math.abs(value2) <= 1e6 : value2 >= 0 && value2 <= 1)))
        throw new Error(world ? "Graph position exceeds the supported world range" : "Graph position must be within the canvas");
      return { x: command.x, y: command.y, ...world ? { space: "world" } : {} };
    };
    if (command.operation === "graph.add") {
      const id = command.id ?? project.signal.nodes.reduce((last, node2) => Math.max(last, node2.id), 3) + 1;
      const path = command.path ?? `/studio/${command.type}/${id}`;
      if (!Number.isInteger(id) || id < 4 || id > 4294967295) throw new Error("Use an available graph node ID in the unsigned 32-bit node ID format");
      if (project.signal.nodes.some((node2) => node2.id === id) || project.instances?.some((item) => item.path === path)) throw new Error("Graph node ID or path already exists");
      next.nodes.push({ type: command.type, id, path });
      const point = placement();
      if (point) next.layout.push({ path, ...point });
    } else if (command.operation === "graph.addModule") {
      const definition2 = validateStudioModule(command.definition);
      const id = command.id ?? project.signal.nodes.reduce((last, node2) => Math.max(last, node2.id), 3) + 1;
      const path = command.path ?? `/studio/${definition2.id}/${id}`;
      if (!Number.isInteger(id) || id < 4 || id + definition2.nodes.length - 1 > 4294967295 || project.signal.nodes.some((node2) => node2.id >= id && node2.id < id + definition2.nodes.length) || project.instances?.some((item) => item.path === path)) throw new Error("Module needs unused graph IDs and a unique path");
      next.modules.push({ id, path, definition: definition2 });
      const point = placement();
      if (point) for (const [index, node2] of definition2.nodes.entries())
        next.layout.push({
          path: `${path}/${node2.key}`,
          x: point.x + (point.space === "world" ? index * 220 : 0),
          y: point.y,
          ...point.space ? { space: point.space } : {}
        });
    } else if (command.operation === "graph.remove") {
      const id = command.id;
      const module = next.modules.find((item) => id >= item.id && id < item.id + item.definition.nodes.length);
      if (module) {
        next.modules = next.modules.filter((item) => item !== module);
        next.connections = next.connections.filter((edge) => edge.from !== module.path && edge.to !== module.path);
        next.layout = next.layout.filter((item) => item.path !== module.path && !item.path.startsWith(`${module.path}/`));
        next.groups = next.groups.map((group) => ({ ...group, paths: group.paths.filter((path2) => !path2.startsWith(`${module.path}/`)) })).filter((group) => group.paths.length > 1);
        return source14.slice(0, declaration.init.start) + JSON.stringify(next, null, 2) + source14.slice(declaration.init.end);
      }
      const path = pathOf(id);
      if (!path || id === 1 || id === 3) throw new Error("Select a removable named graph node");
      const added = next.nodes.some((node2) => node2.path === path);
      next.nodes = next.nodes.filter((node2) => node2.path !== path);
      next.connections = next.connections.filter((edge) => edge.from !== path && edge.to !== path);
      next.layout = next.layout.filter((item) => item.path !== path);
      next.groups = next.groups.map((group) => ({ ...group, paths: group.paths.filter((member3) => member3 !== path) })).filter((group) => group.paths.length > 1);
      if (!added && !next.removed.includes(path)) next.removed.push(path);
    } else if (command.operation === "graph.connect" || command.operation === "graph.disconnect") {
      const to = command.to, input = command.input;
      if (typeof to !== "string" || typeof input !== "string") throw new Error("Use named graph ports");
      next.connections = next.connections.filter((edge) => edge.to !== to || edge.input !== input);
      next.connections.push(command.operation === "graph.disconnect" ? { to, input, from: null } : { from: command.from, output: command.output, to, input });
    } else if (command.operation === "graph.position") {
      const path = command.path;
      if (!project.instances?.some((item) => item.path === path) && !next.modules.some((item) => item.path === path) && !project.signal.nodes.some((node2) => path === `/${node2.type}/${node2.id}`)) throw new Error("Unknown graph instance");
      const point = placement();
      if (!point) throw new Error("Provide both graph position coordinates");
      next.layout = [...next.layout.filter((item) => item.path !== path), { path, ...point }];
    } else if (command.operation === "graph.group") {
      const paths = command.paths;
      if (!Array.isArray(paths) || paths.length < 2 || new Set(paths).size !== paths.length || !paths.every((path) => typeof path === "string" && project.instances?.some((item) => item.path === path)))
        throw new Error("Group needs 2\u201364 distinct named graph nodes");
      const label2 = String(command.label ?? "").trim();
      if (!label2 || label2.length > 64) throw new Error("Group label must be 1\u201364 characters");
      const used = new Set(next.groups.map((group) => group.id));
      let index = 1;
      while (used.has(`group-${index}`)) index++;
      next.groups.push({ id: `group-${index}`, label: label2, paths });
    } else if (command.operation === "graph.ungroup") {
      if (typeof command.id !== "string" || !next.groups.some((group) => group.id === command.id))
        throw new Error("Unknown graph group");
      next.groups = next.groups.filter((group) => group.id !== command.id);
    } else throw new Error(`Unknown graph edit ${command.operation}`);
    return source14.slice(0, declaration.init.start) + JSON.stringify(next, null, 2) + source14.slice(declaration.init.end);
  }

  // packages/manifold/studio-source.js
  function literal3(node2) {
    if (node2.type === "Literal") return node2.value;
    if (node2.type === "UnaryExpression" && node2.operator === "-") return -literal3(node2.argument);
    if (node2.type === "ArrayExpression") return node2.elements.map(literal3);
    if (node2.type === "ObjectExpression") return Object.fromEntries(node2.properties.map((property2) => {
      if (property2.type !== "Property" || property2.computed || property2.method || property2.kind !== "init")
        throw new Error("Visual editing requires literal declarations");
      return [property2.key.name ?? property2.key.value, literal3(property2.value)];
    }));
    throw new Error("Visual editing requires literal declarations; edit this expression in source");
  }
  function readStudioParameters(source14) {
    const tree2 = parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
    const definition2 = tree2.body.flatMap((node2) => node2.declarations ?? []).find((node2) => node2.id.name === "studioParameters");
    if (!definition2?.init) throw new Error("This project needs a studioParameters declaration for visual exposure");
    return { definition: definition2, values: literal3(definition2.init) };
  }
  function exposeStudioParameter(source14, definition2) {
    const { definition: declaration, values } = readStudioParameters(source14);
    if (values.some((value) => value.path === definition2.path)) throw new Error("This parameter path already exists");
    const { instance, parameter: parameter2, path, label: label2, min, max, default: initial, choices, choiceValues } = definition2;
    const named2 = { instance, parameter: parameter2, path, label: label2, min, max, default: initial, ...choices?.length ? { choices, ...choiceValues ? { choiceValues } : {} } : {} };
    return source14.slice(0, declaration.init.start) + JSON.stringify([...values, named2], null, 2) + source14.slice(declaration.init.end);
  }
  function editStudioLayout(source14, layout, command) {
    let next;
    if (command.operation === "presentation.insert") {
      if (layout.some((item) => item.path === command.path)) throw new Error("This parameter is already placed in the face");
      next = [...layout, {
        id: command.id ?? command.path,
        path: command.path,
        x: command.x ?? 3,
        y: command.y ?? 35,
        width: command.width ?? 30,
        label: command.label ?? "",
        accent: command.accent ?? "#dfae77"
      }];
    } else {
      if (!layout.some((item) => (item.id ?? item.path) === command.id)) throw new Error("Unknown presentation component");
      const allowed = ["x", "y", "width", "label", "accent", "compact"];
      if (Object.keys(command.changes ?? {}).some((key) => !allowed.includes(key))) throw new Error("Unsupported presentation property");
      next = layout.map((item) => (item.id ?? item.path) === command.id ? { ...item, ...command.changes } : item);
    }
    return replacePresentationLayout(source14, next);
  }

  // packages/manifold/device-source.js
  var definitions = { lowPassFilter, ...primitives_exports };
  var quote = (value) => typeof value === "string" ? `'${value.replace(/\\/g, "\\\\").replace(/'/g, "\\'")}'` : JSON.stringify(value);
  function literal4(value, indent = "", multiline = false) {
    if (typeof value === "string") return quote(value);
    if (Array.isArray(value)) return `[${value.map((item) => literal4(item, indent)).join(", ")}]`;
    if (!value || typeof value !== "object") return JSON.stringify(value);
    const entries = Object.entries(value).map(
      ([key, item]) => `${/^[A-Za-z_$][\w$]*$/.test(key) ? key : quote(key)}: ${literal4(item, indent + "  ")}`
    );
    if (!entries.length) return "{}";
    const line = `{ ${entries.join(", ")} }`;
    return !multiline && line.length + indent.length <= 72 ? line : `{
${entries.map((e) => `${indent}  ${e},`).join("\n")}
${indent}}`;
  }
  var objectCode = (value) => literal4(value);
  function compactGaps(source14) {
    const literals = [];
    const visit = (node2) => {
      if (!node2 || typeof node2.type !== "string") return;
      if (node2.type === "Literal" || node2.type === "TemplateLiteral") {
        literals.push([node2.start, node2.end]);
        return;
      }
      for (const [key, value] of Object.entries(node2))
        if (!["start", "end", "loc"].includes(key))
          (Array.isArray(value) ? value : [value]).forEach(visit);
    };
    visit(parse3(source14, { ecmaVersion: 2022, sourceType: "module" }));
    const edits = [];
    for (const match of source14.matchAll(/\n[ \t]*\n(?:[ \t]*\n)+/g)) {
      const start = match.index, end = start + match[0].length;
      if (!literals.some(([a2, b]) => start < b && end > a2))
        edits.push({ start, end, text: "\n\n" });
    }
    return replace(source14, edits);
  }
  var access = (base, key) => /^[a-zA-Z_$][\w$]*$/.test(key) ? `${base}.${key}` : `${base}[${quote(key)}]`;
  var fail4 = (message) => {
    throw new Error(message);
  };
  var member = (node2, name3) => node2?.type === "MemberExpression" && !node2.computed && node2.property.name === name3;
  var field = (node2, name3) => node2?.properties?.find((p) => !p.computed && (p.key.name ?? p.key.value) === name3)?.value;
  var baseCall = (node2) => node2?.type === "CallExpression" && member(node2.callee, "configure") ? node2.callee.object : node2;
  var statements = (tree2) => tree2.body.map((node2) => ({
    statement: node2,
    node: node2.type === "ExportNamedDeclaration" ? node2.declaration : node2
  }));
  var replace = (source14, edits) => edits.sort((a2, b) => b.start - a2.start || b.end - a2.end).reduce((text, e) => text.slice(0, e.start) + e.text + text.slice(e.end), source14);
  var uses = (node2, name3) => {
    if (!node2?.type) return false;
    if (node2.type === "Identifier" && node2.name === name3) return true;
    return Object.entries(node2).some(
      ([key, value]) => !["start", "end"].includes(key) && (Array.isArray(value) ? value.some((n) => uses(n, name3)) : uses(value, name3))
    );
  };
  function readDeviceSource(source14) {
    const tree2 = parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
    const imports = /* @__PURE__ */ new Map(), factories = /* @__PURE__ */ new Set(), names = /* @__PURE__ */ new Set();
    for (const node2 of tree2.body)
      if (node2.type === "ImportDeclaration" && (node2.source.value === "manifold" || node2.source.value === "@shamanicarts/manifold")) {
        for (const spec of node2.specifiers)
          if (spec.type === "ImportSpecifier") {
            imports.set(spec.imported.name, spec.local.name);
            names.add(spec.local.name);
            if (["createDevice", "createEffect", "createInstrument"].includes(spec.imported.name))
              factories.add(spec.local.name);
          }
      }
    const devices2 = /* @__PURE__ */ new Map(), variables = /* @__PURE__ */ new Map(), calls = [];
    for (const { statement, node: node2 } of statements(tree2)) {
      for (const declaration of node2?.declarations ?? []) {
        if (declaration.id.type !== "Identifier") continue;
        const name3 = declaration.id.name;
        names.add(name3);
        const call2 = baseCall(declaration.init);
        variables.set(name3, { name: name3, statement, declaration, call: call2 });
        if (call2?.type === "CallExpression" && factories.has(call2.callee.name)) {
          const id = field(call2.arguments[0], "id")?.value;
          if (typeof id === "string")
            devices2.set(name3, { name: name3, id, statement, declaration, nodes: /* @__PURE__ */ new Map() });
        }
      }
      const call = node2?.type === "ExpressionStatement" ? node2.expression : node2?.declarations?.length === 1 ? node2.declarations[0].init : null;
      if (call?.type === "CallExpression") calls.push({ call, statement, node: node2 });
    }
    for (const variable of variables.values())
      if (member(variable.call?.callee, "add")) {
        const device = devices2.get(variable.call.callee.object.name), key = variable.call.arguments[0]?.value;
        if (device && typeof key === "string") device.nodes.set(key, variable);
      }
    const exported = tree2.body.find((n) => n.type === "ExportDefaultDeclaration");
    const root = devices2.get(exported?.declaration?.name);
    if (!root)
      fail4(
        "Edit this project in source: graph tools need an explicit top-level Device declaration and default export"
      );
    return { tree: tree2, imports, devices: devices2, variables, calls, names, root };
  }
  function planDeviceEdit(source14, command, project, editor) {
    const model = readDeviceSource(source14), edits = [], additions = [], identityMoves = [];
    const text = (node2) => source14.slice(node2.start, node2.end);
    const fresh = (preferred) => {
      const base = preferred.replace(/-([a-z])/g, (_, c) => c.toUpperCase()).replace(/[^a-zA-Z0-9_$]/g, "_").replace(/^[0-9]/, "_$&") || "processor";
      let name3 = base, n = 2;
      while (model.names.has(name3)) name3 = base + n++;
      model.names.add(name3);
      return name3;
    };
    const importName = (name3) => {
      if (model.imports.has(name3)) return model.imports.get(name3);
      const local = fresh(name3);
      model.imports.set(name3, local);
      additions.push(`${name3}${local === name3 ? "" : ` as ${local}`}`);
      return local;
    };
    const contexts = editor.deviceHierarchy;
    const rootContext = contexts.find((c) => c.root);
    const context = command.scope ? contexts.find((c) => c.path === command.scope || c.definition === command.scope) : command.operation === "graph.wrap" ? contexts.find((c) => c.nodes.some((n) => n.id === command.ids?.[0])) : rootContext;
    if (!context) fail4("Unknown Device graph scope");
    const device = [...model.devices.values()].find((d) => d.id === context.definition);
    if (!device) fail4("This Device is built dynamically; edit its declaration in source");
    const insert = (code, at2 = device.statement.end) => edits.push({ start: at2, end: at2, text: "\n" + code + "\n" });
    const drop = (statement) => {
      if (!edits.some((e) => e.start === statement.start && e.end === statement.end))
        edits.push({ start: statement.start, end: statement.end, text: "" });
    };
    const ownerContext = (path) => contexts.find((c) => c.nodes.some((n) => n.path === path));
    const nodeAt = (path) => {
      const c = ownerContext(path), d = [...model.devices.values()].find((d2) => d2.id === c?.definition);
      const key = c?.nodes.find((n) => n.path === path)?.key;
      const node2 = d?.nodes.get(key);
      if (!node2) fail4("This node is built dynamically; edit its declaration in source");
      if ((node2.statement.declaration ?? node2.statement).declarations?.length !== 1)
        fail4("Split combined variable declarations before editing this node visually");
      return { ...node2, device: d, context: c, key };
    };
    const portExpression = (path, direction, port2) => {
      if (path.startsWith("/@outputs/"))
        return access(`${model.root.name}.outputs`, path.slice("/@outputs/".length));
      const boundaryContext = contexts.find(
        (c) => path === `${c.path}/@inputs` || path === `${c.path}/@outputs`
      );
      if (boundaryContext) {
        const d = [...model.devices.values()].find((d2) => d2.id === boundaryContext.definition);
        return access(`${d.name}.${direction === "outputs" ? "inputs" : "outputs"}`, port2);
      }
      const input = rootContext.inputs.find((p) => path === `${rootContext.path}/inputs/${p.name}`);
      if (input) return access(`${model.root.name}.inputs`, input.name);
      return access(`${nodeAt(path).name}.${direction}`, port2);
    };
    const normalized = (value) => value.replace(/\[['"]([\w-]+)['"]\]/g, ".$1").replace(/\s/g, "");
    const canonical = (node2, seen = /* @__PURE__ */ new Set()) => {
      if (node2?.type === "Identifier" && !seen.has(node2.name)) {
        const variable = model.variables.get(node2.name);
        if (variable) {
          const call = variable.declaration.init;
          for (const [method, direction] of [
            ["input", "inputs"],
            ["output", "outputs"]
          ])
            if (member(call?.callee, method) && typeof call.arguments[0]?.value === "string")
              return normalized(
                access(call.callee.object.name + "." + direction, call.arguments[0].value)
              );
          if (call?.type === "Identifier" || call?.type === "MemberExpression")
            return canonical(call, /* @__PURE__ */ new Set([...seen, node2.name]));
        }
      }
      return normalized(text(node2));
    };
    const point = (nodeName) => {
      if (command.x === void 0 && command.y === void 0) return "";
      if (![command.x, command.y].every(Number.isFinite)) fail4("Provide both graph coordinates");
      return `${device.name}.place(${nodeName}, ${literal4({ x: Math.round(command.x), y: Math.round(command.y), space: "world" })});`;
    };
    const addInstance = (definitionName, keyBase) => {
      if (command.id !== void 0)
        fail4("Device source owns numeric allocation; provide a named path or omit identity");
      if (command.label !== void 0) fail4("Edit the Device display name in source");
      const prefix = context.path + "/processors/";
      if (command.path !== void 0 && (!command.path.startsWith(prefix) || !/^[A-Za-z0-9_-]{1,64}$/.test(command.path.slice(prefix.length))))
        fail4("Use a Device instance path under " + prefix);
      if (command.path !== void 0 && device.nodes.has(command.path.slice(prefix.length)))
        fail4("Device instance path already exists");
      let key = command.path?.slice(prefix.length) ?? keyBase, n = 2;
      while (device.nodes.has(key)) key = keyBase + "-" + n++;
      const name3 = fresh(
        {
          lowPassFilter: "filter",
          gain: "level",
          phaseVocoder: "spectral",
          voiceSynth: "voice",
          ringModulator: "modulator"
        }[keyBase] ?? keyBase + "Node"
      );
      insert(
        `const ${name3} = ${device.name}.add(${quote(key)}, ${definitionName});
${point(name3)}`,
        processorsEnd()
      );
    };
    const controlsEnd = (owner) => {
      let end = null;
      for (const { statement, node: node2 } of statements(model.tree)) {
        const call = node2?.type === "ExpressionStatement" ? node2.expression : node2?.declarations?.[0]?.init;
        if (member(call?.callee, "control") && call.callee.object.name === owner.name) end = statement.end;
      }
      return end ?? processorsEnd(owner);
    };
    const processorsEnd = (owner = device) => {
      const device2 = owner;
      const owned = new Set([...device2.nodes.values()].map((n) => n.name));
      let end = device2.statement.end;
      for (const { statement, node: node2 } of statements(model.tree)) {
        if (statement.start < end) continue;
        const declared = node2?.declarations?.length === 1 && owned.has(node2.declarations[0].id.name);
        const callee = node2?.type === "ExpressionStatement" ? node2.expression.callee : null;
        const configures = callee?.type === "MemberExpression" && (owned.has(callee.object.name) || callee.object.name === device2.name && ["place", "input", "output", "network"].some((m) => member(callee, m)));
        if (declared || configures) end = statement.end;
        else if (end > device2.statement.end) break;
      }
      return end;
    };
    if (command.operation === "graph.add") {
      const entry = Object.entries(definitions).find(([, d]) => d.type === command.type);
      if (!entry) fail4("Unknown processor definition");
      addInstance(importName(entry[0]), entry[0]);
    } else if (command.operation === "graph.addModule") {
      const module = validateStudioModule(command.definition);
      let definitionId = module.id, index = 2;
      while ([...model.devices.values()].some((d) => d.id === definitionId))
        definitionId = module.id + "-" + index++;
      const local = fresh(definitionId + "Device"), factory = importName("createDevice");
      const nodes = new Map(module.nodes.map((node2) => [node2.key, { local: fresh(node2.key), node: node2 }]));
      const lines = [
        `// ${module.label}, module version ${module.version}.`,
        `const ${local} = ${factory}(${literal4({ id: definitionId, name: module.label })});`
      ];
      for (const { local: name3, node: node2 } of nodes.values()) {
        const entry = Object.entries(definitions).find(([, d]) => d.type === node2.type);
        if (!entry) fail4("Unknown module processor");
        lines.push(
          `const ${name3} = ${local}.add(${quote(node2.key)}, ${importName(entry[0])}${node2.config ? ", " + literal4({ config: node2.config }) : ""});`
        );
      }
      for (const [direction, method] of [
        ["inputs", "input"],
        ["outputs", "output"]
      ])
        for (const port2 of module[direction]) {
          const child = nodes.get(port2.node), spec = Object.values(definitions).find((d) => d.type === child.node.type);
          const signal = spec[direction].find((p) => p.name === port2.port)?.signal;
          if (signal !== "audio" && (signal !== "midi" || direction === "outputs"))
            fail4(
              "Device modules currently expose audio inputs/outputs and MIDI inputs; retain this module in its expert graph"
            );
          const kind = importName(signal === "midi" ? "midi" : "audio") + (signal === "midi" ? ".events" : ".stereo");
          lines.push(`${local}.${method}(${quote(port2.name)}, ${kind});`);
          const boundary = access(`${local}.${direction}`, port2.name), processor = access(`${child.local}.${direction}`, port2.port);
          lines.push(
            `${local}.connect(${direction === "inputs" ? boundary : processor}, ${direction === "inputs" ? processor : boundary});`
          );
        }
      for (const wire of module.connections)
        lines.push(
          `${local}.connect(${access(nodes.get(wire.from).local + ".outputs", wire.output)}, ${access(nodes.get(wire.to).local + ".inputs", wire.input)});`
        );
      for (const control of module.parameters ?? []) {
        const options = {
          label: control.label ?? control.name,
          min: control.min,
          max: control.max,
          default: control.default
        };
        lines.push(
          `${local}.control(${quote(control.name)}, ${access(nodes.get(control.node).local + ".parameters", control.parameter)}, ${literal4(options, "", true)});`
        );
      }
      edits.push({
        start: device.statement.start,
        end: device.statement.start,
        text: lines.join("\n") + "\n\n"
      });
      addInstance(local, definitionId);
    } else if (command.operation === "graph.addInstance") {
      const definition2 = [...model.devices.values()].find((d) => d.id === command.definitionId);
      if (!definition2) fail4("Unknown reusable Device definition");
      addInstance(definition2.name, definition2.id);
    } else if (["graph.connect", "graph.disconnect"].includes(command.operation)) {
      const target = portExpression(command.to, "inputs", command.input);
      for (const entry of model.calls)
        if (member(entry.call.callee, "connect") && canonical(entry.call.arguments[1]) === normalized(target))
          drop(entry.statement);
      if (command.operation === "graph.connect") {
        const from = portExpression(command.from, "outputs", command.output);
        const targetContext = ownerContext(command.to) ?? (command.to.startsWith("/@outputs/") ? rootContext : contexts.find((c) => command.to.startsWith(c.path + "/@")));
        const d = [...model.devices.values()].find((d2) => d2.id === targetContext?.definition) ?? device;
        insert(
          `${d.name}.connect(${from}, ${target});`,
          model.tree.body.find((n) => n.type === "ExportDefaultDeclaration").start
        );
      }
    } else if (command.operation === "graph.position") {
      const node2 = nodeAt(command.path);
      for (const entry of model.calls)
        if (member(entry.call.callee, "place") && entry.call.arguments[0]?.name === node2.name)
          drop(entry.statement);
      insert(
        `${node2.device.name}.place(${node2.name}, ${literal4({ x: Math.round(command.x), y: Math.round(command.y), space: "world" })});`,
        node2.statement.end
      );
    } else if (command.operation === "parameter.expose") {
      const definition2 = command.definition, node2 = nodeAt(definition2.instance);
      const key = definition2.path.replace(/^\//, "");
      if (!/^[\w-]+$/.test(key)) fail4("Give this Device control a simple path such as /brightness");
      const options = Object.fromEntries(
        ["label", "min", "max", "default", "unit"].filter((k) => definition2[k] !== void 0).map((k) => [k, definition2[k]])
      );
      insert(
        `${node2.device.name}.control(${quote(key)}, ${access(node2.name + ".parameters", definition2.parameter)}, ${literal4(options, "", true)});`,
        controlsEnd(node2.device)
      );
    } else if (command.operation === "graph.remove") {
      const path = project.instances?.find((n) => n.nodeId === command.id)?.path ?? contexts.find((c) => !c.root && graphCanvasId(c.path) === command.id)?.path;
      const node2 = nodeAt(path);
      for (const { statement, node: statementNode } of statements(model.tree))
        if (uses(statementNode, node2.name)) {
          const entry = model.calls.find((c) => c.statement === statement);
          const allowed = statement === node2.statement || entry && ["connect", "control", "place", "configure", "partials", "sample", "group"].some(
            (m) => member(entry.call.callee, m)
          );
          if (!allowed)
            fail4(`The variable ${node2.name} is used by custom logic; remove it in source`);
          drop(statement);
        }
    } else if (command.operation === "graph.wrap") {
      wrapDevice({
        source: source14,
        command,
        model,
        context,
        device,
        project,
        edits,
        importName,
        fresh,
        nodeAt,
        identityMoves,
        contexts
      });
    } else if (command.operation === "graph.group") {
      const members = (command.paths ?? []).map(nodeAt);
      if (members.length < 2 || members.some((n) => n.device !== members[0].device))
        fail4("Group processors in the same Device");
      let key = "group", index = 2;
      while (editor.groups.some((g) => g.id.endsWith("/" + key))) key = "group-" + index++;
      insert(
        `${members[0].device.name}.group(${quote(key)}, [${members.map((n) => n.name).join(", ")}], ${literal4({ label: command.label })});`,
        model.tree.body.find((n) => n.type === "ExportDefaultDeclaration").start
      );
    } else if (command.operation === "graph.ungroup") {
      const key = command.id?.split("/").at(-1), path = command.id?.slice(0, -key.length - 1);
      const c = contexts.find((c2) => c2.path === path), d = [...model.devices.values()].find((d2) => d2.id === c?.definition);
      const entry = model.calls.find(
        (e) => member(e.call.callee, "group") && e.call.callee.object.name === d?.name && e.call.arguments[0]?.value === key
      );
      if (!entry) fail4("Unknown Device group");
      drop(entry.statement);
    } else fail4("This operation needs source editing for a Device project");
    if (additions.length) {
      const existing = model.tree.body.find(
        (n) => n.type === "ImportDeclaration" && (n.source.value === "manifold" || n.source.value === "@shamanicarts/manifold") && n.specifiers.every((s) => s.type === "ImportSpecifier")
      );
      if (existing) {
        const names = existing.specifiers.map(
          (s) => s.imported.name + (s.local.name === s.imported.name ? "" : ` as ${s.local.name}`)
        );
        edits.push({
          start: existing.start,
          end: existing.end,
          text: `import { ${[...names, ...additions].join(", ")} } from '${existing.source.value}';`
        });
      } else
        edits.push({
          start: 0,
          end: 0,
          text: `import { ${additions.join(", ")} } from 'manifold';
`
        });
    }
    return { source: pruneImports(source14, compactGaps(replace(source14, edits))), identityMoves };
  }
  function pruneImports(before, after) {
    const usage = (text) => {
      const tree2 = parse3(text, { ecmaVersion: 2022, sourceType: "module" });
      const body = tree2.body.filter((n) => n.type !== "ImportDeclaration");
      return { tree: tree2, used: (name3) => body.some((n) => uses(n, name3)) };
    };
    const old = usage(before), next = usage(after);
    const edits = [];
    for (const node2 of next.tree.body) {
      if (node2.type !== "ImportDeclaration" || node2.source.value !== "manifold" && node2.source.value !== "@shamanicarts/manifold") continue;
      if (!node2.specifiers.every((s) => s.type === "ImportSpecifier")) continue;
      const kept = node2.specifiers.filter((s) => next.used(s.local.name) || !old.used(s.local.name));
      if (kept.length === node2.specifiers.length) continue;
      const names = kept.map(
        (s) => s.imported.name + (s.local.name === s.imported.name ? "" : ` as ${s.local.name}`)
      );
      edits.push({
        start: node2.start,
        end: node2.end,
        text: names.length ? `import { ${names.join(", ")} } from '${node2.source.value}';` : ""
      });
    }
    return replace(after, edits);
  }
  function wrapDevice({
    source: source14,
    command,
    model,
    context,
    device,
    project,
    edits,
    importName,
    fresh,
    nodeAt,
    identityMoves,
    contexts
  }) {
    const paths = (command.ids ?? []).map((id) => context.nodes.find((n) => n.id === id)?.path);
    if (!paths.length || paths.some((p) => !p || !context.nodes.some((n) => n.path === p)))
      fail4("Select processors from one Device graph");
    const selected = paths.map(nodeAt), names = new Set(selected.map((n) => n.name));
    const label2 = String(command.label ?? "Sound design").trim();
    const key = command.definitionId ?? (label2.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "sound-design");
    if (device.nodes.has(key)) fail4("Choose a new Device name");
    const definition2 = fresh(key.replace(/-([a-z])/g, (_, c) => c.toUpperCase()) + "Device");
    const instance = fresh(key.replace(/-([a-z])/g, (_, c) => c.toUpperCase()));
    const factory = importName("createDevice"), audioName = () => importName("audio"), midiName = () => importName("midi");
    const inner = [], outer = [], inputs = [], outputs = [];
    const code = (n) => source14.slice(n.start, n.end);
    const selectedPort = (node2) => node2?.type === "MemberExpression" && node2.object?.type === "MemberExpression" && names.has(node2.object.object?.name);
    const signal = (node2) => {
      const variable = selected.find((n) => n.name === node2.object.object.name);
      const childContext = contexts.find((c) => c.path === paths[selected.indexOf(variable)]);
      const portName = node2.computed ? node2.property.value : node2.property.name;
      const direction = node2.object.property.name;
      if (childContext) return childContext[direction].find((p) => p.name === portName)?.signal;
      const id = project.instances.find((n) => n.path === paths[selected.indexOf(variable)]).nodeId;
      const type = project.signal.nodes.find((n) => n.id === id).type;
      return Object.values(definitions).find((d) => d.type === type)[direction].find((p) => p.name === portName)?.signal;
    };
    const boundary = (list2, expression, domain) => {
      let entry = list2.find((p) => p.expression === expression);
      if (!entry) {
        const name3 = domain === "midi" ? "midi" : "audio";
        entry = { expression, name: list2.length ? name3 + (list2.length + 1) : name3, domain };
        list2.push(entry);
      }
      return entry.name;
    };
    for (const { statement, node: node2 } of statements(model.tree)) {
      if (![...names].some((name3) => uses(node2, name3))) continue;
      const entry = model.calls.find((c) => c.statement === statement), call = entry?.call;
      if (selected.some((n) => n.statement === statement))
        inner.push(code(statement).replace(`${device.name}.add`, `${definition2}.add`));
      else if (member(call?.callee, "configure") && names.has(call.callee.object.name))
        inner.push(code(statement));
      else if (member(call?.callee, "place"))
        inner.push(code(statement).replace(`${device.name}.place`, `${definition2}.place`));
      else if (member(call?.callee, "control")) {
        const controlKey = call.arguments[0]?.value;
        if (typeof controlKey !== "string") fail4("Wrap requires named control declarations");
        inner.push(`${definition2}.control(${call.arguments.map(code).join(", ")});`);
        const declaration = entry.node.declarations?.[0];
        outer.push(
          `${declaration ? `const ${declaration.id.name} = ` : ""}${device.name}.control(${quote(controlKey)}, ${access(instance + ".controls", controlKey)});`
        );
      } else if (member(call?.callee, "connect")) {
        const [from, to] = call.arguments, fromInside = selectedPort(from), toInside = selectedPort(to);
        if (fromInside && toInside) inner.push(`${definition2}.connect(${code(from)}, ${code(to)});`);
        else if (toInside) {
          const domain = signal(to);
          if (!["audio", "midi"].includes(domain))
            fail4("Wrap supports audio and MIDI boundaries; edit other interfaces in source");
          const port2 = boundary(inputs, code(from), domain);
          inner.push(`${definition2}.connect(${access(definition2 + ".inputs", port2)}, ${code(to)});`);
        } else if (fromInside) {
          const domain = signal(from);
          if (domain !== "audio") fail4("Device outputs currently support audio");
          const port2 = boundary(outputs, code(from), domain);
          outer.push(`${device.name}.connect(${access(instance + ".outputs", port2)}, ${code(to)});`);
        } else fail4("Wrap cannot infer this custom connection; edit it in source");
      } else
        fail4("Selected processors have custom logic; extract that logic in source before wrapping");
      edits.push({ start: statement.start, end: statement.end, text: "" });
    }
    const boundaries = [
      ...inputs.map(
        (p) => `${definition2}.input(${quote(p.name)}, ${p.domain === "midi" ? midiName() + ".events" : audioName() + ".stereo"});`
      ),
      ...outputs.map((p) => `${definition2}.output(${quote(p.name)}, ${audioName()}.stereo);`)
    ];
    inner.push(
      ...outputs.map(
        (p) => `${definition2}.connect(${p.expression}, ${access(definition2 + ".outputs", p.name)});`
      )
    );
    outer.unshift(
      ...inputs.map(
        (p) => `${device.name}.connect(${p.expression}, ${access(instance + ".inputs", p.name)});`
      )
    );
    edits.push({
      start: device.statement.start,
      end: device.statement.start,
      text: `const ${definition2} = ${factory}(${objectCode({ id: key, name: label2 })});
${boundaries.join("\n")}
${inner.join("\n")}

`
    });
    const exportAt = Math.min(
      model.tree.body.find((n) => n.type === "ExportDefaultDeclaration").start,
      ...[...model.variables.values()].filter((v) => member(v.call?.callee, "add") && v.call.arguments[1]?.name === device.name).map((v) => v.statement.start)
    );
    for (const c of contexts.filter((c2) => c2.definition === context.definition))
      for (const n of selected)
        identityMoves.push({
          from: `${c.path}/processors/${n.key}`,
          to: `${c.path}/processors/${key}/processors/${n.key}`
        });
    edits.push({
      start: exportAt,
      end: exportAt,
      text: `const ${instance} = ${device.name}.add(${quote(key)}, ${definition2});
${outer.join("\n")}

`
    });
  }

  // packages/manifold/composition-graph.js
  var fail5 = (message) => {
    throw new GraphContractError("invalid-composition", message);
  };
  var isGraph = (definition2) => definition2.implementation.kind === "composition";
  function expandComposition(composition, reservedIds = []) {
    const definitions2 = new Map(composition.definitions.map((d) => [d.id, d]));
    const used = /* @__PURE__ */ new Set([...reservedIds, ...composition.nodes.map((n) => n.id)]);
    const nodes = [], objects = [], edges = [], groups = [], contexts = /* @__PURE__ */ new Map();
    const handle = (path) => {
      let hash2 = 2166136261;
      for (let i2 = 0; i2 < path.length; i2++) hash2 = Math.imul(hash2 ^ path.charCodeAt(i2), 16777619);
      const id = (hash2 >>> 0) % 1073741824 + 1073741824;
      if (used.has(id)) fail5(`Nested canvas identity collision at ${path}`);
      used.add(id);
      return id;
    };
    function instantiate(body, parent = null, ancestors = []) {
      const scope = parent?.path ?? "";
      const owner = parent && definitions2.get(parent.definition);
      const context = { body, parent, local: /* @__PURE__ */ new Map(), input: null, output: null };
      contexts.set(scope, context);
      for (const saved of body.nodes) {
        const definition2 = definitions2.get(saved.definition);
        if (!definition2) fail5(`Unknown definition ${saved.definition}`);
        const path = parent ? `${scope}/${saved.id}` : `/visual/${saved.id}`;
        const node2 = {
          ...saved,
          parameters: { ...saved.parameters },
          id: parent ? handle(path) : saved.id,
          path,
          scope,
          localId: saved.id,
          ownerDefinition: owner?.id ?? "",
          boundParameters: {}
        };
        for (const binding of body.bindings ?? [])
          if (binding.to === saved.id) {
            node2.parameters[binding.parameter] = parent.parameters[binding.name];
            node2.boundParameters[binding.parameter] = `${parent.label}.${binding.name}`;
          }
        if (node2.bounds && parent) {
          const outer = parent.bounds ?? { x: 0, y: 0, width: 100, height: 100 };
          node2.bounds = {
            x: outer.x + node2.bounds.x * outer.width / 100,
            y: outer.y + node2.bounds.y * outer.height / 100,
            width: node2.bounds.width * outer.width / 100,
            height: node2.bounds.height * outer.height / 100
          };
        }
        context.local.set(saved.id, node2);
        objects.push(node2);
        if (isGraph(definition2)) {
          if (ancestors.includes(definition2.id))
            fail5("Recursive composition definitions are not allowed");
          instantiate(definition2.implementation.graph, node2, [...ancestors, definition2.id]);
        } else nodes.push(node2);
      }
      for (const group of body.groups ?? [])
        groups.push({
          id: `${scope || "/visual"}/groups/${group.id}`,
          localId: group.id,
          scope,
          ownerDefinition: owner?.id ?? "",
          kind: "visual",
          label: group.label,
          ids: group.nodes.map((id) => context.local.get(id).id)
        });
      if (parent) {
        for (const direction of ["input", "output"]) {
          const path = `${scope}/@${direction}`;
          const ports = direction === "input" ? owner.inputs : owner.outputs ?? [];
          const node2 = {
            id: handle(path),
            path,
            scope,
            localId: 0,
            ownerDefinition: owner.id,
            definition: owner.id,
            label: direction === "input" ? "Graph inputs" : "Graph outputs",
            parameters: {},
            position: direction === "input" ? [-260, 0] : [960, 0],
            interface: direction,
            inputs: direction === "output" ? ports : [],
            outputs: direction === "input" ? ports : [],
            boundParameters: {}
          };
          context[direction] = node2;
          objects.push(node2);
        }
      }
      for (const edge of body.connections) {
        const from = edge.from === 0 && parent ? context.input : context.local.get(edge.from);
        const to = edge.to === 0 && parent ? context.output : context.local.get(edge.to);
        const outputs = from?.interface ? from.outputs : definitions2.get(from?.definition)?.outputs ?? [{ name: "analysis" }];
        const inputs = to?.interface ? to.inputs : definitions2.get(to?.definition)?.inputs ?? [];
        edges.push({
          from: from?.id ?? edge.from,
          to: to?.id ?? edge.to,
          outputPort: outputs.findIndex((p) => p.name === edge.output),
          inputPort: inputs.findIndex((p) => p.name === edge.input)
        });
      }
    }
    instantiate(composition);
    function input(node2, port2) {
      const context = contexts.get(node2.scope);
      const edge = context.body.connections.find((e) => e.to === node2.localId && e.input === port2);
      return edge ? source14(context, edge) : null;
    }
    function source14(context, edge) {
      if (edge.from === 0 && context.parent) return input(context.parent, edge.output);
      const from = context.local.get(edge.from);
      return from ? output2(from, edge.output) : { from: edge.from, output: edge.output };
    }
    function output2(node2, port2) {
      if (!isGraph(definitions2.get(node2.definition))) return { from: node2.id, output: port2 };
      const context = contexts.get(node2.path);
      const edge = context.body.connections.find((e) => e.to === 0 && e.input === port2);
      return edge ? source14(context, edge) : null;
    }
    const connections = [];
    for (const node2 of nodes)
      for (const port2 of definitions2.get(node2.definition).inputs) {
        const endpoint = input(node2, port2.name);
        if (endpoint) connections.push({ ...endpoint, to: node2.id, input: port2.name });
      }
    const compositeOutputs = {};
    const compositeMembers = {};
    for (const node2 of objects)
      if (!node2.interface && isGraph(definitions2.get(node2.definition))) {
        compositeOutputs[node2.id] = Object.fromEntries(
          (definitions2.get(node2.definition).outputs ?? []).map((p) => [p.name, output2(node2, p.name)])
        );
        compositeMembers[node2.id] = nodes.filter((child) => child.path.startsWith(`${node2.path}/`)).map((child) => child.id);
      }
    return { nodes, connections, objects, edges, groups, compositeOutputs, compositeMembers };
  }
  function wrapComposition(composition, body, command, audioNodes) {
    const ids = new Set(command.ids);
    if (!ids.size || ids.size !== command.ids?.length || [...ids].some((id2) => !body.nodes.some((n) => n.id === id2)))
      fail5("Wrap requires existing nodes in one graph");
    let suffix = 1;
    while (composition.definitions.some((d) => d.id === `graph-${suffix}`)) suffix++;
    const definitionId = command.definitionId ?? `graph-${suffix}`;
    if (composition.definitions.some((d) => d.id === definitionId))
      fail5("Wrap requires a new definition ID");
    const definitions2 = new Map(composition.definitions.map((d) => [d.id, d]));
    const children = body.nodes.filter((n) => ids.has(n.id));
    const exposed = command.exposeParameters;
    if (exposed !== void 0 && (!Array.isArray(exposed) || exposed.some((entry) => {
      const node2 = children.find((node3) => node3.id === entry?.id);
      return !node2 || !definitions2.get(node2.definition).parameters.some((p) => p.name === entry.parameter);
    })))
      fail5("Exposed controls must name a selected node and one of its parameters");
    const definition2 = {
      id: definitionId,
      version: 1,
      label: command.label || "Custom graph",
      implementation: {
        kind: "composition",
        graph: { nodes: structuredClone(children), connections: [], bindings: [] }
      },
      inputs: [],
      outputs: [],
      parameters: []
    };
    const nested = definition2.implementation.graph;
    const fresh = (base, entries) => {
      let value = base, suffix2 = 2;
      while (entries.some((p) => p.name === value)) value = `${base}-${suffix2++}`;
      return value;
    };
    const names = { input: /* @__PURE__ */ new Map(), output: /* @__PURE__ */ new Map() };
    const port2 = (direction, edge) => {
      const incoming2 = direction === "input";
      const key = `${edge.from}:${edge.output}`;
      if (names[direction].has(key)) return names[direction].get(key);
      const node2 = body.nodes.find((n) => n.id === (incoming2 ? edge.to : edge.from));
      const sourcePort = (incoming2 ? definitions2.get(node2.definition).inputs : definitions2.get(node2.definition).outputs).find((p) => p.name === (incoming2 ? edge.input : edge.output));
      const ports = incoming2 ? definition2.inputs : definition2.outputs;
      const name3 = fresh(sourcePort.name, ports);
      ports.push({ name: name3, type: sourcePort.type });
      names[direction].set(key, name3);
      return name3;
    };
    const used = new Set([...body.nodes, ...audioNodes].map((n) => n.id));
    let id = 2147483648;
    while (used.has(id)) id++;
    const outer = [], incoming = /* @__PURE__ */ new Set();
    for (const edge of body.connections) {
      const from = ids.has(edge.from), to = ids.has(edge.to);
      if (from && to) nested.connections.push(edge);
      else if (!from && to) {
        const name3 = port2("input", edge);
        nested.connections.push({ from: 0, output: name3, to: edge.to, input: edge.input });
        if (!incoming.has(name3)) outer.push({ ...edge, to: id, input: name3 });
        incoming.add(name3);
      } else if (from && !to) {
        const name3 = port2("output", edge);
        if (!nested.connections.some((e) => e.to === 0 && e.input === name3))
          nested.connections.push({ from: edge.from, output: edge.output, to: 0, input: name3 });
        outer.push({ ...edge, from: id, output: name3 });
      } else outer.push(edge);
    }
    for (const node2 of children)
      for (const p of definitions2.get(node2.definition).outputs ?? [])
        if (!body.connections.some((e) => e.from === node2.id && e.output === p.name)) {
          const name3 = port2("output", { from: node2.id, output: p.name });
          nested.connections.push({ from: node2.id, output: p.name, to: 0, input: name3 });
        }
    const parameters2 = {};
    for (const node2 of children)
      for (const p of definitions2.get(node2.definition).parameters) {
        if (exposed && !exposed.some((entry) => entry.id === node2.id && entry.parameter === p.name) && !(body.bindings ?? []).some(
          (binding) => binding.to === node2.id && binding.parameter === p.name
        ))
          continue;
        const name3 = fresh(p.name, definition2.parameters);
        definition2.parameters.push({
          ...p,
          name: name3,
          label: `${node2.label} \xB7 ${p.label}`,
          default: node2.parameters[p.name]
        });
        parameters2[name3] = node2.parameters[p.name];
        nested.bindings.push({ name: name3, to: node2.id, parameter: p.name });
      }
    for (const binding of body.bindings ?? [])
      if (ids.has(binding.to)) {
        const inner = nested.bindings.find(
          (b) => b.to === binding.to && b.parameter === binding.parameter
        );
        binding.to = id;
        binding.parameter = inner.name;
      }
    const position = [
      Math.min(...children.map((n) => n.position[0])),
      Math.min(...children.map((n) => n.position[1]))
    ];
    for (const child of nested.nodes)
      child.position = [child.position[0] - position[0], child.position[1] - position[1]];
    if (body.groups) {
      nested.groups = body.groups.filter((group) => group.nodes.every((id2) => ids.has(id2)));
      body.groups = body.groups.filter((group) => !nested.groups.includes(group)).map((group) => ({
        ...group,
        nodes: [...new Set(group.nodes.map((member3) => ids.has(member3) ? id : member3))]
      })).filter((group) => group.nodes.length > 1);
    }
    body.nodes = body.nodes.filter((n) => !ids.has(n.id));
    body.nodes.push({ id, definition: definitionId, label: definition2.label, parameters: parameters2, position });
    body.connections = outer;
    composition.definitions.push(definition2);
    composition.version = Math.max(composition.version, 3);
  }

  // packages/manifold/node-sources.js
  var cachedSource;
  var cachedTree;
  var cachedIndex;
  function syntax(source14) {
    if (source14 !== cachedSource) {
      cachedSource = source14;
      cachedIndex = null;
      try {
        cachedTree = parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
      } catch {
        cachedTree = null;
      }
    }
    return cachedTree;
  }
  function walk(node2, visit, statement = node2) {
    if (!node2?.type) return;
    if (node2.type.endsWith("Statement") || node2.type === "VariableDeclaration") statement = node2;
    visit(node2, statement);
    for (const value of Object.values(node2)) {
      if (Array.isArray(value)) value.forEach((child) => walk(child, visit, statement));
      else if (value?.type) walk(value, visit, statement);
    }
  }
  var property = (node2, name3) => node2?.properties?.find((p) => !p.computed && (p.key?.name ?? p.key?.value) === name3)?.value;
  var member2 = (node2, name3) => node2?.type === "MemberExpression" && !node2.computed && node2.property.name === name3;
  function createsGraph(node2) {
    return node2?.type === "CallExpression" && (node2.callee?.name === "createGraphWorkspace" || node2.callee?.type === "MemberExpression" && (node2.callee.property.name === "createGraphWorkspace" || createsGraph(node2.callee.object)));
  }
  function declarationIndex(source14) {
    const tree2 = syntax(source14);
    if (cachedIndex) return cachedIndex;
    const graphs = /* @__PURE__ */ new Set(), devices2 = /* @__PURE__ */ new Map(), metadata = /* @__PURE__ */ new Set();
    const ids = /* @__PURE__ */ new Map(), paths = /* @__PURE__ */ new Map(), kinds = /* @__PURE__ */ new Map();
    const add = (map, key, rank, statement) => {
      if (key === void 0) return;
      if (!map.has(key)) map.set(key, []);
      map.get(key).push([rank, statement]);
    };
    const factories = /* @__PURE__ */ new Set();
    for (const declaration of tree2?.body ?? []) {
      if (declaration.type !== "ImportDeclaration" || !["manifold", "manifold/creative", "@shamanicarts/manifold", "@shamanicarts/manifold/creative"].includes(declaration.source.value))
        continue;
      for (const specifier of declaration.specifiers) {
        if (specifier.type === "ImportSpecifier" && ["createDevice", "createEffect", "createInstrument"].includes(specifier.imported.name))
          factories.add(specifier.local.name);
      }
    }
    walk(tree2, (n) => {
      if (n.type === "VariableDeclarator" && n.id.type === "Identifier" && createsGraph(n.init))
        graphs.add(n.id.name);
      if (n.type === "VariableDeclarator" && n.id.type === "Identifier" && n.init?.type === "CallExpression" && factories.has(n.init.callee?.name)) {
        const identity = property(n.init.arguments[0], "id")?.value;
        if (typeof identity === "string") devices2.set(n.id.name, `/device/${identity}`);
      }
      if (n.type === "VariableDeclarator" && n.id.name === "studioGraph")
        walk(n.init, (child) => metadata.add(child));
    });
    walk(tree2, (n, statement) => {
      if (n.type === "CallExpression" && n.callee?.type === "MemberExpression") {
        const scope = devices2.get(n.callee.object?.name), key = n.arguments[0]?.value;
        if (scope && typeof key === "string") {
          if (member2(n.callee, "add")) add(paths, `${scope}/processors/${key}`, 0, statement);
          if (member2(n.callee, "input")) add(paths, `${scope}/inputs/${key}`, 0, statement);
        }
        if (graphs.has(n.callee.object?.name)) {
          if (member2(n.callee, "add")) add(ids, property(n.arguments[1], "id")?.value, 0, statement);
          if (member2(n.callee, "registerInstance") && typeof key === "string")
            add(paths, key, 1, statement);
        }
      }
      if (n.type === "MemberExpression" && graphs.has(n.object?.name)) {
        if (member2(n, "input")) add(kinds, "input.raw", 2, statement);
        if (member2(n, "output")) add(kinds, "output", 2, statement);
      }
      if (metadata.has(n) && n.type === "ObjectExpression" && (property(n, "type") || property(n, "definition")))
        add(paths, property(n, "path")?.value, 0, n);
    });
    cachedIndex = { ids, paths, kinds };
    return cachedIndex;
  }
  function nodeDeclaration(source14, node2, graph, declarationPath) {
    const index = declarationIndex(source14);
    const path = declarationPath ?? graph.instances?.find((i2) => i2.nodeId === node2.id)?.path;
    const candidates = [
      ...index.ids.get(node2.id) ?? [],
      ...path ? index.paths.get(path) ?? [] : [],
      ...index.kinds.get(node2.type) ?? []
    ];
    candidates.sort((a2, b) => a2[0] - b[0] || a2[1].start - b[1].start);
    const best = candidates.filter(([rank]) => rank === candidates[0]?.[0]);
    const distinct = [...new Map(best.map(([, n]) => [n.start, n])).values()];
    const target = distinct.length === 1 ? distinct[0] : null;
    return {
      role: "declaration",
      label: target ? "Declaration" : "Project source",
      path: "/project.mjs",
      ...target ? { from: target.start, to: target.end, excerpt: source14.slice(target.start, target.end) } : {}
    };
  }
  function describeNodeSources(source14, graph, composition, definitions2) {
    const links = {};
    for (const node2 of graph.signal.nodes) links[node2.id] = [nodeDeclaration(source14, node2, graph)];
    const objects = expandComposition(composition).objects;
    for (const node2 of objects) {
      const definition2 = definitions2.find((d) => d.id === node2.definition);
      if (definition2.implementation.kind === "parameter") {
        const endpoint = graph.endpoints.find((endpoint2) => endpoint2.path === definition2.implementation.path);
        const target = graph.signal.nodes.find((node3) => node3.id === endpoint?.nodeId);
        links[node2.id] = target ? [nodeDeclaration(source14, target, graph)] : [{ role: "declaration", label: "Control source", path: "/project.mjs" }];
        continue;
      }
      if (definition2.implementation.kind === "visual-primitive") {
        links[node2.id] = [
          { role: "definition", label: "Image graph definition", path: "/composition.json" },
          ...(definition2.implementation.frames ?? []).map((path) => ({ role: "asset", label: "Image frame", path }))
        ];
        continue;
      }
      if (definition2.implementation.kind === "composition" || node2.interface) {
        links[node2.id] = [
          {
            role: "definition",
            label: "Graph definition",
            path: "/composition.json",
            sharedInstances: objects.filter((n) => !n.interface && n.definition === node2.definition).length
          }
        ];
        continue;
      }
      const entry = definition2.implementation.entry;
      const paths = [
        entry,
        ...Object.keys(definition2.sources).filter((path) => path !== entry).sort()
      ];
      links[node2.id] = paths.map((path) => ({
        role: path === entry ? "definition" : "helper",
        label: path === entry ? "Definition" : "Imported helper",
        path,
        sharedInstances: objects.filter(
          (instance) => !instance.interface && definitions2.find((d) => d.id === instance.definition)?.sources[path] !== void 0
        ).length
      }));
      links[node2.id].push({
        role: "instance",
        label: "Instance settings",
        path: "/composition.json"
      });
    }
    return links;
  }

  // packages/manifold/visual-metadata.js
  var visualCategories = Object.freeze([
    "Sound analysis",
    "Values & motion",
    "Fields",
    "Colour & layers",
    "Objects & layout",
    "Reusable graphs",
    "Custom scripts"
  ]);
  function visualCategory(definition2) {
    if (definition2.category) return definition2.category;
    if (definition2.implementation.kind === "parameter") return "Values & motion";
    if (definition2.implementation.kind === "composition") return "Reusable graphs";
    if (definition2.outputs?.some((port2) => port2.type === "field2d")) return "Fields";
    if (definition2.implementation.kind === "presentation-script") return "Custom scripts";
    return "Objects & layout";
  }
  function visualPreviewPort(definition2) {
    const ports = definition2.outputs ?? [];
    return ports.find((port2) => port2.name === definition2.preview) ?? ports.find(
      (port2) => ["scalar", "vector2", "vector3", "field2d", "image2d", "image-sequence"].includes(port2.type)
    );
  }

  // packages/manifold/project-modules.js
  var preparedFiles = /* @__PURE__ */ new WeakMap();
  function prepareFile(file) {
    const previous = preparedFiles.get(file);
    if (previous?.content === file.content) return previous;
    const ast = tree(file.content);
    const imports = [];
    for (const node2 of ast.body) {
      if (node2.type.startsWith("Export") && node2.source)
        throw new Error("Re-exports are not yet supported in project visual modules");
      if (node2.type === "ImportDeclaration") imports.push(node2.source.value);
    }
    compile(file.content, ast);
    const prepared = {
      content: file.content,
      imports,
      hasDefault: ast.body.some((node2) => node2.type === "ExportDefaultDeclaration")
    };
    preparedFiles.set(file, prepared);
    return prepared;
  }
  function tree(source14) {
    const ast = parse3(source14, { ecmaVersion: 2022, sourceType: "module" });
    function visit(node2) {
      if (["ImportExpression", "MetaProperty"].includes(node2.type))
        throw new Error(
          "Project visual modules use static imports; dynamic imports and import.meta are not supported"
        );
      for (const value of Object.values(node2)) {
        if (Array.isArray(value))
          value.forEach((child) => {
            if (child?.type) visit(child);
          });
        else if (value?.type) visit(value);
      }
    }
    visit(ast);
    return ast;
  }
  function resolve(from, name3) {
    if (!name3.startsWith(".")) return name3.startsWith("/") ? projectFilePath(name3) : name3;
    const parts = from.split("/");
    parts.pop();
    for (const part of name3.split("/")) {
      if (part === ".") continue;
      if (part === "..") {
        if (parts.length <= 1) throw new Error("Module import escapes the project");
        parts.pop();
      } else parts.push(part);
    }
    return projectFilePath(parts.join("/"));
  }
  function prepareProjectModules(entry, files, dependencies = {}) {
    const sources = {}, active = /* @__PURE__ */ new Set();
    let entryHasDefault = false;
    function collect(path) {
      if (active.has(path)) throw new Error(`Recursive visual module import: ${path}`);
      if (Object.hasOwn(sources, path)) return;
      const file = files.find((file2) => file2.path === path);
      if (!file || file.mediaType !== "text/javascript" || file.encoding !== "utf8")
        throw new Error(`Missing JavaScript module: ${path}`);
      active.add(path);
      const prepared = prepareFile(file);
      if (path === entry) entryHasDefault = prepared.hasDefault;
      for (const name3 of prepared.imports) {
        const target = resolve(path, name3);
        if (target.startsWith("/")) collect(target);
        else if (!Object.hasOwn(dependencies, target))
          throw new Error(`Declare visual dependency ${target}`);
      }
      sources[path] = file.content;
      active.delete(path);
    }
    collect(projectFilePath(entry));
    if (!entryHasDefault) throw new Error("A visual entry must export a default view factory");
    return sources;
  }
  function compile(source14, ast = tree(source14)) {
    const replacements = [], exports = [];
    let resolver = "__manifoldImport";
    while (source14.includes(resolver)) resolver += "_";
    let defaultName = "__manifoldDefault";
    while (source14.includes(defaultName)) defaultName += "_";
    for (const node2 of ast.body) {
      if (node2.type === "ImportDeclaration") {
        const expression = `${resolver}(${JSON.stringify(node2.source.value)})`;
        const bindings = node2.specifiers.map((specifier) => {
          if (specifier.type === "ImportNamespaceSpecifier")
            return `const ${specifier.local.name} = ${expression};`;
          const name3 = specifier.type === "ImportDefaultSpecifier" ? "default" : specifier.imported.name ?? specifier.imported.value;
          return `const ${specifier.local.name} = ${resolver}(${JSON.stringify(node2.source.value)},${JSON.stringify(name3)});`;
        });
        replacements.push({
          start: node2.start,
          end: node2.end,
          text: bindings.length ? bindings.join("\n") : `${expression};`
        });
      } else if (node2.type === "ExportDefaultDeclaration") {
        const named2 = ["FunctionDeclaration", "ClassDeclaration"].includes(node2.declaration.type) ? node2.declaration.id?.name : null;
        replacements.push({
          start: node2.start,
          end: node2.declaration.start,
          text: named2 ? "" : `const ${defaultName} = `
        });
        replacements.push({ start: node2.end, end: node2.end, text: ";" });
        exports.push(`default:${named2 ?? defaultName}`);
      } else if (node2.type === "ExportNamedDeclaration") {
        if (node2.source) throw new Error("Project visual modules do not support re-exports");
        if (node2.declaration) {
          const declaration = node2.declaration;
          const names = declaration.type === "VariableDeclaration" ? declaration.declarations.map(
            (item) => item.id.type === "Identifier" ? item.id.name : null
          ) : [declaration.id?.name];
          if (names.some((name3) => !name3))
            throw new Error("Export named visual declarations without destructuring");
          exports.push(...names.map((name3) => `${JSON.stringify(name3)}:${name3}`));
          replacements.push({ start: node2.start, end: declaration.start, text: "" });
        } else {
          exports.push(
            ...node2.specifiers.map(
              (item) => `${JSON.stringify(item.exported.name ?? item.exported.value)}:${item.local.name}`
            )
          );
          replacements.push({ start: node2.start, end: node2.end, text: "" });
        }
      } else if (node2.type.startsWith("Export")) throw new Error("Unsupported visual module export");
    }
    for (const edit of replacements.sort((a2, b) => b.start - a2.start))
      source14 = source14.slice(0, edit.start) + edit.text + source14.slice(edit.end);
    return new Function(
      resolver,
      `"use strict";
${source14}
return Object.freeze({${exports.join(",")}});`
    );
  }

  // packages/manifold/presentation-types.js
  var isResourceType = (type) => /^resource:[a-z][a-z0-9.-]{0,79}$/.test(type);
  var isPresentationType = (type) => ["analysis", "scalar", "field2d", "vector2", "vector3", "image2d", "image-sequence"].includes(
    type
  ) || isResourceType(type);
  function projectParameterValue(graph, path) {
    const control = graph?.controls?.find((control2) => control2.path === path);
    if (control) return control.value;
    const endpoint = graph?.endpoints?.find((endpoint2) => endpoint2.path === path);
    return endpoint && graph.signal.initialParameters.find(
      (parameter2) => parameter2.nodeId === endpoint.nodeId && parameter2.id === endpoint.id
    )?.value;
  }

  // packages/manifold/composition.js
  var fail6 = (message) => {
    throw new GraphContractError("invalid-composition", message);
  };
  var clone2 = (value) => structuredClone(value);
  var emptyComposition = () => ({ version: 1, definitions: [], nodes: [], connections: [] });
  var name2 = (value) => typeof value === "string" && /^[a-zA-Z][\w.-]{0,63}$/.test(value);
  var finite = (value, min, max) => Number.isFinite(value) && value >= min && value <= max;
  function object(value, keys, label2) {
    if (!value || typeof value !== "object" || Array.isArray(value) || Object.keys(value).some((key) => !keys.includes(key)))
      fail6(`Invalid ${label2} fields`);
  }
  function unique(entries, key, label2) {
    if (!Array.isArray(entries) || new Set(entries.map((entry) => entry?.[key])).size !== entries.length)
      fail6(`Expected unique ${label2}`);
  }
  function validateComposition(value, files, graph) {
    value ?? (value = emptyComposition());
    object(value, ["version", "definitions", "nodes", "connections", "groups"], "composition");
    if (![1, 2, 3, 4].includes(value.version)) fail6("Unsupported composition version");
    unique(value.definitions, "id", "definitions");
    unique(value.nodes, "id", "visual nodes");
    if (!Array.isArray(value.connections))
      fail6("Expected visual connections");
    const definitions2 = /* @__PURE__ */ new Map();
    for (const definition2 of value.definitions) {
      object(
        definition2,
        [
          "id",
          "version",
          "label",
          "description",
          "category",
          "keywords",
          "preview",
          "implementation",
          "inputs",
          "outputs",
          "parameters"
        ],
        "definition"
      );
      if (!name2(definition2.id) || !Number.isSafeInteger(definition2.version) || definition2.version < 1 || typeof definition2.label !== "string" || !definition2.label.trim())
        fail6("Invalid definition identity");
      if (definition2.category !== void 0 && !visualCategories.includes(definition2.category))
        fail6("Choose a visual category: " + visualCategories.join(", "));
      if (definition2.keywords !== void 0 && (!Array.isArray(definition2.keywords) || definition2.keywords.some(
        (term) => typeof term !== "string" || !term.trim()
      )))
        fail6("Expected non-empty search terms");
      if (definition2.preview !== void 0 && !definition2.outputs?.some(
        (port2) => port2.name === definition2.preview && (["scalar", "vector2", "vector3", "field2d"].includes(port2.type) || isImageType(port2.type))
      ))
        fail6("Preview must name a scalar, vector, field or image output");
      const implementation = definition2.implementation;
      const nested = implementation?.kind === "composition";
      const primitive = implementation?.kind === "visual-primitive";
      const parameterSource = implementation?.kind === "parameter";
      object(
        implementation,
        primitive ? ["kind", "name", "frames"] : nested ? ["kind", "graph"] : parameterSource ? ["kind", "path"] : ["kind", "entry", "dependencies", "targets"],
        "implementation"
      );
      if (![
        "web-surface",
        "presentation-script",
        "scene-object",
        "parameter",
        "composition",
        "visual-primitive"
      ].includes(implementation.kind))
        fail6("Unknown presentation implementation");
      if ((primitive || parameterSource || implementation.kind === "scene-object") && value.version < 4)
        fail6("Scene objects and parameter sources require composition version 4");
      if (nested && value.version < 3) fail6("Nested graphs require composition version 3");
      if (definition2.description !== void 0 && typeof definition2.description !== "string")
        fail6("Expected a short component description");
      if (value.version === 1 && (implementation.kind !== "web-surface" || definition2.outputs?.length || definition2.inputs?.some?.((port2) => port2.type !== "analysis")))
        fail6("Typed presentation computation requires composition version 2");
      if (!nested && !parameterSource && !primitive) {
        projectFilePath(implementation.entry);
        if (!Array.isArray(implementation.targets) || !implementation.targets.length || implementation.targets.some((target) => !["browser", "webview"].includes(target)) || new Set(implementation.targets).size !== implementation.targets.length)
          fail6("Declare browser and/or webview targets");
        if (!implementation.dependencies || typeof implementation.dependencies !== "object" || Array.isArray(implementation.dependencies))
          fail6("Expected exact dependency versions");
        for (const [key, version2] of Object.entries(implementation.dependencies))
          if (!key || key.startsWith(".") || key.startsWith("/") || typeof version2 !== "string" || !/^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(version2))
            fail6("Visual dependencies require exact versions");
      }
      unique(definition2.inputs, "name", "visual inputs");
      for (const port2 of definition2.inputs) {
        object(port2, ["name", "type", "unit"], "visual input");
        if (port2.unit !== void 0 && typeof port2.unit !== "string")
          fail6("Expected a short port unit");
        if (!name2(port2.name) || !isPresentationType(port2.type)) fail6("Invalid presentation input");
        if (value.version < 4 && !["analysis", "scalar", "field2d"].includes(port2.type))
          fail6("This port type requires composition version 4");
      }
      unique(definition2.outputs ?? [], "name", "presentation outputs");
      for (const port2 of definition2.outputs ?? []) {
        object(port2, ["name", "type", "unit"], "presentation output");
        if (port2.unit !== void 0 && typeof port2.unit !== "string")
          fail6("Expected a short port unit");
        if (!name2(port2.name) || !isPresentationType(port2.type) || !nested && port2.type === "analysis")
          fail6("Invalid presentation output");
        if (value.version < 4 && !(nested ? ["analysis", "scalar", "field2d"] : ["scalar", "field2d"]).includes(port2.type))
          fail6("This port type requires composition version 4");
        if (implementation.kind === "presentation-script" && isResourceType(port2.type))
          fail6("Renderer resources belong to surfaces and scene objects");
      }
      if (value.version < 4 && implementation.kind === "web-surface" && definition2.outputs?.length)
        fail6("Web surfaces consume values; use a presentation script to produce them");
      if (parameterSource && (definition2.inputs.length || definition2.parameters.length || definition2.outputs?.length !== 1 || definition2.outputs[0].name !== "value" || definition2.outputs[0].type !== "scalar" || !Number.isFinite(projectParameterValue(graph, implementation.path))))
        fail6("A parameter source reads an existing project parameter and outputs its scalar value");
      if (implementation.kind === "scene-object" && !definition2.inputs.some((port2) => isResourceType(port2.type)))
        fail6("A scene object requires a renderer resource input");
      if (implementation.kind === "presentation-script" && !definition2.outputs?.length)
        fail6("A presentation script needs a named output");
      unique(definition2.parameters, "name", "visual parameters");
      for (const parameter2 of definition2.parameters) {
        object(parameter2, ["name", "label", "min", "max", "default"], "visual parameter");
        if (!name2(parameter2.name) || typeof parameter2.label !== "string" || !Number.isFinite(parameter2.min) || !Number.isFinite(parameter2.max) || parameter2.min >= parameter2.max || !finite(parameter2.default, parameter2.min, parameter2.max))
          fail6("Invalid visual parameter range");
      }
      if (!nested && !parameterSource && !primitive)
        prepareProjectModules(implementation.entry, files, implementation.dependencies);
      if (primitive) validateVisualPrimitive(definition2, files);
      definitions2.set(definition2.id, definition2);
    }
    const audioIds = new Set(graph.signal.nodes.map((node2) => node2.id));
    function validateGraph(body, owner) {
      if (owner) {
        object(body, ["nodes", "connections", "bindings", "groups"], "nested graph");
        unique(body.nodes, "id", "nested nodes");
        if (!Array.isArray(body.connections))
          fail6("Expected nested connections");
      }
      unique(body.groups ?? [], "id", "graph groups");
      for (const group of body.groups ?? []) {
        object(group, ["id", "label", "nodes"], "graph group");
        if (!name2(group.id) || typeof group.label !== "string" || !group.label.trim() || !Array.isArray(group.nodes) || group.nodes.length < 2 || new Set(group.nodes).size !== group.nodes.length || !group.nodes.every((id) => body.nodes.some((node2) => node2.id === id)))
          fail6("A group needs a name and at least two distinct nodes in the same graph");
      }
      const nodes = /* @__PURE__ */ new Map();
      for (const node2 of body.nodes) {
        object(
          node2,
          ["id", "definition", "label", "parameters", "position", "bounds"],
          "visual node"
        );
        if (!Number.isInteger(node2.id) || node2.id < 1 || node2.id > 4294967295 || !owner && audioIds.has(node2.id))
          fail6("Visual node IDs must be unique and distinct from audio nodes");
        const definition2 = definitions2.get(node2.definition);
        if (!definition2) fail6(`Unknown visual definition ${node2.definition}`);
        if (typeof node2.label !== "string" || !node2.label.trim())
          fail6("Invalid visual node label");
        object(
          node2.parameters,
          definition2.parameters.map((parameter2) => parameter2.name),
          "visual values"
        );
        for (const parameter2 of definition2.parameters)
          if (!finite(node2.parameters[parameter2.name], parameter2.min, parameter2.max))
            fail6(`Invalid visual value ${parameter2.name}`);
        if (!Array.isArray(node2.position) || node2.position.length !== 2 || node2.position.some((coordinate) => !finite(coordinate, -1e5, 1e5)))
          fail6("Invalid visual graph position");
        if (!isVisualSurface(definition2) && node2.bounds === void 0) {
          nodes.set(node2.id, node2);
          continue;
        }
        object(node2.bounds, ["x", "y", "width", "height"], "visual bounds");
        const { x, y, width, height } = node2.bounds;
        if (!finite(x, 0, 100) || !finite(y, 0, 100) || !finite(width, 1, 100) || !finite(height, 1, 100) || x + width > 100 || y + height > 100)
          fail6("Visual bounds must fit the Presenter (percent)");
        nodes.set(node2.id, node2);
      }
      const destinations = /* @__PURE__ */ new Set();
      for (const edge of body.connections) {
        object(edge, ["from", "output", "to", "input"], "visual connection");
        const source14 = nodes.get(edge.from);
        const output2 = source14 ? definitions2.get(source14.definition).outputs?.find((port2) => port2.name === edge.output) : owner && edge.from === 0 ? owner.inputs.find((port2) => port2.name === edge.output) : !owner && graph.signal.nodes.some((node3) => node3.id === edge.from && node3.type === "output") && edge.output === "analysis" ? { type: "analysis" } : null;
        if (!output2) fail6("Unknown presentation output (audio analysis is available on Output)");
        const node2 = nodes.get(edge.to), definition2 = definitions2.get(node2?.definition);
        const input = owner && edge.to === 0 ? owner.outputs?.find((port2) => port2.name === edge.input) : definition2?.inputs.find((port2) => port2.name === edge.input);
        if (!input) fail6("Unknown visual input");
        if (input.type !== output2.type)
          fail6(`Incompatible presentation ports: ${output2.type} to ${input.type}`);
        const key = `${edge.to}:${edge.input}`;
        if (destinations.has(key)) fail6("A visual input accepts one connection");
        destinations.add(key);
      }
      compositionOrder(body);
      if (owner) {
        if (!Array.isArray(body.bindings))
          fail6("Expected parameter bindings");
        const targets = /* @__PURE__ */ new Set();
        for (const binding of body.bindings) {
          object(binding, ["name", "to", "parameter"], "parameter binding");
          const exposed = owner.parameters.find((p) => p.name === binding.name);
          const target = definitions2.get(nodes.get(binding.to)?.definition)?.parameters.find((p) => p.name === binding.parameter);
          if (!exposed || !target || exposed.min < target.min || exposed.max > target.max)
            fail6("Parameter binding must target a compatible child parameter range");
          const key = `${binding.to}:${binding.parameter}`;
          if (targets.has(key)) fail6("A child parameter accepts one binding");
          targets.add(key);
        }
      }
    }
    for (const definition2 of definitions2.values())
      if (definition2.implementation.kind === "composition")
        validateGraph(definition2.implementation.graph, definition2);
    validateGraph(value, null);
    const depths = /* @__PURE__ */ new Map(), visiting = /* @__PURE__ */ new Set();
    const visit = (id) => {
      if (visiting.has(id)) fail6("Recursive composition definitions are not allowed");
      if (depths.has(id)) return depths.get(id);
      visiting.add(id);
      const definition2 = definitions2.get(id);
      const depth = definition2.implementation.kind === "composition" ? 1 + Math.max(
        0,
        ...definition2.implementation.graph.nodes.map((node2) => visit(node2.definition))
      ) : 0;
      visiting.delete(id);
      depths.set(id, depth);
      return depth;
    };
    for (const id of definitions2.keys()) visit(id);
    expandComposition(value, [...audioIds]);
    return clone2(value);
  }
  function compositionOrder(composition) {
    const remaining = new Set(composition.nodes.map((node2) => node2.id)), order = [];
    while (remaining.size) {
      const ready = [...remaining].filter(
        (id) => !composition.connections.some((edge) => edge.to === id && remaining.has(edge.from))
      );
      if (!ready.length) fail6("Presentation connections must be acyclic");
      for (const id of ready) {
        remaining.delete(id);
        order.push(id);
      }
    }
    return order;
  }
  var visualStarterSource = `export default function createVisual() {
  return {
    mount(element, api) {
      const canvas = document.createElement('canvas');
      canvas.style.cssText = 'width:100%;height:100%;display:block';
      element.append(canvas);
      const context = canvas.getContext('2d');
      let frame;
      function draw() {
        const ratio = Math.min(devicePixelRatio || 1, 2);
        const width = Math.max(1, Math.round(element.clientWidth * ratio));
        const height = Math.max(1, Math.round(element.clientHeight * ratio));
        if (canvas.width !== width || canvas.height !== height) {
          canvas.width = width; canvas.height = height;
        }
        const signal = api.input('signal');
        const level = signal?.rms ?? 0;
        const size = api.parameter('size');
        context.clearRect(0, 0, width, height);
        context.fillStyle = 'hsl(' + api.parameter('hue') + ' 65% 65%)';
        context.beginPath();
        context.arc(width / 2, height / 2,
          Math.min(width, height) * Math.min(0.45, (0.12 + level * 0.8) * size), 0, Math.PI * 2);
        context.fill();
        canvas.dataset.rms = String(level);
        frame = requestAnimationFrame(draw);
      }
      draw();
      return { dispose() { cancelAnimationFrame(frame); canvas.remove(); } };
    },
  };
}
`;
  function editComposition(composition, files, graph, command) {
    const next = clone2(composition), nextFiles = files.map((file) => ({ ...file }));
    const owner = command.scope && next.definitions.find((d) => d.id === command.scope);
    if (command.scope && owner?.implementation.kind !== "composition")
      fail6("Unknown composition edit scope");
    const body = owner ? owner.implementation.graph : next;
    if (command.operation === "component.wrap") {
      wrapComposition(next, body, command, graph.signal.nodes);
      return { composition: validateComposition(next, nextFiles, graph), files: nextFiles };
    }
    if (command.operation === "component.group") {
      const label2 = String(command.label ?? "").trim();
      let index = 1;
      while (body.groups?.some((group) => group.id === `group-${index}`)) index++;
      body.groups = [...body.groups ?? [], { id: `group-${index}`, label: label2, nodes: command.ids }];
      return { composition: validateComposition(next, nextFiles, graph), files: nextFiles };
    }
    if (command.operation === "component.ungroup") {
      if (!body.groups?.some((group) => group.id === command.group)) fail6("Unknown graph group");
      body.groups = body.groups.filter((group) => group.id !== command.group);
      return { composition: validateComposition(next, nextFiles, graph), files: nextFiles };
    }
    if (command.operation === "component.reference") {
      const parameter2 = [...graph.controls ?? [], ...graph.endpoints ?? []].find(
        (item) => item.path === command.path
      );
      if (!parameter2) fail6("Choose an existing project parameter");
      let definition3 = next.definitions.find(
        (item) => item.implementation.kind === "parameter" && item.implementation.path === command.path
      );
      if (!definition3) {
        const base = `reference-${command.path.split("/").filter(Boolean).join("-")}`.replace(/[^a-zA-Z0-9.-]/g, "-").slice(0, 55);
        let id = base, index = 2;
        while (next.definitions.some((item) => item.id === id)) id = `${base}-${index++}`;
        definition3 = {
          id,
          version: 1,
          label: parameter2.label || command.path,
          implementation: { kind: "parameter", path: command.path },
          inputs: [],
          outputs: [{ name: "value", type: "scalar" }],
          parameters: []
        };
        next.definitions.push(definition3);
      }
      next.version = 4;
      if (command.id !== void 0) {
        const node2 = body.nodes.find((node3) => node3.id === command.id);
        if (!node2 || next.definitions.find((item) => item.id === node2.definition)?.implementation.kind !== "parameter")
          fail6("Select a parameter reference to change its target");
        node2.definition = definition3.id;
        node2.label = definition3.label;
        return { composition: validateComposition(next, nextFiles, graph), files: nextFiles };
      }
      return editComposition(next, nextFiles, graph, {
        ...command,
        operation: "component.add",
        definitionId: definition3.id
      });
    }
    if (command.operation === "component.frames") {
      const definition3 = next.definitions.find((item) => item.id === command.definitionId);
      if (definition3?.implementation.kind !== "visual-primitive" || definition3.implementation.name !== "image-frames")
        fail6("Choose an Image frames definition");
      definition3.implementation.frames = clone2(command.frames);
      return { composition: validateComposition(next, nextFiles, graph), files: nextFiles };
    }
    let definition2;
    if (command.operation === "component.create") {
      let suffix = 1;
      while (next.definitions.some((item) => item.id === `visual-${suffix}`) || nextFiles.some((item) => item.path === `/nodes/visual-${suffix}.mjs`))
        suffix++;
      definition2 = {
        id: `visual-${suffix}`,
        version: 1,
        label: `Custom visual ${suffix}`,
        description: "Draws a circle that grows with the audio level. Edit its script to change the drawing.",
        implementation: {
          kind: "web-surface",
          entry: `/nodes/visual-${suffix}.mjs`,
          dependencies: {},
          targets: ["browser", "webview"]
        },
        inputs: [{ name: "signal", type: "analysis" }],
        parameters: [
          { name: "size", label: "Size", min: 0.1, max: 3, default: 1 },
          { name: "hue", label: "Hue", min: 0, max: 360, default: 195 }
        ]
      };
      next.definitions.push(definition2);
      nextFiles.push({
        path: definition2.implementation.entry,
        mediaType: "text/javascript",
        encoding: "utf8",
        content: visualStarterSource
      });
    } else if (command.operation === "component.define") {
      if (command.definition?.implementation?.kind === "presentation-script" || command.definition?.inputs?.some((port2) => port2.type !== "analysis"))
        next.version = Math.max(next.version, 2);
      if (command.definition?.implementation?.kind === "composition")
        next.version = Math.max(next.version, 3);
      if (["scene-object", "parameter", "visual-primitive"].includes(
        command.definition?.implementation?.kind
      ) || [...command.definition?.inputs ?? [], ...command.definition?.outputs ?? []].some(
        (port2) => ["vector2", "vector3"].includes(port2.type) || isImageType(port2.type) || isResourceType(port2.type)
      ) || command.definition?.implementation?.kind === "web-surface" && command.definition?.outputs?.length)
        next.version = 4;
      const index = next.definitions.findIndex((item) => item.id === command.definition?.id);
      if (index < 0) next.definitions.push(clone2(command.definition));
      else next.definitions[index] = clone2(command.definition);
      for (const file of command.files ?? []) {
        const index2 = nextFiles.findIndex((item) => item.path === file.path);
        if (index2 < 0) nextFiles.push(clone2(file));
        else nextFiles[index2] = clone2(file);
      }
    }
    if (command.operation === "component.add" || command.operation === "component.create") {
      definition2 ?? (definition2 = next.definitions.find((item) => item.id === command.definitionId));
      if (!definition2) {
        definition2 = visualPrimitives.find((item) => item.id === command.definitionId);
        if (!definition2) fail6("Unknown visual definition");
        definition2 = clone2(definition2);
        next.definitions.push(definition2);
        next.version = 4;
      }
      const ids = new Set([...graph.signal.nodes, ...body.nodes].map((node2) => node2.id));
      let id = 2147483648;
      while (ids.has(id) && id <= 4294967295) id++;
      const count = body.nodes.filter((node2) => node2.definition === definition2.id).length;
      body.nodes.push({
        id,
        definition: definition2.id,
        label: count ? `${definition2.label} (${count + 1})` : definition2.label,
        parameters: Object.fromEntries(
          definition2.parameters.map((parameter2) => [parameter2.name, parameter2.default])
        ),
        position: [command.x ?? 760, command.y ?? body.nodes.length * 170],
        ...isVisualSurface(definition2) ? { bounds: { x: body.nodes.length % 2 * 50, y: 0, width: 50, height: 100 } } : {}
      });
    } else if (command.operation === "component.remove") {
      if (!body.nodes.some((node2) => node2.id === command.id)) fail6("Unknown visual node");
      body.nodes = body.nodes.filter((node2) => node2.id !== command.id);
      if (body.groups)
        body.groups = body.groups.map((group) => ({ ...group, nodes: group.nodes.filter((id) => id !== command.id) })).filter((group) => group.nodes.length > 1);
      if (owner) body.bindings = body.bindings.filter((binding) => binding.to !== command.id);
      body.connections = body.connections.filter(
        (edge) => edge.to !== command.id && edge.from !== command.id
      );
    } else if (command.operation === "component.update") {
      const node2 = body.nodes.find((node3) => node3.id === command.id);
      if (!node2) fail6("Unknown visual node");
      object(command.changes, ["label", "parameters", "position", "bounds"], "visual edit");
      Object.assign(
        node2,
        clone2(command.changes),
        command.changes.parameters ? { parameters: { ...node2.parameters, ...command.changes.parameters } } : {}
      );
    } else if (command.operation === "component.connect" || command.operation === "component.disconnect") {
      const { from, output: output2, to, input } = command;
      const node2 = body.nodes.find((node3) => node3.id === to), definition3 = next.definitions.find((definition4) => definition4.id === node2?.definition);
      const ports = owner && to === 0 ? owner.outputs : definition3?.inputs;
      if (!ports?.some((port2) => port2.name === input)) fail6("Unknown visual input");
      body.connections = body.connections.filter((edge) => !(edge.to === to && edge.input === input));
      if (command.operation === "component.connect")
        body.connections.push({ from, output: output2, to, input });
    } else if (!["component.create", "component.add", "component.define"].includes(command.operation))
      fail6("Unknown component operation");
    const validatedFiles = validateProjectFiles(nextFiles);
    return { composition: validateComposition(next, validatedFiles, graph), files: validatedFiles };
  }
  function compositionPresentation(composition, files) {
    const prepared = composition.definitions.map((definition2) => ({
      ...definition2,
      sources: ["composition", "parameter", "visual-primitive"].includes(
        definition2.implementation.kind
      ) ? {} : prepareProjectModules(
        definition2.implementation.entry,
        files,
        definition2.implementation.dependencies
      )
    }));
    const byId = new Map(prepared.map((definition2) => [definition2.id, definition2]));
    const expanded = expandComposition(composition);
    return {
      visualDefinitions: prepared,
      presentationExecution: {
        nodes: expanded.nodes,
        connections: expanded.connections,
        compositeOutputs: expanded.compositeOutputs,
        compositeMembers: expanded.compositeMembers
      },
      componentNodes: expanded.objects.map((node2) => {
        const definition2 = byId.get(node2.definition);
        const inputs = node2.interface ? node2.inputs : definition2.inputs;
        const outputs = node2.interface ? node2.outputs : definition2.outputs ?? [];
        return {
          id: node2.id,
          localId: node2.localId,
          scope: node2.scope,
          ownerDefinition: node2.ownerDefinition,
          boundParameters: node2.boundParameters,
          type: definition2.id,
          ...definition2.implementation.name === "image-frames" ? { imageFrames: definition2.implementation.frames } : {},
          category: visualCategory(definition2),
          preview: visualPreviewPort(definition2)?.name ?? "",
          domain: "visual",
          label: node2.label,
          instance: node2.path,
          sourcePath: definition2.implementation.entry ?? "/composition.json",
          referencePath: definition2.implementation.kind === "parameter" ? definition2.implementation.path : "",
          implementationKind: node2.interface ? `interface-${node2.interface}` : definition2.implementation.kind,
          description: node2.interface ? "Named boundary of this reusable graph." : definition2.description ?? "",
          inputs: inputs.map((port2) => ({
            name: port2.name,
            signal: port2.type,
            unit: port2.unit ?? ""
          })),
          outputs: outputs.map((port2) => ({
            name: port2.name,
            signal: port2.type,
            unit: port2.unit ?? ""
          })),
          parameters: node2.interface ? [] : definition2.parameters.map((parameter2) => ({
            ...parameter2,
            default: node2.parameters[parameter2.name]
          })),
          position: node2.position,
          positionSpace: "world"
        };
      }),
      componentEdges: expanded.edges.map((edge) => {
        const source14 = expanded.objects.find((node2) => node2.id === edge.from);
        const outputs = source14?.interface ? source14.outputs : byId.get(source14?.definition)?.outputs;
        const type = outputs?.[edge.outputPort]?.type ?? "analysis";
        return { ...edge, reference: type === "analysis" || isResourceType(type) };
      }),
      componentGroups: expanded.groups,
      // Ownership is the definition's identity, not its implementation: a
      // project's image frames built on a library primitive belong to the project,
      // while a document's copy of a library primitive (validated to match it)
      // remains the library's.
      componentPalette: [...prepared, ...visualPrimitives.filter((item) => !byId.has(item.id))].map(
        (definition2) => ({
          type: definition2.id,
          label: definition2.label,
          origin: visualPrimitives.some((item) => item.id === definition2.id) ? "library" : "project",
          category: visualCategory(definition2),
          keywords: definition2.keywords ?? [],
          description: definition2.description ?? "",
          implementationKind: definition2.implementation.kind,
          sourcePath: definition2.implementation.entry ?? "",
          referencePath: definition2.implementation.kind === "parameter" ? definition2.implementation.path : "",
          kind: definition2.implementation.kind === "composition" ? "visual-graph" : "visual",
          inputs: definition2.inputs.length,
          outputs: definition2.outputs?.length ?? 0,
          input_ports: definition2.inputs.map((port2) => ({
            name: port2.name,
            signal: port2.type,
            unit: port2.unit ?? ""
          })),
          output_ports: (definition2.outputs ?? []).map((port2) => ({
            name: port2.name,
            signal: port2.type,
            unit: port2.unit ?? ""
          })),
          parameters: definition2.parameters.length
        })
      )
    };
  }

  // packages/manifold/live-project.js
  var HOST_FED_TYPES = /* @__PURE__ */ new Set(["control-input", "link-clock"]);
  var copy2 = (value) => structuredClone(value);
  var metadataEditToken = /* @__PURE__ */ Symbol("studio metadata edit");
  var deviceEditToken = /* @__PURE__ */ Symbol("Device source edit");
  function moveDeviceIdentities(project, moves) {
    if (!moves?.length) return project;
    const next = copy2(project);
    for (const instance of next.instances ?? []) for (const move of moves)
      if (instance.path === move.from || instance.path.startsWith(move.from + "/")) {
        instance.path = move.to + instance.path.slice(move.from.length);
        break;
      }
    for (const entry of [...next.endpoints ?? [], ...next.hostAssignments ?? []]) for (const move of moves) {
      const controlPath = (path) => path.replace(/^\/device\/[^/]+/, "").replaceAll("/processors/", "/");
      const from = controlPath(move.from);
      if (entry.path?.startsWith(from + "/")) {
        entry.path = controlPath(move.to) + entry.path.slice(from.length);
        break;
      }
    }
    return next;
  }
  var canonicalJSON = (text) => JSON.stringify(JSON.parse(text), (_key, value) => value && typeof value === "object" && !Array.isArray(value) ? Object.fromEntries(Object.entries(value).sort(([a2], [b]) => a2.localeCompare(b))) : value);
  var failure = (code, message) => {
    throw new GraphContractError(code, message);
  };
  var publicCatalog = Object.fromEntries(listPrimitives().map((primitive) => [primitive.type, {
    ...PORT_CATALOG[primitive.type],
    label: primitive.label,
    category: primitive.category,
    description: primitive.description,
    parameters: primitive.parameters ?? []
  }]));
  function freezePresentationMetadata(value) {
    if (value && typeof value === "object" && !Object.isFrozen(value)) {
      for (const child of Object.values(value)) freezePresentationMetadata(child);
      Object.freeze(value);
    }
    return value;
  }
  var frameCatalog = freezePresentationMetadata(copy2(publicCatalog));
  function validateView(view, project) {
    if (!Array.isArray(view)) failure("invalid-view", "Expected presentation components");
    const paths = new Set(project.endpoints?.map((entry) => entry.path)), ids = /* @__PURE__ */ new Set();
    const controls = new Set(project.controls?.map((entry) => entry.path));
    for (const component of view) {
      if (!component || typeof component.id !== "string" || !component.id || ids.has(component.id)) failure("invalid-view", "Component IDs must be unique strings");
      ids.add(component.id);
      if (component.style !== void 0 && (!["parameter", "control", "label", "curve"].includes(component.type) || !component.style || typeof component.style !== "object" || Array.isArray(component.style) || Object.entries(component.style).some(([key, value]) => !["accent", "background", "text"].includes(key) || typeof value !== "string" || !/^#[0-9a-f]{6}$/i.test(value)))) failure("invalid-view", "Style accepts accent, background and text as six-digit hex colors");
      if (component.height !== void 0 && (component.type !== "curve" || !Number.isFinite(component.height) || component.height < 64 || component.height > 320)) failure("invalid-view", "Curve height must be 64\u2013320 pixels");
      if (component.fontSize !== void 0 && (component.type !== "label" || !Number.isFinite(component.fontSize) || component.fontSize < 10 || component.fontSize > 32)) failure("invalid-view", "Label fontSize must be 10\u201332 pixels");
      for (const field2 of ["label", "path", "base", "unit", "group"]) if (component[field2] !== void 0 && typeof component[field2] !== "string") failure("invalid-view", `${field2} must be a string`);
      if (!["parameter", "control", "label", "filter-response", "keyboard", "curve"].includes(component.type)) failure("invalid-view", `Unknown component ${component.type}`);
      if (component.type === "curve" && (!Array.isArray(component.points) || component.points.some((p) => !Array.isArray(p) || p.length !== 2 || p.some((v) => !Number.isFinite(v) || v < 0 || v > 1)) || !/^#[0-9a-f]{6}$/i.test(component.color ?? "#a78bfa"))) failure("invalid-view", "Curve requires up to 1024 normalized points and a hex color");
      if (component.type === "control" && !controls.has(component.path)) failure("invalid-view", `Missing control ${component.path}`);
      if (component.type === "parameter" && !paths.has(component.path)) failure("invalid-view", `Missing endpoint ${component.path}`);
      if (component.type === "filter-response" && !["type", "cutoff", "resonance"].every((name3) => paths.has(`${component.base ?? "/plugin/params"}/${name3}`))) failure("invalid-view", "Filter response requires mode, cutoff and resonance endpoints");
      if (component.type === "keyboard" && (!Number.isInteger(component.firstNote ?? 48) || (component.firstNote ?? 48) < 0 || !Number.isInteger(component.noteCount ?? 25) || (component.noteCount ?? 25) < 1 || (component.noteCount ?? 25) > 49 || (component.firstNote ?? 48) + (component.noteCount ?? 25) > 128)) failure("invalid-view", "Keyboard range must contain 1\u201349 valid MIDI notes");
      if (component.choices !== void 0 && (!Array.isArray(component.choices) || component.choices.some((choice) => typeof choice !== "string"))) failure("invalid-view", "Choices must be strings");
      if (component.type === "parameter" && component.choices && component.choiceValues === void 0) {
        const endpoint = project.endpoints?.find((entry) => entry.path === component.path);
        const node2 = project.signal.nodes.find((entry) => entry.id === endpoint?.nodeId);
        const parameter2 = publicCatalog[node2?.type]?.parameters.find((entry) => entry.id === endpoint?.id);
        if (parameter2?.choiceValues && JSON.stringify(component.choices) === JSON.stringify(parameter2.choices))
          component.choiceValues = [...parameter2.choiceValues];
      }
      if (component.choiceValues !== void 0 && (!Array.isArray(component.choiceValues) || component.choiceValues.length !== component.choices?.length || component.choiceValues.some((value) => !Number.isFinite(value)) || new Set(component.choiceValues).size !== component.choiceValues.length)) failure("invalid-view", "Choice values must be distinct numbers matching the labels");
    }
    return view;
  }
  function retainUnchangedTargets(previous, accepted, next) {
    const oldNames = new Map((previous.instances ?? []).map((e) => [e.path, e.nodeId]));
    const oldNamedIds = new Set(oldNames.values());
    const newNames = new Map((next.project.instances ?? []).map((e) => [e.nodeId, e.path]));
    const oldNodes = new Map(previous.signal.nodes.map((n) => [n.id, n.type]));
    const key = (p) => p.nodeId + ":" + p.id;
    const authoredTargets = new Map(previous.signal.initialParameters.map((p) => [key(p), p]));
    const liveTargets = new Map(accepted.signal.initialParameters.map((p) => [key(p), p]));
    const oldEndpoints = new Map((previous.endpoints ?? []).map((p) => [key(p), p]));
    const newEndpoints = new Map((next.project.endpoints ?? []).map((p) => [key(p), p]));
    const byNode = /* @__PURE__ */ new Map();
    for (const p of next.project.signal.initialParameters) {
      if (!byNode.has(p.nodeId)) byNode.set(p.nodeId, []);
      byNode.get(p.nodeId).push(p);
    }
    const previousId = (node2) => {
      const oldId = newNames.has(node2.id) ? oldNames.get(newNames.get(node2.id)) : oldNamedIds.has(node2.id) ? void 0 : node2.id;
      return oldId !== void 0 && oldNodes.get(oldId) === node2.type ? oldId : void 0;
    };
    for (const node2 of next.project.signal.nodes) {
      const oldId = previousId(node2);
      if (oldId === void 0) continue;
      for (const parameter2 of byNode.get(node2.id) ?? []) {
        const oldKey = oldId + ":" + parameter2.id;
        const authored = authoredTargets.get(oldKey);
        const live = liveTargets.get(oldKey);
        const before = oldEndpoints.get(oldKey);
        const after = newEndpoints.get(key(parameter2));
        const compatibleRange = before?.min === after?.min && before?.max === after?.max || before && after && after.min <= before.min && after.max >= before.max;
        if (authored && live && live.value !== parameter2.value && authored.value === parameter2.value && compatibleRange) {
          next.graph.setParameter(next.graph.find(node2.id), parameter2.id, live.value);
        }
      }
    }
    next.project = next.graph.toProject();
    const authoredAssets = new Set((previous.assets ?? []).map((asset) => asset.nodeId));
    const carried = (accepted.assets ?? []).filter((asset) => !authoredAssets.has(asset.nodeId)).flatMap((asset) => {
      const node2 = next.project.signal.nodes.find((candidate) => previousId(candidate) === asset.nodeId);
      return node2 && !(next.project.assets ?? []).some((existing) => existing.nodeId === node2.id) ? [{ ...asset, nodeId: node2.id }] : [];
    });
    if (carried.length) {
      next.graph = GraphWorkspace.fromProject({ ...next.project, assets: [...next.project.assets ?? [], ...carried] });
      next.project = next.graph.toProject();
    }
    for (const control of next.project.controls ?? []) {
      const before = previous.controls?.find((c) => c.path === control.path);
      const live = accepted.controls?.find((c) => c.path === control.path);
      if (before && live && before.value === control.value && before.min === control.min && before.max === control.max && before.discrete === control.discrete)
        next.graph.setControl(control.path, live.value);
    }
    next.project = next.graph.toProject();
  }
  function structure(project) {
    const value = copy2(project);
    delete value.signal.initialParameters;
    for (const control of value.controls ?? []) delete control.value;
    return JSON.stringify(value);
  }
  function reconcileProject(result, previous) {
    if (result.reconcile) {
      const draft = result.graph.fork();
      const outcome = result.reconcile(draft, copy2(previous));
      if (outcome?.then) failure("invalid-control", "Graph reconciliation must be synchronous");
      result.graph = GraphWorkspace.fromProject(draft.toProject());
      result.project = result.graph.toProject();
      validateView(result.view, result.project);
    }
  }
  function withHeldNotes(frame, snapshot) {
    const held = (snapshot?.heldNotes ?? []).map((item) => item.note);
    if (!held.length) return frame;
    return frame.map((component) => component.type === "keyboard" ? { ...component, activeNotes: [.../* @__PURE__ */ new Set([...component.activeNotes ?? [], ...held])] } : component);
  }
  function paintFrame(paint, snapshot, view) {
    return withHeldNotes(paintComponents(paint, snapshot, view), snapshot);
  }
  function paintComponents(paint, snapshot, view) {
    if (!paint) return copy2(view);
    const frame = [], add = (component) => frame.push(component);
    const result = paint(Object.freeze({
      parameter: (path, options = {}) => add({ ...options, id: options.id ?? path, type: "parameter", path }),
      control: (path, options = {}) => add({ ...options, id: options.id ?? path, type: "control", path }),
      label: (text, id = `label-${frame.length}`, options = {}) => add({ ...options, id, type: "label", label: String(text) }),
      keyboard: (options = {}) => add({ ...options, id: options.id ?? "keyboard", type: "keyboard" }),
      curve: (options) => add({ ...options, type: "curve" }),
      filterResponse: (base = "/plugin/params", id = "response") => add({ id, type: "filter-response", base })
    }), snapshot);
    if (result?.then) failure("invalid-view", "Immediate paint must be synchronous");
    for (const component of view) {
      if (component.group?.startsWith("Module \xB7 ") && !frame.some((item) => item.path === component.path)) frame.push(component);
    }
    return validateView(frame, snapshot.graph);
  }
  function jsonState(value) {
    const serialized = JSON.stringify(value, (_key, entry) => {
      if (typeof entry === "number" && !Number.isFinite(entry) || ["function", "undefined", "symbol", "bigint"].includes(typeof entry)) failure("invalid-event-state", "Controller state must be finite JSON");
      return entry;
    });
    if (!serialized) failure("invalid-event-state", "Controller state must be serializable");
    return JSON.parse(serialized);
  }
  function networkSettings(value) {
    if (value === null) return null;
    const config = jsonState(value);
    if (!config || Array.isArray(config) || Object.keys(config).some((key) => !["tcp", "udp", "osc", "oscQuery", "link"].includes(key))) failure("invalid-network", "Unknown network setting");
    for (const key of ["tcp", "udp", "osc", "oscQuery"]) if (config[key] !== void 0 && (typeof config[key] !== "string" || config[key].length > 128)) failure("invalid-network", "Expected an IP:port address");
    if (config.link !== void 0) {
      if (!config.link || Array.isArray(config.link) || typeof config.link !== "object") failure("invalid-network", "Expected Link settings");
      const allowed = ["enabled", "tempoSync", "startStopSync", "playing", "tempo", "quantum"];
      for (const [key, value2] of Object.entries(config.link)) {
        if (!allowed.includes(key)) failure("invalid-network", "Unknown Link setting");
        if (["tempo", "quantum"].includes(key)) {
          const [min, max] = key === "tempo" ? [20, 300] : [0.25, 64];
          if (!Number.isFinite(value2) || value2 < min || value2 > max) failure("invalid-network", "Invalid Link " + key);
        } else if (typeof value2 !== "boolean") failure("invalid-network", "Expected boolean Link setting");
      }
    }
    return config;
  }
  function evaluateProjectSource(source14, { previous } = {}) {
    if (typeof source14 !== "string") failure("invalid-source", "Expected project source text");
    const authoredDevice = evaluateSource(source14, {
      "manifold": Object.freeze({ ...creative_exports }),
      "@shamanicarts/manifold": Object.freeze({ ...creative_exports }),
      "manifold/creative-graph": Object.freeze({ ...creative_graph_exports }),
      "@shamanicarts/manifold/creative-graph": Object.freeze({ ...creative_graph_exports }),
      "manifold/graph": Object.freeze({ ...graph_exports }),
      "@shamanicarts/manifold/graph": Object.freeze({ ...graph_exports }),
      "manifold/primitives": Object.freeze({ ...primitives_exports }),
      "@shamanicarts/manifold/primitives": Object.freeze({ ...primitives_exports }),
      "manifold/host-services": Object.freeze({ defineNetwork }),
      "@shamanicarts/manifold/host-services": Object.freeze({ defineNetwork }),
      "manifold/studio-graph": Object.freeze({ applyStudioGraph }),
      "@shamanicarts/manifold/studio-graph": Object.freeze({ applyStudioGraph }),
      "manifold/examples/main-voice-control": Object.freeze({ chooseMainVoice }),
      "@shamanicarts/manifold/examples/main-voice-control": Object.freeze({ chooseMainVoice }),
      "manifold/examples/oscillator-preview": Object.freeze({ oscillatorPreviewCurves }),
      "@shamanicarts/manifold/examples/oscillator-preview": Object.freeze({ oscillatorPreviewCurves })
    }, graph_exports, failure);
    const result = isDevice(authoredDevice) ? lowerDevice(authoredDevice, { previous }) : authoredDevice;
    const graph = result?.graph instanceof GraphWorkspace ? result.graph : GraphWorkspace.fromProject(result?.graph);
    const project = graph.toProject();
    audioGraphPresentation(result.editorGraph?.audioGraphs, project, publicCatalog, result.editorGraph?.layout ?? []);
    const view = copy2(result.view ?? []);
    for (const module of result.editorGraph?.modules ?? []) {
      for (const parameter2 of module.definition.parameters ?? []) {
        const path = `${module.path}/${parameter2.name}`;
        if (!view.some((component) => component.path === path)) view.push({
          id: path,
          type: "parameter",
          path,
          label: parameter2.label ?? parameter2.name,
          group: `Module \xB7 ${module.definition.label}`,
          ...parameter2.style ? { style: copy2(parameter2.style) } : {}
        });
      }
    }
    validateView(view, project);
    if (result.paint !== void 0 && typeof result.paint !== "function") failure("invalid-view", "paint must be a function");
    if (result.onControl !== void 0 && typeof result.onControl !== "function") failure("invalid-control", "onControl must be a function");
    if (result.reconcile !== void 0 && typeof result.reconcile !== "function") failure("invalid-control", "reconcile must be a function");
    if (result.onEvent !== void 0 && typeof result.onEvent !== "function") failure("invalid-event", "onEvent must be a function");
    if (result.onEvent && (typeof result.eventStateSchema !== "string" || !result.eventStateSchema)) failure("invalid-event", "An event controller requires eventStateSchema");
    if (result.onNetwork !== void 0 && typeof result.onNetwork !== "function") failure("invalid-network", "onNetwork must be a function");
    const declaration = unpackNetwork(result.network);
    if (declaration && result.onNetwork !== void 0) failure("invalid-network", "Register the handler with network.onEvent only");
    const network = networkSettings(declaration ? declaration.settings : result.network ?? null);
    return { webView: validateWebView(result.webView), editorGraph: result.editorGraph ?? null, network, onNetwork: declaration ? declaration.handler : result.onNetwork ?? null, reconcile: result.reconcile ?? null, onEvent: result.onEvent ?? null, eventStateSchema: result.eventStateSchema ?? null, eventState: jsonState(result.eventState ?? null), graph, project, view, paint: result.paint ?? null, onControl: result.onControl ?? null };
  }
  function observationStructure(presentation) {
    const execution = presentation.presentationExecution;
    return JSON.stringify({
      nodes: execution.nodes.map(({ id, path, definition: definition2 }) => ({ id, path, definition: definition2 })),
      connections: execution.connections,
      compositeOutputs: execution.compositeOutputs,
      compositeMembers: execution.compositeMembers,
      definitions: presentation.visualDefinitions.filter((d) => d.implementation.kind !== "composition").map(({ id, implementation, sources, inputs, outputs, preview }) => ({ id, implementation, sources, inputs, outputs, preview }))
    });
  }
  var _onEvent, _eventState, _eventStateSchema, _deviceMidi, _network, _onNetwork, _declaredNetwork, _lastLink, _webView, _editorGraph, _files, _composition, _visualPresentation, _sourceIndex, _observationRevision, _observationStructure, _host, _graph2, _source, _view, _paint, _onControl, _authored, _revision3, _tail, _listeners, _history, _redo, _label, _events, _LiveProjectRuntime_instances, routeNetworkEvent_fn, emit_fn, restoreProject_fn, capture_fn, remember_fn, setParameters_fn, fileManifest_fn, adoptPresentation_fn, acceptComposition_fn, apply_fn;
  var LiveProjectRuntime = class {
    constructor(host, source14, saved = null) {
      __privateAdd(this, _LiveProjectRuntime_instances);
      __privateAdd(this, _onEvent);
      __privateAdd(this, _eventState);
      __privateAdd(this, _eventStateSchema);
      __privateAdd(this, _deviceMidi, new DeviceMidiInput());
      __privateAdd(this, _network);
      __privateAdd(this, _onNetwork);
      __privateAdd(this, _declaredNetwork);
      __privateAdd(this, _lastLink, null);
      __privateAdd(this, _webView);
      __privateAdd(this, _editorGraph);
      __privateAdd(this, _files, []);
      __privateAdd(this, _composition, emptyComposition());
      __privateAdd(this, _visualPresentation);
      __privateAdd(this, _sourceIndex);
      __privateAdd(this, _observationRevision, 0);
      __privateAdd(this, _observationStructure);
      __privateAdd(this, _host);
      __privateAdd(this, _graph2);
      __privateAdd(this, _source);
      __privateAdd(this, _view);
      __privateAdd(this, _paint);
      __privateAdd(this, _onControl);
      __privateAdd(this, _authored);
      __privateAdd(this, _revision3, 0);
      __privateAdd(this, _tail, Promise.resolve());
      __privateAdd(this, _listeners, /* @__PURE__ */ new Set());
      __privateAdd(this, _history, []);
      __privateAdd(this, _redo, []);
      __privateAdd(this, _label, null);
      __privateAdd(this, _events, []);
      __privateSet(this, _host, host);
      const result = evaluateProjectSource(source14, { previous: saved?.graph });
      __privateSet(this, _webView, result.webView);
      __privateSet(this, _editorGraph, result.editorGraph);
      __privateSet(this, _authored, result.project);
      if (saved) {
        result.graph = GraphWorkspace.fromProject(saved.graph);
        result.project = result.graph.toProject();
        reconcileProject(result, saved.graph);
      }
      __privateSet(this, _graph2, result.graph);
      __privateSet(this, _source, source14);
      __privateSet(this, _view, validateView(saved?.view ? copy2(saved.view) : result.view, this.project));
      __privateSet(this, _files, validateProjectFiles(saved?.files ?? []));
      __privateSet(this, _composition, validateComposition(saved?.composition, __privateGet(this, _files), this.project));
      __privateSet(this, _visualPresentation, compositionPresentation(__privateGet(this, _composition), __privateGet(this, _files)));
      __privateSet(this, _observationStructure, observationStructure(__privateGet(this, _visualPresentation)));
      if (host) __privateSet(this, _host, {
        ...Object.fromEntries(["setParameter", "setParameterBatch", "readPublishedParameters", "sendEvent"].filter((key) => typeof host[key] === "function").map((key) => [key, host[key].bind(host)])),
        get ready() {
          return host.ready;
        },
        get diagnostics() {
          return host.diagnostics;
        },
        ...host.replaceGraph ? { replaceGraph: (graph, metadata) => host.replaceGraph(graph, { files: __privateGet(this, _files), composition: __privateGet(this, _composition), ...metadata }) } : {},
        ...host.updateMetadata ? { updateMetadata: (graph, metadata) => host.updateMetadata(graph, { files: __privateGet(this, _files), composition: __privateGet(this, _composition), ...metadata }) } : {}
      });
      __privateSet(this, _paint, result.paint);
      __privateSet(this, _onControl, result.onControl);
      __privateSet(this, _network, result.network);
      __privateSet(this, _declaredNetwork, result.network);
      __privateSet(this, _onNetwork, result.onNetwork);
      __privateSet(this, _onEvent, result.onEvent);
      __privateSet(this, _eventStateSchema, result.eventStateSchema);
      if (saved?.network && result.network) __privateSet(this, _network, networkSettings(saved.network));
      __privateSet(this, _eventState, jsonState(saved?.eventStateSchema === result.eventStateSchema && saved?.eventState !== void 0 ? saved.eventState : result.eventState));
      this.frame();
    }
    subscribe(listener) {
      __privateGet(this, _listeners).add(listener);
      return () => __privateGet(this, _listeners).delete(listener);
    }
    get project() {
      return __privateGet(this, _graph2).toProject();
    }
    get source() {
      return __privateGet(this, _source);
    }
    get revision() {
      return __privateGet(this, _revision3);
    }
    snapshot() {
      const graph = this.project;
      const audio2 = __privateGet(this, _editorGraph)?.deviceHierarchy ? devicePresentation(__privateGet(this, _editorGraph), graph, publicCatalog) : audioGraphPresentation(__privateGet(this, _editorGraph)?.audioGraphs, graph, publicCatalog, __privateGet(this, _editorGraph)?.layout ?? []);
      for (const node2 of audio2.audioNodes) if (node2.sourceLinks) node2.sourceLinks = node2.sourceLinks.map((link) => link.declarationPath ? nodeDeclaration(__privateGet(this, _source), node2, graph, link.declarationPath) : link);
      const key = JSON.stringify([graph.signal.nodes.map((n) => [n.id, n.type]), graph.instances]);
      if (!__privateGet(this, _sourceIndex) || __privateGet(this, _sourceIndex).source !== __privateGet(this, _source) || __privateGet(this, _sourceIndex).visual !== __privateGet(this, _visualPresentation) || __privateGet(this, _sourceIndex).key !== key) {
        __privateSet(this, _sourceIndex, {
          source: __privateGet(this, _source),
          visual: __privateGet(this, _visualPresentation),
          key,
          links: describeNodeSources(__privateGet(this, _source), graph, __privateGet(this, _composition), __privateGet(this, _visualPresentation).visualDefinitions)
        });
      }
      return copy2({
        revision: __privateGet(this, _revision3),
        observationRevision: __privateGet(this, _observationRevision),
        source: __privateGet(this, _source),
        graph,
        ...audio2,
        nodeSources: { ...__privateGet(this, _sourceIndex).links, ...Object.fromEntries(audio2.audioNodes.filter((n) => n.sourceLinks).map((n) => [n.id, n.sourceLinks])) },
        webView: __privateGet(this, _webView),
        editorGraph: __privateGet(this, _editorGraph),
        composition: __privateGet(this, _composition),
        ...__privateGet(this, _visualPresentation),
        componentReferences: __privateGet(this, _visualPresentation).componentNodes.filter((node2) => node2.referencePath).flatMap((node2) => {
          const endpoint = graph.endpoints?.find((parameter2) => parameter2.path === node2.referencePath);
          const source14 = audio2.audioNodes.find((item) => item.id === endpoint?.nodeId);
          const label2 = source14?.parameters.find((parameter2) => parameter2.path === node2.referencePath)?.label;
          return source14 ? [{ from: source14.id, to: node2.id, label: label2 || node2.referencePath, path: node2.referencePath }] : [];
        }),
        componentEdges: __privateGet(this, _visualPresentation).componentEdges.map((edge) => edge.from === graph.signal.nodes.find((n) => n.type === "output")?.id && graph.signal.io ? { ...edge, from: audio2.audioNodes.find((n) => n.instance === `/@outputs/${graph.signal.io.outputs[0]?.id}`)?.id ?? edge.from } : edge),
        files: __privateMethod(this, _LiveProjectRuntime_instances, fileManifest_fn).call(this),
        network: __privateGet(this, _network),
        view: __privateGet(this, _view),
        eventState: copy2(__privateGet(this, _eventState)),
        eventStateSchema: __privateGet(this, _eventStateSchema),
        heldNotes: __privateGet(this, _deviceMidi).held(),
        midiActivity: __privateGet(this, _deviceMidi).events,
        history: __privateGet(this, _events),
        undoDepth: __privateGet(this, _history).length,
        redoDepth: __privateGet(this, _redo).length,
        undoLabel: __privateGet(this, _history).at(-1)?.label ?? null,
        redoLabel: __privateGet(this, _redo).at(-1)?.label ?? null,
        running: Boolean(__privateGet(this, _host)?.ready),
        diagnostics: __privateGet(this, _host)?.diagnostics ?? null
      });
    }
    /** JS-authored immediate declarations, evaluated outside audio processing. */
    frame() {
      return paintFrame(__privateGet(this, _paint), this.snapshot(), __privateGet(this, _view));
    }
    /** A renderer can reuse the accepted snapshot delivered by subscribe().
     * Paint and host status remain live; no file/source copy is needed per frame.
     * Treat the supplied snapshot and the returned shared document as read-only.
     * With no argument, callers retain the existing detached-snapshot contract. */
    presentation(accepted) {
      const state = accepted ? { ...accepted, running: Boolean(__privateGet(this, _host)?.ready), diagnostics: __privateGet(this, _host)?.diagnostics ?? null } : this.snapshot();
      const types2 = new Map(state.graph.signal.nodes.map((node2) => [node2.id, configuredWorkspaceType(node2)]));
      return { ...state, catalog: accepted ? frameCatalog : copy2(publicCatalog), components: paintFrame(__privateGet(this, _paint), state, __privateGet(this, _view)), parameters: [
        ...(state.graph.endpoints ?? []).map((endpoint) => ({
          ...endpoint,
          discrete: types2.get(endpoint.nodeId)?.parameters.find((p) => p.id === endpoint.id)?.discrete ?? false,
          value: state.graph.signal.initialParameters.find((p) => p.nodeId === endpoint.nodeId && p.id === endpoint.id)?.value
        })),
        ...(state.graph.controls ?? []).map((control) => ({ ...control, operation: "control.set" }))
      ] };
    }
    request(request) {
      const apply = () => __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, request);
      const result = __privateGet(this, _tail).then(apply);
      __privateSet(this, _tail, result.catch(() => {
      }));
      return result;
    }
    save() {
      return {
        format: "manifold.live-project",
        version: 1,
        source: __privateGet(this, _source),
        files: __privateGet(this, _files).map((file) => ({ ...file })),
        composition: copy2(__privateGet(this, _composition)),
        graph: this.project,
        ...__privateGet(this, _network) ? { network: copy2(__privateGet(this, _network)) } : {},
        view: copy2(__privateGet(this, _view)),
        eventState: copy2(__privateGet(this, _eventState)),
        eventStateSchema: __privateGet(this, _eventStateSchema)
      };
    }
    /** Host automation/readback updates accepted targets without a second DSP bank. */
    adoptPublishedParameters(edits) {
      for (const edit of edits) __privateGet(this, _graph2).setParameter(__privateGet(this, _graph2).find(edit.nodeId), edit.id, edit.value);
      if (edits.length) for (const listener of __privateGet(this, _listeners)) {
        try {
          listener(this.snapshot());
        } catch (error) {
          console.error("Project view listener failed", error);
        }
      }
      return this.project;
    }
  };
  _onEvent = new WeakMap();
  _eventState = new WeakMap();
  _eventStateSchema = new WeakMap();
  _deviceMidi = new WeakMap();
  _network = new WeakMap();
  _onNetwork = new WeakMap();
  _declaredNetwork = new WeakMap();
  _lastLink = new WeakMap();
  _webView = new WeakMap();
  _editorGraph = new WeakMap();
  _files = new WeakMap();
  _composition = new WeakMap();
  _visualPresentation = new WeakMap();
  _sourceIndex = new WeakMap();
  _observationRevision = new WeakMap();
  _observationStructure = new WeakMap();
  _host = new WeakMap();
  _graph2 = new WeakMap();
  _source = new WeakMap();
  _view = new WeakMap();
  _paint = new WeakMap();
  _onControl = new WeakMap();
  _authored = new WeakMap();
  _revision3 = new WeakMap();
  _tail = new WeakMap();
  _listeners = new WeakMap();
  _history = new WeakMap();
  _redo = new WeakMap();
  _label = new WeakMap();
  _events = new WeakMap();
  _LiveProjectRuntime_instances = new WeakSet();
  routeNetworkEvent_fn = async function(event) {
    if (!__privateGet(this, _host)?.ready || !__privateGet(this, _host).sendEvent || !event) return 0;
    const project = this.project;
    const send = (nodeId2, index, value2) => __privateGet(this, _host).sendEvent(encodeMidiEvent(nodeId2, { type: "control", index, value: value2 }));
    let routed = 0;
    if (event.type === "link" && event.state) {
      const state = event.state;
      const now = performance.now();
      const clocks = project.signal.nodes.filter((node3) => node3.type === "link-clock");
      if (!clocks.length) return 0;
      const nodes = clocks.map((node3) => node3.id).join(",");
      const previous = __privateGet(this, _lastLink)?.nodes === nodes ? __privateGet(this, _lastLink) : { nodes };
      const next = { ...previous };
      const sends = [];
      for (const [index, key, value2] of [[0, "tempo", state.tempo], [2, "playing", state.playing ? 1 : 0], [3, "quantum", state.quantum]])
        if (Number.isFinite(value2) && previous[key] !== value2) {
          sends.push([index, value2]);
          next[key] = value2;
        }
      if (Number.isFinite(state.beat) && now - (previous.beatAt ?? -Infinity) >= 250) {
        sends.push([1, state.beat]);
        next.beatAt = now;
      }
      if (!sends.length) return 0;
      for (const node3 of clocks) for (const [index, value2] of sends) {
        await send(node3.id, index, value2);
        routed++;
      }
      __privateSet(this, _lastLink, next);
      return routed;
    }
    const path = event.type === "osc" ? event.path : event.message?.path;
    const value = event.type === "osc" ? event.args?.[0] : event.message?.value;
    if (typeof path !== "string" || !Number.isFinite(value)) return 0;
    const nodeId = project.instances?.find((item) => item.path === path)?.nodeId;
    const node2 = project.signal.nodes.find((item) => item.id === nodeId);
    if (node2?.type !== "control-input") return 0;
    await send(node2.id, 0, value);
    return 1;
  };
  emit_fn = function(event) {
    __privateGet(this, _events).push({ ...event, revision: __privateGet(this, _revision3), at: (/* @__PURE__ */ new Date()).toISOString() });
    if (__privateGet(this, _events).length > 100) __privateGet(this, _events).shift();
    for (const listener of __privateGet(this, _listeners)) {
      try {
        listener(this.snapshot());
      } catch (error) {
        console.error("Project view listener failed", error);
      }
    }
  };
  restoreProject_fn = async function(previous) {
    const result = evaluateProjectSource(previous.source);
    const graph = GraphWorkspace.fromProject(previous.graph);
    const now = this.project;
    for (const endpoint of previous.graph.endpoints ?? []) {
      const live = now.endpoints?.find((entry) => entry.path === endpoint.path);
      const value = live && now.signal.initialParameters.find((p) => p.nodeId === live.nodeId && p.id === live.id)?.value;
      if (value !== void 0) try {
        graph.setParameter(graph.find(endpoint.nodeId), endpoint.id, value);
      } catch {
      }
    }
    const restoredAssignments = graph.listHostAssignments();
    graph.reserveHostSlots(__privateGet(this, _graph2).listHostAssignments().filter((entry) => !restoredAssignments.some((previous2) => previous2.slot === entry.slot || entry.path !== void 0 && previous2.path === entry.path)));
    const visualPresentation = compositionPresentation(previous.composition, previous.files);
    const filesOnly = previous.source === __privateGet(this, _source) && JSON.stringify(graph.toProject()) === JSON.stringify(now) && JSON.stringify(previous.view) === JSON.stringify(__privateGet(this, _view)) && JSON.stringify(previous.network) === JSON.stringify(__privateGet(this, _network));
    if (__privateGet(this, _host)?.ready && (!filesOnly || __privateGet(this, _host).updateMetadata)) {
      const publish = filesOnly && __privateGet(this, _host).updateMetadata ? __privateGet(this, _host).updateMetadata : __privateGet(this, _host).replaceGraph;
      if (await publish(graph.toProject(), { source: previous.source, files: previous.files, composition: previous.composition, view: previous.view, eventState: previous.eventState, eventStateSchema: previous.eventStateSchema, ...previous.network ? { network: previous.network } : {} }) === false) failure("host-rejected", "Audio host rejected undo");
    }
    __privateSet(this, _graph2, graph);
    __privateSet(this, _source, previous.source);
    __privateSet(this, _files, previous.files);
    __privateSet(this, _view, previous.view);
    __privateSet(this, _paint, result.paint);
    __privateSet(this, _webView, result.webView);
    __privateSet(this, _editorGraph, result.editorGraph);
    __privateSet(this, _composition, previous.composition);
    __privateMethod(this, _LiveProjectRuntime_instances, adoptPresentation_fn).call(this, visualPresentation);
    __privateSet(this, _onControl, result.onControl);
    __privateSet(this, _network, previous.network ?? result.network);
    __privateSet(this, _declaredNetwork, result.network);
    __privateSet(this, _onNetwork, result.onNetwork);
    __privateSet(this, _onEvent, result.onEvent);
    __privateSet(this, _eventStateSchema, previous.eventStateSchema);
    __privateSet(this, _eventState, copy2(previous.eventState));
    __privateSet(this, _authored, previous.authored);
  };
  capture_fn = function(label2) {
    return { kind: "project", label: label2, source: __privateGet(this, _source), graph: this.project, files: __privateGet(this, _files), composition: copy2(__privateGet(this, _composition)), view: copy2(__privateGet(this, _view)), network: copy2(__privateGet(this, _network)), authored: __privateGet(this, _authored), eventState: copy2(__privateGet(this, _eventState)), eventStateSchema: __privateGet(this, _eventStateSchema) };
  };
  // One history, limited by memory rather than a count. A new entry ends redo.
  remember_fn = function() {
    __privateGet(this, _history).push(__privateMethod(this, _LiveProjectRuntime_instances, capture_fn).call(this, __privateGet(this, _label)));
    __privateSet(this, _redo, []);
  };
  setParameters_fn = async function(edits, skipStale = false) {
    const project = this.project, candidate = __privateGet(this, _graph2).fork(), resolved = [], moved = [];
    for (const edit of edits) {
      const endpoint = project.endpoints?.find((entry) => entry.path === edit.path);
      if (!endpoint) {
        if (skipStale) continue;
        failure("missing-endpoint", `Unknown parameter ${edit.path}`);
      }
      try {
        candidate.setParameter(candidate.find(endpoint.nodeId), endpoint.id, edit.value);
      } catch (error) {
        if (skipStale) continue;
        throw error;
      }
      const before = project.signal.initialParameters.find((p) => p.nodeId === endpoint.nodeId && p.id === endpoint.id)?.value;
      resolved.push({ nodeId: endpoint.nodeId, id: endpoint.id, value: edit.value });
      moved.push({ path: edit.path, before: before ?? edit.value, value: edit.value });
    }
    if (__privateGet(this, _host)?.ready && resolved.length) {
      if (resolved.length > 1 && !__privateGet(this, _host).setParameterBatch) failure("host-capability", "Host does not support atomic parameter batches");
      const accepted = __privateGet(this, _host).setParameterBatch ? await __privateGet(this, _host).setParameterBatch(resolved) : await __privateGet(this, _host).setParameter(resolved[0]);
      if (accepted === false) failure("host-rejected", "Audio host rejected the parameter edit");
    }
    __privateSet(this, _graph2, candidate);
    return moved;
  };
  fileManifest_fn = function() {
    return [
      ...projectFileManifest(__privateGet(this, _files), __privateGet(this, _source), __privateGet(this, _webView)?.source),
      ...__privateGet(this, _editorGraph)?.audioGraphs ? [{ path: "/audio-graphs.json", mediaType: "application/json", virtual: true, bytes: JSON.stringify(__privateGet(this, _editorGraph).audioGraphs).length }] : [],
      { path: "/composition.json", mediaType: "application/json", virtual: true, bytes: JSON.stringify(__privateGet(this, _composition)).length }
    ];
  };
  adoptPresentation_fn = function(presentation, force = false) {
    const structure2 = observationStructure(presentation);
    if (force || structure2 !== __privateGet(this, _observationStructure)) __privateSet(this, _observationRevision, __privateGet(this, _revision3) + 1);
    __privateSet(this, _observationStructure, structure2);
    __privateSet(this, _visualPresentation, presentation);
  };
  acceptComposition_fn = async function(composition, files, origin, operation) {
    const next = validateComposition(composition, files, this.project);
    const presentation = compositionPresentation(next, files);
    const { graph, ...metadata } = this.save();
    if (__privateGet(this, _host)?.ready && __privateGet(this, _host).updateMetadata) {
      if (await __privateGet(this, _host).updateMetadata(graph, { ...metadata, files, composition: next }) === false) failure("host-rejected", "Host rejected project metadata");
    }
    __privateMethod(this, _LiveProjectRuntime_instances, remember_fn).call(this);
    __privateSet(this, _composition, next);
    __privateSet(this, _files, files);
    __privateMethod(this, _LiveProjectRuntime_instances, adoptPresentation_fn).call(this, presentation);
    __privateWrapper(this, _revision3)._++;
    __privateMethod(this, _LiveProjectRuntime_instances, emit_fn).call(this, { origin, operation, publicationMs: 0 });
    return this.snapshot();
  };
  apply_fn = async function({ operation, expectedRevision, origin = "human", ...args }) {
    if (operation === "project.inspect") return this.presentation();
    if (operation === "file.list") return __privateMethod(this, _LiveProjectRuntime_instances, fileManifest_fn).call(this);
    if (operation === "file.read") {
      const path = projectFilePath(args.path);
      if (path === "/composition.json") return { path, mediaType: "application/json", encoding: "utf8", content: JSON.stringify(__privateGet(this, _composition), null, 2) };
      if (path === "/audio-graphs.json") return { path, mediaType: "application/json", encoding: "utf8", content: JSON.stringify(__privateGet(this, _editorGraph)?.audioGraphs ?? { version: 1, definitions: [], instances: [] }, null, 2) };
      if (path === "/project.mjs") return { path, mediaType: "text/javascript", encoding: "utf8", content: __privateGet(this, _source) };
      if (path === "/presentation.mjs" && __privateGet(this, _webView)) return { path, mediaType: "text/javascript", encoding: "utf8", content: __privateGet(this, _webView).source };
      const file = __privateGet(this, _files).find((item) => item.path === path);
      if (!file) failure("missing-file", `Unknown project file ${path}`);
      return copy2(file);
    }
    if (operation === "catalog.list") return copy2(publicCatalog);
    if (operation === "project.save") return { ...this.project, liveAuthoring: {
      format: "manifold.live-project",
      version: 1,
      source: __privateGet(this, _source),
      files: copy2(__privateGet(this, _files)),
      composition: copy2(__privateGet(this, _composition)),
      ...__privateGet(this, _network) ? { network: __privateGet(this, _network) } : {},
      view: copy2(__privateGet(this, _view)),
      eventState: copy2(__privateGet(this, _eventState)),
      eventStateSchema: __privateGet(this, _eventStateSchema)
    } };
    if (expectedRevision !== void 0 && expectedRevision !== __privateGet(this, _revision3)) {
      failure("revision-conflict", `Expected revision ${expectedRevision}; current revision is ${__privateGet(this, _revision3)}`);
    }
    __privateSet(this, _label, args.semanticOperation ?? operation);
    if (operation.startsWith("component.")) {
      if (!args.scope && args.id !== void 0) {
        const node2 = __privateGet(this, _visualPresentation).componentNodes.find((node3) => node3.id === args.id);
        if (node2?.ownerDefinition) args = { ...args, id: node2.localId, scope: node2.ownerDefinition };
      }
      const next = editComposition(__privateGet(this, _composition), __privateGet(this, _files), this.project, { operation, ...args });
      return __privateMethod(this, _LiveProjectRuntime_instances, acceptComposition_fn).call(this, next.composition, next.files, origin, operation);
    }
    if (operation.startsWith("graph.")) {
      if (operation === "graph.group" && Array.isArray(args.paths)) {
        const nodes = args.paths.map((path) => __privateGet(this, _visualPresentation).componentNodes.find((node2) => node2.instance === path));
        const first = nodes.find(Boolean);
        if (first) {
          if (nodes.some((node2) => !node2 || node2.implementationKind.startsWith("interface-") || node2.scope !== first.scope))
            failure("invalid-composition", "Select visual nodes in the same graph to group them");
          return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, {
            operation: "component.group",
            ids: nodes.map((node2) => node2.localId),
            scope: nodes[0].ownerDefinition || void 0,
            label: args.label,
            expectedRevision,
            origin
          });
        }
      }
      if (operation === "graph.ungroup") {
        const group = __privateGet(this, _visualPresentation).componentGroups.find((group2) => group2.id === args.id);
        if (group) return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, {
          operation: "component.ungroup",
          group: group.localId,
          scope: group.ownerDefinition || void 0,
          expectedRevision,
          origin
        });
      }
      const visual = __privateGet(this, _visualPresentation).componentNodes.find((node2) => node2.id === args.id || node2.instance === args.path);
      if (visual && operation === "graph.remove") return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "component.remove", id: visual.id, expectedRevision, origin });
      if (visual && operation === "graph.position") return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "component.update", id: visual.id, changes: { position: [args.x, args.y] }, expectedRevision, origin });
      const to = __privateGet(this, _visualPresentation).componentNodes.find((node2) => node2.instance === args.to);
      if (to && ["graph.connect", "graph.disconnect"].includes(operation)) {
        const source14 = __privateGet(this, _visualPresentation).componentNodes.find((node2) => node2.instance === args.from);
        if (source14 && source14.scope !== to.scope) failure("invalid-composition", "Connect through the named graph interface");
        const from = args.from === "@output" || args.from === `/@outputs/${this.project.signal.io?.outputs[0]?.id}` ? this.project.signal.nodes.find((node2) => node2.type === "output")?.id : source14?.localId ?? this.project.instances?.find((node2) => node2.path === args.from)?.nodeId;
        return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: operation.replace("graph.", "component."), scope: to.ownerDefinition || void 0, from, output: args.output, to: to.localId, input: args.input, expectedRevision, origin });
      }
    }
    if (operation === "file.write") {
      const path = projectFilePath(args.path);
      if (args.expectedContent !== void 0) {
        const current2 = await __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "file.read", path });
        const same = ["/composition.json", "/audio-graphs.json"].includes(path) ? canonicalJSON(current2.content) === canonicalJSON(args.expectedContent) : current2.content === args.expectedContent;
        if (!same) failure("file-conflict", "Accepted file changed. Merge or reload your draft before saving.");
      }
      if (path === "/composition.json") {
        if (args.encoding !== "utf8" || args.mediaType !== "application/json") failure("invalid-file", "Composition is JSON text");
        return __privateMethod(this, _LiveProjectRuntime_instances, acceptComposition_fn).call(this, JSON.parse(args.content), __privateGet(this, _files), origin, operation);
      }
      if (path === "/audio-graphs.json") {
        if (args.encoding !== "utf8" || args.mediaType !== "application/json") failure("invalid-file", "Audio graphs are JSON text");
        return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "graph.audio.replace", value: JSON.parse(args.content), expectedRevision, origin });
      }
      if (path === "/project.mjs") {
        if (args.encoding !== "utf8" || args.mediaType !== "text/javascript") failure("invalid-file", "Project source is JavaScript text");
        return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "source.apply", source: args.content, expectedRevision, origin });
      }
      if (path === "/presentation.mjs") {
        if (!__privateGet(this, _webView) || args.encoding !== "utf8" || args.mediaType !== "text/javascript") failure("invalid-file", "No editable JavaScript presentation");
        return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "source.apply", source: replaceWebViewSource(__privateGet(this, _source), args.content), expectedRevision, origin });
      }
      const files = __privateGet(this, _files).filter((item) => item.path !== path);
      files.push({ path, mediaType: args.mediaType, encoding: args.encoding, content: args.content });
      const next = validateProjectFiles(files);
      return __privateMethod(this, _LiveProjectRuntime_instances, acceptComposition_fn).call(this, __privateGet(this, _composition), next, origin, operation);
    }
    if (operation === "file.remove") {
      const path = projectFilePath(args.path);
      if (["/project.mjs", "/presentation.mjs", "/composition.json", "/audio-graphs.json"].includes(path)) failure("invalid-file", "Root project files cannot be removed");
      if (!__privateGet(this, _files).some((item) => item.path === path)) failure("missing-file", `Unknown project file ${path}`);
      return __privateMethod(this, _LiveProjectRuntime_instances, acceptComposition_fn).call(this, __privateGet(this, _composition), __privateGet(this, _files).filter((item) => item.path !== path), origin, operation);
    }
    if (["graph.wrap", "graph.addInstance", "graph.audio.replace", "graph.add", "graph.addModule", "graph.remove", "graph.connect", "graph.disconnect", "graph.position", "graph.group", "graph.ungroup"].includes(operation)) {
      const editedSource = __privateGet(this, _editorGraph)?.deviceHierarchy ? planDeviceEdit(__privateGet(this, _source), { operation, ...args }, this.project, __privateGet(this, _editorGraph)) : planStudioGraphEdit(__privateGet(this, _source), { operation, ...args }, this.project);
      if (["graph.position", "graph.group", "graph.ungroup"].includes(operation) && !__privateGet(this, _editorGraph)?.deviceHierarchy && studioGraphMetadataOnly(__privateGet(this, _source)) && __privateGet(this, _editorGraph) && JSON.stringify(__privateGet(this, _editorGraph)) === JSON.stringify(readStudioGraph(__privateGet(this, _source)).value)) {
        return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, {
          operation: "studio.metadata",
          source: editedSource,
          expectedRevision,
          origin,
          semanticOperation: operation,
          metadataEditToken
        });
      }
      return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, {
        operation: "source.apply",
        source: editedSource.source ?? editedSource,
        expectedRevision,
        origin,
        semanticOperation: operation,
        deviceEditToken,
        identityMoves: editedSource.identityMoves
      });
    }
    if (operation === "parameter.expose") {
      const definition2 = args.definition;
      const instance = this.project.instances?.find((item) => item.path === definition2?.instance);
      const node2 = this.project.signal.nodes.find((item) => item.id === instance?.nodeId);
      const parameter2 = publicCatalog[node2?.type]?.parameters.find((item) => item.name === definition2?.parameter);
      if (!parameter2) failure("missing-parameter", "Unknown named primitive parameter");
      if (this.project.endpoints?.some((item) => item.nodeId === node2.id && item.id === parameter2.id))
        failure("parameter-exposed", "Parameter is already exposed; place its existing binding");
      if (this.project.endpoints?.some((item) => item.path === definition2.path)) failure("duplicate-path", "Parameter path already exists");
      const editedSource = __privateGet(this, _editorGraph)?.deviceHierarchy ? planDeviceEdit(__privateGet(this, _source), { operation, definition: definition2 }, this.project, __privateGet(this, _editorGraph)) : exposeStudioParameter(__privateGet(this, _source), definition2);
      return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "source.apply", source: editedSource.source ?? editedSource, expectedRevision, origin, semanticOperation: operation });
    }
    if (operation === "presentation.insert" || operation === "presentation.update") {
      if (operation === "presentation.insert" && !this.presentation().parameters.some((item) => item.path === args.path))
        failure("missing-parameter", "Unknown parameter binding");
      const editedSource = editStudioLayout(__privateGet(this, _source), __privateGet(this, _webView)?.layout ?? [], { operation, ...args });
      return __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { operation: "source.apply", source: editedSource.source ?? editedSource, expectedRevision, origin, semanticOperation: operation });
    }
    if (operation === "network.configure") {
      const started2 = performance.now();
      if (!__privateGet(this, _network)) failure("missing-network", "Project has no network service declaration");
      const next = { ...__privateGet(this, _network), ...args.settings };
      if (args.settings?.link) next.link = { ...__privateGet(this, _network).link, ...args.settings.link };
      __privateSet(this, _network, networkSettings(next));
      __privateWrapper(this, _revision3)._++;
      __privateMethod(this, _LiveProjectRuntime_instances, emit_fn).call(this, { origin, operation, publicationMs: performance.now() - started2 });
      return this.snapshot();
    }
    if (operation === "network.receive") {
      const routed = await __privateMethod(this, _LiveProjectRuntime_instances, routeNetworkEvent_fn).call(this, args.event);
      if (!__privateGet(this, _onNetwork)) return routed ? { ...this.snapshot(), networkRouted: routed } : this.snapshot();
      const mapping = __privateGet(this, _onNetwork).call(this, Object.freeze(jsonState(args.event)), this.snapshot());
      if (mapping?.then) failure("invalid-network", "Network mapping must be synchronous");
      if (!mapping) return this.snapshot();
      const command = mapping.command;
      if (!["parameter.set", "parameter.batch", "control.set", "control.batch"].includes(command?.operation)) {
        failure("invalid-network", "Network handlers return a parameter/control command");
      }
      const reply = jsonState(mapping.reply ?? null);
      const accepted = await __privateMethod(this, _LiveProjectRuntime_instances, apply_fn).call(this, { ...command, origin });
      return { ...accepted, networkReply: reply };
    }
    const started = performance.now();
    let edit = true;
    if (operation === "parameter.set" || operation === "parameter.batch") {
      edit = false;
      const edits = operation === "parameter.set" ? [{ path: args.path, value: args.value, from: args.from }] : args.edits;
      if (!Array.isArray(edits) || !edits.length || new Set(edits.map((edit2) => edit2.path)).size !== edits.length) failure("invalid-parameters", "Expected nonempty distinct parameter edits");
      const moved = await __privateMethod(this, _LiveProjectRuntime_instances, setParameters_fn).call(this, edits);
      if (args.undoable === true) {
        const entry = moved.map((move, index) => ({
          path: move.path,
          from: Number.isFinite(edits[index].from) ? edits[index].from : move.before,
          to: move.value
        })).filter((e) => e.from !== e.to);
        if (entry.length) {
          __privateGet(this, _history).push({ kind: "parameters", label: `Set ${entry.map((e) => e.path).join(", ")}`, edits: entry });
          __privateSet(this, _redo, []);
        }
      }
    } else if (operation === "control.set" || operation === "control.batch") {
      if (!__privateGet(this, _onControl)) failure("missing-controller", "Project source must define onControl");
      const edits = operation === "control.set" ? [{ path: args.path, value: args.value }] : args.edits;
      if (!Array.isArray(edits) || !edits.length || new Set(edits.map((e) => e.path)).size !== edits.length) failure("invalid-controls", "Expected nonempty distinct control edits");
      let candidate = __privateGet(this, _graph2).fork();
      const before = this.project;
      for (const edit2 of edits) {
        candidate.setControl(edit2.path, edit2.value);
        const stage = (parameters2, control) => {
          if (control?.path !== edit2.path || control.value !== edit2.value) failure("invalid-control", "Mapping must commit the requested control");
          for (const p of parameters2) candidate.setParameter(candidate.find(p.nodeId), p.id, p.value);
        };
        const result = __privateGet(this, _onControl).call(this, Object.freeze({
          toProject: () => candidate.toProject(),
          transaction: (update) => {
            const draft = candidate.fork(), outcome = update(draft);
            if (outcome?.then) failure("invalid-control", "Graph transaction must be synchronous");
            candidate = GraphWorkspace.fromProject(draft.toProject());
          },
          parameterWithControl: (p, c) => stage([p], c),
          parametersWithControl: stage
        }), edit2.path, edit2.value);
        if (result?.then) failure("invalid-control", "Control mapping must be synchronous");
        if (candidate.findControl(edit2.path)?.value !== edit2.value) failure("invalid-control", "Mapping must retain the requested control value");
      }
      const project = candidate.toProject(), structural = structure(project) !== structure(before);
      edit = structural;
      validateView(__privateGet(this, _view), project);
      paintFrame(__privateGet(this, _paint), { ...this.snapshot(), graph: project, revision: __privateGet(this, _revision3) + 1 }, __privateGet(this, _view));
      const resolved = project.signal.initialParameters.filter((p) => before.signal.initialParameters.find((old) => old.nodeId === p.nodeId && old.id === p.id)?.value !== p.value);
      if (__privateGet(this, _host)?.ready && structural) {
        if (!__privateGet(this, _host).replaceGraph) failure("host-capability", "Host does not support prepared graph transactions");
        if (await __privateGet(this, _host).replaceGraph(project, { source: __privateGet(this, _source), view: __privateGet(this, _view), eventState: __privateGet(this, _eventState), eventStateSchema: __privateGet(this, _eventStateSchema) }) === false) failure("host-rejected", "Audio host rejected the graph transaction");
      } else if (__privateGet(this, _host)?.ready && resolved.length) {
        if (resolved.length > 1 && !__privateGet(this, _host).setParameterBatch) failure("host-capability", "Host does not support atomic parameter batches");
        const accepted = __privateGet(this, _host).setParameterBatch ? await __privateGet(this, _host).setParameterBatch(resolved) : await __privateGet(this, _host).setParameter(resolved[0]);
        if (accepted === false) failure("host-rejected", "Audio host rejected the control edit");
      }
      __privateSet(this, _graph2, candidate);
    } else if (operation === "event.send" || operation === "event.midi") {
      const decoded = operation === "event.midi" ? decodeMidiControl(args.bytes ?? [], args.owner) : args.event;
      if (decoded?.type === "control") {
        const nodeId = decoded.nodeId ?? this.project.instances?.find((item) => item.path === decoded.path)?.nodeId;
        const node2 = this.project.signal.nodes.find((item) => item.id === nodeId);
        if (!node2 || !HOST_FED_TYPES.has(node2.type)) failure("invalid-event", "Control events target a control-input or link-clock node by nodeId or path");
        if (!__privateGet(this, _host)?.ready || !__privateGet(this, _host).sendEvent) failure("host-capability", "Start audio before sending control events");
        if (await __privateGet(this, _host).sendEvent(encodeMidiEvent(node2.id, { ...decoded, nodeId: void 0, path: void 0 })) === false) failure("host-rejected", "Audio host rejected the control event");
        return this.snapshot();
      }
      const input = __privateGet(this, _onEvent) ? null : this.project.signal.nodes.find((node2) => node2.type === "midi-input");
      if (__privateGet(this, _editorGraph)?.deviceHierarchy && !__privateGet(this, _onEvent) && !input) failure("missing-midi-input", "Declare a MIDI input before playing this Device");
      if (input) {
        await __privateGet(this, _deviceMidi).send(__privateGet(this, _host), input.id, decoded);
        for (const listener of __privateGet(this, _listeners)) {
          try {
            listener(this.snapshot());
          } catch (error) {
            console.error("Project view listener failed", error);
          }
        }
        return this.snapshot();
      } else {
        if (!__privateGet(this, _onEvent)) failure("missing-controller", "Project source must define onEvent");
        edit = false;
        const candidate = __privateGet(this, _graph2).fork(), before = this.project;
        const parameters2 = (edits) => {
          for (const p of edits) candidate.setParameter(candidate.find(p.nodeId), p.id, p.value);
        };
        const withControl = (edits, control) => {
          candidate.setControl(control.path, control.value);
          parameters2(edits);
        };
        const session = Object.freeze({
          toProject: () => candidate.toProject(),
          parameters: parameters2,
          parameterWithControl: (p, c) => withControl([p], c),
          parametersWithControl: withControl
        });
        if (!decoded) failure("invalid-event", "Unsupported or incomplete MIDI event");
        const event = jsonState({ ...decoded, at: performance.now() / 1e3 });
        const nextState = __privateGet(this, _onEvent).call(this, session, event, copy2(__privateGet(this, _eventState)));
        if (nextState?.then) failure("invalid-event", "Event mapping must be synchronous");
        const state = jsonState(nextState);
        const resolved = candidate.toProject().signal.initialParameters.filter((p) => before.signal.initialParameters.find((old) => old.nodeId === p.nodeId && old.id === p.id)?.value !== p.value);
        if (__privateGet(this, _host)?.ready && resolved.length) {
          if (resolved.length > 1 && !__privateGet(this, _host).setParameterBatch) failure("host-capability", "Host does not support atomic event targets");
          const accepted = __privateGet(this, _host).setParameterBatch ? await __privateGet(this, _host).setParameterBatch(resolved) : await __privateGet(this, _host).setParameter(resolved[0]);
          if (accepted === false) failure("host-rejected", "Audio host rejected the event");
        }
        __privateSet(this, _graph2, candidate);
        __privateSet(this, _eventState, state);
      }
    } else if (operation === "studio.metadata") {
      if (args.metadataEditToken !== metadataEditToken) failure("invalid-operation", "Metadata edit must be planned from a graph command");
      const previous = readStudioGraph(__privateGet(this, _source)).value;
      const next = readStudioGraph(args.source).value;
      const dspShape = (value) => {
        const shape = copy2(value);
        delete shape.layout;
        delete shape.groups;
        return JSON.stringify(shape);
      };
      if (dspShape(previous) !== dspShape(next)) failure("invalid-operation", "Metadata edit changed the authored DSP graph");
      if (__privateGet(this, _host)?.ready) {
        const metadata = {
          source: args.source,
          view: copy2(__privateGet(this, _view)),
          eventState: copy2(__privateGet(this, _eventState)),
          eventStateSchema: __privateGet(this, _eventStateSchema),
          ...__privateGet(this, _network) ? { network: copy2(__privateGet(this, _network)) } : {}
        };
        const accepted = __privateGet(this, _host).updateMetadata ? await __privateGet(this, _host).updateMetadata(this.project, metadata) : await __privateGet(this, _host).replaceGraph(this.project, metadata);
        if (accepted === false) failure("host-rejected", "Audio host rejected the metadata edit");
      }
      __privateMethod(this, _LiveProjectRuntime_instances, remember_fn).call(this);
      __privateSet(this, _source, args.source);
      __privateSet(this, _editorGraph, next);
    } else if (operation === "source.apply") {
      const moves = args.deviceEditToken === deviceEditToken ? args.identityMoves : null;
      const previous = moveDeviceIdentities(this.project, moves);
      const result = evaluateProjectSource(args.source, { previous });
      const authored = result.project;
      const nextNetwork = JSON.stringify(result.network) === JSON.stringify(__privateGet(this, _declaredNetwork)) ? __privateGet(this, _network) : result.network;
      const eventState = result.eventStateSchema === __privateGet(this, _eventStateSchema) ? __privateGet(this, _eventState) : result.eventState;
      retainUnchangedTargets(moveDeviceIdentities(__privateGet(this, _authored), moves), previous, result);
      reconcileProject(result, this.project);
      validateComposition(__privateGet(this, _composition), __privateGet(this, _files), result.project);
      paintFrame(result.paint, { ...this.snapshot(), graph: result.project, source: args.source, view: result.view, eventState, eventStateSchema: result.eventStateSchema, revision: __privateGet(this, _revision3) + 1 }, result.view);
      const sounding = ({ instances, ...project }) => JSON.stringify(project);
      const presentationOnly = ["graph.wrap", "graph.audio.replace", "graph.position", "graph.group", "graph.ungroup"].includes(args.semanticOperation) && sounding(result.project) === sounding(this.project);
      if (__privateGet(this, _host)?.ready) {
        const accepted = presentationOnly && __privateGet(this, _host).updateMetadata ? await __privateGet(this, _host).updateMetadata(result.project, { source: args.source, view: result.view, eventState, eventStateSchema: result.eventStateSchema, ...nextNetwork ? { network: nextNetwork } : {} }) : await __privateGet(this, _host).replaceGraph(result.project, { source: args.source, view: result.view, eventState, eventStateSchema: result.eventStateSchema, ...nextNetwork ? { network: nextNetwork } : {} });
        if (accepted === false) failure("host-rejected", "Audio host rejected the project update");
      }
      __privateMethod(this, _LiveProjectRuntime_instances, remember_fn).call(this);
      const keepController = presentationOnly && ["graph.wrap", "graph.audio.replace"].includes(args.semanticOperation) && !__privateGet(this, _editorGraph)?.deviceHierarchy && studioGraphMetadataOnly(__privateGet(this, _source));
      __privateSet(this, _source, args.source);
      __privateSet(this, _editorGraph, result.editorGraph);
      if (!keepController) {
        __privateSet(this, _graph2, result.graph);
        __privateSet(this, _view, result.view);
        __privateSet(this, _paint, result.paint);
        __privateSet(this, _webView, result.webView);
        __privateSet(this, _onControl, result.onControl);
        __privateSet(this, _network, nextNetwork);
        __privateSet(this, _declaredNetwork, result.network);
        __privateSet(this, _onNetwork, result.onNetwork);
        __privateSet(this, _onEvent, result.onEvent);
        __privateSet(this, _eventStateSchema, result.eventStateSchema);
        __privateSet(this, _eventState, jsonState(eventState));
      }
      __privateSet(this, _authored, authored);
    } else if (operation === "project.restore") {
      const saved = args.project?.format === "manifold.project" && args.project.liveAuthoring ? { ...args.project.liveAuthoring, graph: args.project } : args.project;
      if (saved?.format !== "manifold.live-project" || saved.version !== 1) failure("invalid-project", "Expected a saved live project");
      const files = validateProjectFiles(saved.files ?? []);
      const result = evaluateProjectSource(saved.source, { previous: saved.graph });
      const restoredNetwork = networkSettings(saved.network ?? result.network);
      result.graph = GraphWorkspace.fromProject(saved.graph);
      result.project = result.graph.toProject();
      reconcileProject(result, saved.graph);
      const graph = result.graph;
      const composition = validateComposition(saved.composition, files, graph.toProject());
      const eventState = jsonState(saved.eventStateSchema === result.eventStateSchema && saved.eventState !== void 0 ? saved.eventState : result.eventState);
      validateView(saved.view ?? result.view, graph.toProject());
      paintFrame(result.paint, { ...this.snapshot(), graph: graph.toProject(), source: saved.source, view: saved.view ?? result.view, eventState, eventStateSchema: result.eventStateSchema, revision: __privateGet(this, _revision3) + 1 }, saved.view ?? result.view);
      if (__privateGet(this, _host)?.ready && await __privateGet(this, _host).replaceGraph(graph.toProject(), { source: saved.source, files, composition, view: saved.view ?? result.view, eventState, eventStateSchema: result.eventStateSchema, ...restoredNetwork ? { network: restoredNetwork } : {} }) === false) failure("host-rejected", "Audio host rejected the project");
      if (args.newDocument === true) {
        __privateSet(this, _history, []);
        __privateSet(this, _redo, []);
      } else __privateMethod(this, _LiveProjectRuntime_instances, remember_fn).call(this);
      __privateSet(this, _deviceMidi, new DeviceMidiInput());
      __privateSet(this, _graph2, graph);
      __privateSet(this, _source, saved.source);
      __privateSet(this, _files, files);
      __privateSet(this, _view, copy2(saved.view ?? result.view));
      __privateSet(this, _paint, result.paint);
      __privateSet(this, _webView, result.webView);
      __privateSet(this, _editorGraph, result.editorGraph);
      __privateSet(this, _composition, composition);
      __privateMethod(this, _LiveProjectRuntime_instances, adoptPresentation_fn).call(this, compositionPresentation(composition, files), true);
      __privateSet(this, _onControl, result.onControl);
      __privateSet(this, _network, restoredNetwork);
      __privateSet(this, _declaredNetwork, result.network);
      __privateSet(this, _onNetwork, result.onNetwork);
      __privateSet(this, _onEvent, result.onEvent);
      __privateSet(this, _eventStateSchema, result.eventStateSchema);
      __privateSet(this, _eventState, eventState);
      __privateSet(this, _authored, result.project);
    } else if (operation === "project.undo" || operation === "project.redo") {
      const undo = operation === "project.undo";
      const from = undo ? __privateGet(this, _history) : __privateGet(this, _redo), to = undo ? __privateGet(this, _redo) : __privateGet(this, _history);
      const entry = from.at(-1);
      if (!entry) failure(undo ? "empty-history" : "empty-redo", undo ? "Nothing to undo" : "Nothing to redo");
      if (entry.kind === "parameters") {
        edit = false;
        await __privateMethod(this, _LiveProjectRuntime_instances, setParameters_fn).call(this, entry.edits.map((e) => ({ path: e.path, value: undo ? e.from : e.to })), true);
        from.pop();
        to.push(entry);
      } else {
        const current2 = __privateMethod(this, _LiveProjectRuntime_instances, capture_fn).call(this, entry.label);
        await __privateMethod(this, _LiveProjectRuntime_instances, restoreProject_fn).call(this, entry);
        from.pop();
        to.push(current2);
      }
    } else failure("unknown-operation", `Unknown live operation ${operation}`);
    if (__privateGet(this, _host)?.ready && __privateGet(this, _host).readPublishedParameters) {
      for (const p of __privateGet(this, _host).readPublishedParameters()) {
        __privateGet(this, _graph2).setParameter(__privateGet(this, _graph2).find(p.nodeId), p.id, p.value);
      }
    }
    if (edit) __privateWrapper(this, _revision3)._++;
    __privateMethod(this, _LiveProjectRuntime_instances, emit_fn).call(this, { origin, operation: args.semanticOperation ?? operation, path: args.path, publicationMs: performance.now() - started });
    return this.snapshot();
  };

  // packages/manifold/native-project.js
  globalThis.performance ?? (globalThis.performance = { now: () => Date.now() });
  globalThis.console ?? (globalThis.console = { error() {
  } });
  function createLiveCreatorProject(host, defaultSource, saved = null) {
    const metadata = saved?.liveAuthoring;
    const runtime = new LiveProjectRuntime(
      {
        ready: true,
        sendEvent: (event) => host.sendEvent(event),
        setParameter: (edit) => host.setParameter(edit),
        setParameterBatch: (edits) => host.setParameterBatch(edits),
        replaceGraph: (project, metadata2) => host.replaceGraph({
          ...project,
          liveAuthoring: {
            format: "manifold.live-project",
            version: 1,
            ...metadata2
          }
        }),
        updateMetadata: (project, metadata2) => host.updateMetadata({
          ...project,
          liveAuthoring: {
            format: "manifold.live-project",
            version: 1,
            ...metadata2
          }
        })
      },
      metadata?.source ?? defaultSource,
      metadata ? { ...metadata, graph: saved } : null
    );
    const toProject = () => {
      const { graph, ...metadata2 } = runtime.save();
      return { ...graph, liveAuthoring: metadata2 };
    };
    return {
      toProject,
      async request(command) {
        await runtime.request(command);
        return toProject();
      },
      async set(path, value) {
        await runtime.request({
          operation: runtime.project.controls?.some((c) => c.path === path) ? "control.set" : "parameter.set",
          path,
          value,
          origin: "native"
        });
        return toProject();
      },
      adoptPublishedParameters(edits) {
        runtime.adoptPublishedParameters(edits);
        return toProject();
      },
      presentation: () => runtime.presentation()
    };
  }

  // packages/manifold/examples/network-services.mjs
  var source2 = `import { createDevice, audio, oscillator, lfo, modulatedGain, gain } from '@shamanicarts/manifold';

// A pulsing tone you can play from TCP, UDP, OSC or a Link session.
const device = createDevice({ id: 'network-services', name: 'Networking and Link' });
device.output('audio', audio.stereo);

const tone = device.add('tone', oscillator);
const pulse = device.add('pulse', lfo);
const movement = device.add('movement', modulatedGain);
const volume = device.add('volume', gain);
const playback = device.add('playback', gain);

// Keep the voice quiet. The unipolar LFO moves its gain from half to full level.
tone.configure({ level: 0.16 });
movement.configure({ base: 0.5, depth: 0.5 });

const pitch = device.control('tone', tone.parameters.frequency, {
  label: 'Tone',
  min: 40,
  max: 2000,
  default: 220,
  unit: 'Hz',
});
const pulseRate = device.control('pulse', pulse.parameters.rate, {
  label: 'Pulse rate',
  min: 0.1,
  max: 20,
  default: 2,
  unit: 'Hz',
});
device.control('volume', volume.parameters.level, { label: 'Volume', min: 0, max: 1, default: 0.7 });
const gate = device.control('play', playback.parameters.level, {
  label: 'Playback gate',
  min: 0,
  max: 1,
  default: 1,
});

device.connect(tone.outputs.out, movement.inputs.audio);
device.connect(pulse.outputs.uni, movement.inputs.cv);
device.connect(movement.outputs.out, volume.inputs.audio);
device.connect(volume.outputs.out, playback.inputs.audio);
device.connect(playback.outputs.out, device.outputs.audio);

// Port zero lets the host choose a free port. Nothing opens until networking
// is connected in the host.
// TCP: one JSON object per line. UDP: one JSON object per packet. Both take
// { "path": "/tone", "value": 440 }. OSC uses the same path and one number.
device.network(
  {
    tcp: '127.0.0.1:0',
    udp: '127.0.0.1:0',
    osc: '127.0.0.1:0',
    oscQuery: '127.0.0.1:0',
    link: { enabled: false, tempo: 120, quantum: 4, startStopSync: false },
  },
  (event, live) => {
    if (event.type === 'link') return followLink(event.state, live);
    const message = event.type === 'osc' ? { path: event.path, value: event.args[0] } : event.message;
    const control = live.control(message?.path);
    if (!control || !Number.isFinite(message.value))
      throw new Error('Expected a control path and a finite number');
    return { set: [[control, message.value]], reply: { accepted: true, path: message.path } };
  },
);

// Link: one pulse per beat, and the transport starts and stops the sound.
function followLink(transport, live) {
  const set = [];
  if (transport.tempoSync) {
    const rate = transport.tempo / 60;
    if (Math.abs(live.value(pulseRate) - rate) > 0.0001) set.push([pulseRate, rate]);
  }
  const playing = transport.startStopSync ? Number(transport.playing) : 1;
  if (live.value(gate) !== playing) set.push([gate, playing]);
  return set.length ? { set } : null;
}

export default device;
`;

  // packages/manifold/examples/dsp-live-creator-source.generated.mjs
  var source3 = "// Imports \u2014 public graph tools and the DSP definitions this sketch uses.\n// Examples name imports so you can trace each tool to its module.\n// Alternative: import * as manifold from 'manifold/graph';\n// Then use manifold.createGraphWorkspace(), manifold.gain, etc.\nimport { createGraphWorkspace } from '@shamanicarts/manifold/graph';\nimport {\n  gain as gainDefinition,\n  stereoWidener as stereoWidenerDefinition,\n  distortion as distortionDefinition,\n} from '@shamanicarts/manifold/primitives';\n\nexport default function createProject() {\n  // Interface and reusable graph definition \u2014 stable paths retain saved controls.\n  const parameters = {\n    '/dsp/live/input_gain': {\n      nodeId: 4,\n      id: 0,\n      min: 0,\n      max: 2,\n      default: 1,\n    },\n    '/dsp/live/width': {\n      nodeId: 5,\n      id: 0,\n      min: 0,\n      max: 1,\n      default: 0.25,\n    },\n  };\n  function buildGraph() {\n    const graph = createGraphWorkspace().setInputSource('external');\n    const gain = graph.add(gainDefinition.type, { id: 4 });\n    const width = graph.add(stereoWidenerDefinition.type, { id: 5 });\n    graph.registerInstance('/dsp/live/nodes/input_trim', gain);\n    graph.registerInstance('/dsp/live/nodes/width', width);\n    gain.parameter('level').set(parameters['/dsp/live/input_gain'].default);\n    width.parameter('width').set(parameters['/dsp/live/width'].default);\n    graph.registerParameter(\n      '/dsp/live/input_gain',\n      gain,\n      gain.parameter('level').description.id,\n      parameters['/dsp/live/input_gain'],\n    );\n    graph.registerParameter(\n      '/dsp/live/width',\n      width,\n      width.parameter('width').description.id,\n      parameters['/dsp/live/width'],\n    );\n    graph.bindHostSlot(0, gain, gain.parameter('level').description.id);\n    graph.bindHostSlot(1, width, width.parameter('width').description.id);\n    graph.connect(graph.input.output('out'), gain.input('audio'));\n    graph.connect(gain.output('out'), width.input('audio'));\n    graph.connect(width.output('out'), graph.output.input('in'));\n    return graph;\n  }\n  // Composition \u2014 prepare the authored input-to-output graph.\n  const graph = buildGraph();\n  const enablePath = '/dsp/live/distortion_enabled';\n  graph.registerControl(enablePath, { min: 0, max: 1, default: 0, discrete: true });\n  function reconcile(graph) {\n    const enabled = graph.findControl(enablePath).value === 1;\n    const gain = graph.findInstance('/dsp/live/nodes/input_trim');\n    const width = graph.findInstance('/dsp/live/nodes/width');\n    const existing = graph.findInstance('/dsp/live/nodes/distortion');\n    if (enabled && !existing) {\n      const distortion = graph.add(distortionDefinition.type, { id: 6 });\n      graph.registerInstance('/dsp/live/nodes/distortion', distortion);\n      distortion.parameter('drive').set(4);\n      distortion.parameter('wetMix').set(1);\n      distortion.parameter('output').set(1);\n      graph.disconnect(width.input('audio'));\n      graph.connect(gain.output('out'), distortion.input('audio'));\n      graph.connect(distortion.output('out'), width.input('audio'));\n    } else if (!enabled && existing) {\n      graph.remove(existing);\n      graph.connect(gain.output('out'), width.input('audio'));\n    }\n  }\n  // Live behavior \u2014 submit edits through the acknowledged session.\n  function onControl(session) {\n    session.transaction(reconcile);\n  }\n  // Presentation \u2014 retained and immediate views share these paths.\n  const view = [\n    { id: 'gain', type: 'parameter', path: '/dsp/live/input_gain', label: 'Input gain' },\n    { id: 'width', type: 'parameter', path: '/dsp/live/width', label: 'Width' },\n    {\n      id: 'insert',\n      type: 'control',\n      path: enablePath,\n      label: 'Distortion insert',\n      choices: ['Off', 'On'],\n    },\n  ];\n  function paint(ui) {\n    for (const component of view) ui[component.type](component.path, component);\n  }\n  // Host hooks \u2014 live controls call onControl; paint renders accepted state.\n  return { graph, view, paint, onControl, reconcile };\n}\n";

  // packages/manifold/examples/dsp-live-scripting.mjs
  var parameters = Object.freeze({
    "/dsp/live/input_gain": Object.freeze({
      nodeId: 4,
      id: 0,
      min: 0,
      max: 2,
      default: 1
    }),
    "/dsp/live/width": Object.freeze({
      nodeId: 5,
      id: 0,
      min: 0,
      max: 1,
      default: 0.25
    })
  });
  var source4 = source3;

  // packages/manifold/examples/fx-slot-creator-source.generated.mjs
  var source5 = "// Imports \u2014 public graph tools and the DSP definitions this sketch uses.\n// Examples name imports so you can trace each tool to its module.\n// Alternative: import * as manifold from 'manifold/graph';\n// Then use manifold.createGraphWorkspace(), manifold.gain, etc.\nimport { createGraphWorkspace, GraphContractError } from '@shamanicarts/manifold/graph';\nimport {\n  gain as gainDefinition,\n  stereoWidener as stereoWidenerDefinition,\n  sum2 as sum2Definition,\n} from '@shamanicarts/manifold/primitives';\n\nexport default function createProject() {\n  // Interface and reusable graph definition \u2014 stable paths retain saved controls.\n  const SLOT = {\n    slotA: {\n      source: 4,\n      gain: 6,\n      gate: 7,\n      mix: 8,\n      width: 14,\n      widthGate: 15,\n    },\n    slotB: {\n      source: 8,\n      gain: 10,\n      gate: 11,\n      mix: 12,\n      width: 16,\n      widthGate: 17,\n    },\n  };\n  const selectPath = (name) => `/test/fxslot/${name}/select`;\n  const amountPath = (name, effect) => `/test/fxslot/${name}/${effect}/amount`;\n  const nodePath = (name, role) => `/test/fxslot/${name}/nodes/${role}`;\n  const required = (graph, path) => {\n    const node = graph.findInstance(path);\n    if (!node) throw new GraphContractError('missing-instance', `Missing graph instance: ${path}`);\n    return node;\n  };\n  const nextId = (graph, preferred) => {\n    if (!graph.find(preferred)) return preferred;\n    for (let id = 2; id <= 65535; id++) if (!graph.find(id)) return id;\n    throw new GraphContractError('project-size', 'No free graph node IDs');\n  };\n  const inputPath = '/test/fxslot/nodes/input_trim',\n    masterPath = '/test/fxslot/nodes/master';\n  function buildGraph() {\n    const graph = createGraphWorkspace().setInputSource('external');\n    const inputTrim = graph.add(gainDefinition.type, { id: 4 });\n    graph.registerInstance(inputPath, inputTrim);\n    inputTrim.parameter('level').set(1);\n    graph.registerParameter(\n      '/test/fxslot/input_gain',\n      inputTrim,\n      inputTrim.parameter('level').description.id,\n      { min: 0, max: 2, default: 1 },\n    );\n    graph.bindHostSlot(0, inputTrim, inputTrim.parameter('level').description.id);\n    graph.connect(graph.input.output('out'), inputTrim.input('audio'));\n    for (const [name, ids] of Object.entries(SLOT)) {\n      const source = graph.find(ids.source);\n      const gain = graph.add(gainDefinition.type, { id: ids.gain });\n      const gate = graph.add(gainDefinition.type, { id: ids.gate });\n      const mix = graph.add(sum2Definition.type, { id: ids.mix });\n      graph.registerInstance(nodePath(name, 'gain'), gain);\n      graph.registerInstance(nodePath(name, 'gain_gate'), gate);\n      graph.registerInstance(nodePath(name, 'mix'), mix);\n      gain.parameter('level').set(0.8);\n      gate.parameter('level').set(1);\n      graph.connect(source.output('out'), gain.input('audio'));\n      graph.connect(gain.output('out'), gate.input('audio'));\n      graph.connect(gate.output('out'), mix.input('a'));\n      graph.registerControl(selectPath(name), {\n        min: 0,\n        max: 1,\n        default: 0,\n        discrete: true,\n      });\n      graph.registerControl(amountPath(name, 'gain'), {\n        min: 0,\n        max: 2,\n        default: 0.8,\n      });\n      graph.registerControl(amountPath(name, 'width'), {\n        min: 0,\n        max: 2,\n        default: 1.6,\n      });\n    }\n    const master = graph.add(gainDefinition.type, { id: 13 });\n    graph.registerInstance(masterPath, master);\n    master.parameter('level').set(1);\n    graph.connect(graph.find(12).output('out'), master.input('audio'));\n    graph.connect(master.output('out'), graph.output.input('in'));\n    return graph;\n  }\n  function slotName(path) {\n    return Object.keys(SLOT).find((name) => path.startsWith(`/test/fxslot/${name}/`));\n  }\n  function applySlot(graph, path, value) {\n    const name = slotName(path);\n    if (!name || !Number.isFinite(value)) {\n      throw new GraphContractError('unknown-control', `Unknown FX slot control: ${path}`);\n    }\n    const ids = SLOT[name];\n    if (path === selectPath(name)) {\n      const selected = Math.max(0, Math.min(1, Math.floor(value + 0.5)));\n      graph.setControl(path, selected);\n      const widthPath = nodePath(name, 'width');\n      const gatePath = nodePath(name, 'width_gate');\n      if (selected === 1 && !graph.findInstance(widthPath)) {\n        const width = graph.add(stereoWidenerDefinition.type, {\n          id: nextId(graph, ids.width),\n        });\n        const gate = graph.add(gainDefinition.type, {\n          id: nextId(graph, ids.widthGate),\n        });\n        graph.registerInstance(widthPath, width);\n        graph.registerInstance(gatePath, gate);\n        width.parameter('width').set(graph.findControl(amountPath(name, 'width')).value);\n        width.parameter('monoLowCutoff').set(160);\n        width.parameter('monoLow').set(1);\n        gate.parameter('level').set(0);\n        const source = name === 'slotA' ? inputPath : nodePath('slotA', 'mix');\n        graph.connect(required(graph, source).output('out'), width.input('audio'));\n        graph.connect(width.output('out'), gate.input('audio'));\n        graph.connect(gate.output('out'), required(graph, nodePath(name, 'mix')).input('b'));\n      }\n      graph.setParameter(required(graph, nodePath(name, 'gain_gate')), 0, selected === 0 ? 1 : 0);\n      if (graph.findInstance(gatePath)) {\n        graph.setParameter(required(graph, gatePath), 0, selected === 1 ? 1 : 0);\n      }\n      return;\n    }\n    for (const effect of ['gain', 'width']) {\n      if (path !== amountPath(name, effect)) continue;\n      graph.setControl(path, value);\n      const node = graph.findInstance(nodePath(name, effect));\n      if (node) graph.setParameter(node, 0, value);\n      return;\n    }\n    throw new GraphContractError('unknown-control', `Unknown FX slot control: ${path}`);\n  }\n  function reconcileSlots(graph, previous) {\n    for (const name of Object.keys(SLOT)) {\n      const visited = previous.instances?.some((entry) => entry.path === nodePath(name, 'width'));\n      const selection = graph.findControl(selectPath(name)).value;\n      if (visited && !graph.findInstance(nodePath(name, 'width')))\n        applySlot(graph, selectPath(name), 1);\n      // Stored amounts are the canonical per-effect memory, including inactive effects.\n      for (const effect of ['gain', 'width'])\n        applySlot(\n          graph,\n          amountPath(name, effect),\n          graph.findControl(amountPath(name, effect)).value,\n        );\n      applySlot(graph, selectPath(name), selection);\n    }\n  }\n  // Composition \u2014 prepare the authored input-to-output graph.\n  const graph = buildGraph();\n  // Presentation \u2014 retained and immediate views share these paths.\n  const view = [\n    {\n      id: 'input',\n      type: 'parameter',\n      path: '/test/fxslot/input_gain',\n      label: 'Input gain',\n      group: 'Routing',\n    },\n  ];\n  for (const name of Object.keys(SLOT)) {\n    const group = name === 'slotA' ? 'Slot A' : 'Slot B';\n    view.push({\n      id: name + '-select',\n      type: 'control',\n      path: selectPath(name),\n      label: 'Effect',\n      choices: ['Gain', 'Width'],\n      group,\n    });\n    for (const effect of ['gain', 'width'])\n      view.push({\n        id: name + '-' + effect,\n        type: 'control',\n        path: amountPath(name, effect),\n        label: effect === 'gain' ? 'Gain amount' : 'Width amount',\n        group,\n      });\n  }\n  // Live behavior \u2014 submit edits through the acknowledged session.\n  function onControl(session, path, value) {\n    session.transaction((graph) => applySlot(graph, path, value));\n  }\n  function paint(ui) {\n    for (const component of view) ui[component.type](component.path, component);\n  }\n  // Host hooks \u2014 live controls call onControl; paint renders accepted state.\n  return { graph, view, paint, onControl, reconcile: reconcileSlots };\n}\n";

  // packages/manifold/examples/fx-slot-swap.mjs
  var SLOT = Object.freeze({
    slotA: { source: 4, gain: 6, gate: 7, mix: 8, width: 14, widthGate: 15 },
    slotB: { source: 8, gain: 10, gate: 11, mix: 12, width: 16, widthGate: 17 }
  });
  var source6 = source5;

  // packages/manifold/examples/ui-nacre-source.generated.mjs
  var source7 = "// Nacre processes incoming audio. Studio's separate Input graph supplies test sounds.\nimport {\n  createEffect,\n  phaseVocoder,\n  svf,\n  waveShaper,\n  granulator,\n  crossfader,\n  gain,\n} from '@shamanicarts/manifold';\n\n// Prism Bend is a reusable Device. Enter its node in Studio to inspect the filter and exciter.\nconst prismBend = createEffect({ id: 'prism-bend', name: 'Prism Bend' });\nconst contour = prismBend.add('contour', svf);\nconst exciter = prismBend.add('exciter', waveShaper);\ncontour.configure({ mode: 0, resonance: 0.75 });\nprismBend.control('edge', contour.parameters.cutoff, {\n  label: 'Prism edge \xB7 Hz',\n  min: 100,\n  max: 12000,\n  default: 4800,\n  unit: 'Hz',\n  style: {\n    accent: '#7cf2e4',\n    background: '#123f4b',\n    text: '#edfffc',\n  },\n});\nprismBend.control('heat', exciter.parameters.driveDb, {\n  label: 'Prism heat \xB7 dB',\n  min: 0,\n  max: 40,\n  default: 8,\n  unit: 'dB',\n  style: {\n    accent: '#ff9c6f',\n    background: '#632943',\n    text: '#fff0e8',\n  },\n});\n\nprismBend.connect(prismBend.inputs.audio, contour.inputs.audio);\nprismBend.connect(contour.outputs.out, exciter.inputs.audio);\nprismBend.connect(exciter.outputs.out, prismBend.outputs.audio);\nprismBend.place(contour, { x: 240, y: 0 });\nprismBend.place(exciter, { x: 480, y: 0 });\n\n// 'effect' is our JavaScript name for this Device; 'nacre' is its stable authored identity.\nconst effect = createEffect({ id: 'nacre', name: 'Nacre' });\nconst spectral = effect.add('spectral', phaseVocoder);\nconst focus = effect.add('focus', svf);\nconst shaper = effect.add('shaper', waveShaper);\nconst prism = effect.add('prism-bend', prismBend);\nconst memory = effect.add('memory', granulator);\nconst mix = effect.add('mix', crossfader);\nconst bypass = effect.add('bypass', crossfader);\nconst output = effect.add('output', gain);\n\n// Initial sound: FFT pitch displacement, bandpass focus, excitation and granular memory.\nspectral.configure({ wetMix: 1, fftOrder: 11 });\nfocus.configure({ mode: 1 }); // Bandpass selects the material to excite.\nshaper.configure({ postFilterHz: 10000, outputDb: -8 });\nmemory.configure({ density: 32, position: 0.04, pitch: 0, enabled: 1 });\nmix.configure({ curve: 0 });\nbypass.configure({ curve: 0 });\n\n// Public controls feed the Inspector, physical panel and visual parameter references.\neffect.control('focus', focus.parameters.cutoff, {\n  label: 'Spectral focus \xB7 Hz',\n  min: 160,\n  max: 10000,\n  default: 2400,\n  unit: 'Hz',\n  style: {\n    accent: '#62dce5',\n    background: '#123958',\n    text: '#edf8f6',\n  },\n});\neffect.control('shift', spectral.parameters.pitchSemitones, {\n  label: 'Displacement \xB7 semitones',\n  min: -12,\n  max: 12,\n  default: 7,\n  unit: 'semitones',\n  style: {\n    accent: '#f295d8',\n    background: '#402b6c',\n    text: '#f9edf8',\n  },\n});\neffect.control('drive', shaper.parameters.driveDb, {\n  label: 'Excitation \xB7 dB',\n  min: 0,\n  max: 40,\n  default: 18,\n  unit: 'dB',\n  style: {\n    accent: '#f78d68',\n    background: '#63203e',\n    text: '#fff0e8',\n  },\n});\neffect.control('resonance', focus.parameters.resonance, {\n  label: 'Coherence',\n  min: 0.1,\n  max: 1,\n  default: 0.58,\n  style: {\n    accent: '#eaca71',\n    background: '#485230',\n    text: '#fff5d8',\n  },\n});\neffect.control('mix', mix.parameters.position, {\n  label: 'Transmutation \xB7 dry / wet',\n  min: -1,\n  max: 1,\n  default: 0.64,\n  style: {\n    accent: '#a6a0fa',\n    background: '#2b315e',\n    text: '#f1f0fc',\n  },\n});\neffect.control('output', output.parameters.level, {\n  label: 'Output',\n  min: 0,\n  max: 1,\n  default: 0.64,\n  style: {\n    accent: '#cbd6f3',\n    background: '#40466d',\n    text: '#f3f6fa',\n  },\n});\neffect.control('afterimage', memory.parameters.wetMix, {\n  label: 'Afterimage \xB7 dry / memory',\n  min: 0,\n  max: 1,\n  default: 0.22,\n  style: {\n    accent: '#ef79c5',\n    background: '#4b244e',\n    text: '#fff0fa',\n  },\n});\neffect.control('hold', memory.parameters.freeze, {\n  label: 'Memory \xB7 capture / hold',\n  min: 0,\n  max: 1,\n  default: 0,\n  style: {\n    accent: '#deb7e6',\n    background: '#35243f',\n    text: '#f5edf5',\n  },\n});\neffect.control('grain-size', memory.parameters.grainSize, {\n  label: 'Memory grain \xB7 ms',\n  min: 15,\n  max: 300,\n  default: 85,\n  unit: 'ms',\n  style: {\n    accent: '#8de5d7',\n    background: '#174149',\n    text: '#effffd',\n  },\n});\neffect.control('scatter', memory.parameters.spray, {\n  label: 'Memory scatter',\n  min: 0,\n  max: 1,\n  default: 0.28,\n  style: {\n    accent: '#f2a6e6',\n    background: '#47274b',\n    text: '#fff0fc',\n  },\n});\neffect.control('active', bypass.parameters.position, {\n  label: 'Processor \xB7 bypass / engaged',\n  min: -1,\n  max: 1,\n  default: 1,\n  style: {\n    accent: '#deb7e6',\n    background: '#35243f',\n    text: '#f5edf5',\n  },\n});\neffect.control('curve', shaper.parameters.curve, {\n  label: 'Nonlinearity',\n  min: 0,\n  max: 6,\n  default: 0,\n  style: {\n    accent: '#deb7e6',\n    background: '#35243f',\n    text: '#f5edf5',\n  },\n});\n\n// Wet path. The same Rust processors execute this graph in every audio host.\neffect.connect(effect.inputs.audio, spectral.inputs.audio);\neffect.connect(spectral.outputs.out, focus.inputs.audio);\neffect.connect(focus.outputs.out, shaper.inputs.audio);\neffect.connect(shaper.outputs.out, prism.inputs.audio);\neffect.connect(prism.outputs.audio, memory.inputs.audio);\n\n// Blend with the dry input, then provide bypass and output level.\neffect.connect(effect.inputs.audio, mix.inputs.a);\neffect.connect(memory.outputs.out, mix.inputs.b);\neffect.connect(effect.inputs.audio, bypass.inputs.a);\neffect.connect(mix.outputs.out, bypass.inputs.b);\neffect.connect(bypass.outputs.out, output.inputs.audio);\neffect.connect(output.outputs.out, effect.outputs.audio);\n\n// Authored canvas positions remain editable in Studio.\neffect.place(spectral, { x: 240, y: 0 });\neffect.place(focus, { x: 480, y: 0 });\neffect.place(shaper, { x: 720, y: 0 });\neffect.place(prism, { x: 960, y: 0 });\neffect.place(memory, { x: 1200, y: 0 });\neffect.place(mix, { x: 720, y: 350 });\neffect.place(bypass, { x: 960, y: 350 });\neffect.place(output, { x: 1200, y: 350 });\n\nexport default effect;\n";

  // packages/manifold/examples/ui-orbit-source.generated.mjs
  var source8 = `import { createDevice, audio, extendedOscillator, svf } from '@shamanicarts/manifold';

// Orbit: an eight-voice drone with its own playable face. Rust makes the
// sound; the face only reads and sets its controls.
const device = createDevice({ id: 'orbit', name: 'Orbit' });
device.output('audio', audio.stereo);

const voice = device.add('voice', extendedOscillator);
const filter = device.add('filter', svf);
voice.configure({ unisonVoices: 8 });

const orbit = { accent: '#a5c4c6', background: '#202830', text: '#dbe4ec' };
device.control('waveform', voice.parameters.waveform, {
  label: 'Waveform',
  min: 0,
  max: 7,
  default: 7,
  group: 'Orbit',
  style: orbit,
});
device.control('pitch', voice.parameters.frequency, {
  label: 'Pitch',
  min: 55,
  max: 880,
  default: 110,
  unit: 'Hz',
  group: 'Orbit',
  style: orbit,
});
device.control('detune', voice.parameters.detuneCents, {
  label: 'Detune',
  min: 0,
  max: 100,
  default: 18,
  unit: 'cents',
  group: 'Orbit',
  style: orbit,
});
device.control('spread', voice.parameters.stereoSpread, {
  label: 'Stereo spread',
  min: 0,
  max: 1,
  default: 0.7,
  group: 'Orbit',
  style: orbit,
});
device.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff',
  min: 80,
  max: 8000,
  default: 1200,
  unit: 'Hz',
  group: 'Orbit',
  style: orbit,
});
device.control('resonance', filter.parameters.resonance, {
  label: 'Resonance',
  min: 0.1,
  max: 1,
  default: 0.5,
  group: 'Orbit',
  style: orbit,
});
device.control('drive', voice.parameters.drive, {
  label: 'Drive',
  min: 0,
  max: 10,
  default: 1.4,
  group: 'Orbit',
  style: orbit,
});
device.control('level', voice.parameters.level, {
  label: 'Output',
  min: 0,
  max: 0.3,
  default: 0.08,
  group: 'Orbit',
  style: orbit,
});

device.connect(voice.outputs.out, filter.inputs.audio);
device.connect(filter.outputs.out, device.outputs.audio);

// Presentation layout \u2014 percentages inside the control panel, independent of DSP.
// Arrange controls in the studio, or edit these positions directly.
const presentationLayout = [
  { path: '/waveform', x: 4, y: 13, width: 28, label: 'Waveform' },
  { path: '/pitch', x: 37, y: 13, width: 28, label: 'Pitch' },
  { path: '/detune', x: 70, y: 13, width: 26, label: 'Detune' },
  { path: '/cutoff', x: 4, y: 41, width: 28, label: 'Brightness' },
  { path: '/resonance', x: 37, y: 41, width: 28 },
  { path: '/spread', x: 4, y: 69, width: 28, label: 'Stereo width' },
  { path: '/drive', x: 37, y: 69, width: 28 },
  { path: '/level', x: 70, y: 69, width: 26 },
];

// The view explicitly imports the graphics library and Manifold's existing kit.
// Its API reads the same named controls; there is no audio implementation here.
const webViewSource = \`import * as THREE from 'three';
import { mountControlPanel } from '@manifold/ui-web/control-panel';

export default function createView() {
  return {
    mount(element, api) {
      element.innerHTML = \\\`
        <div class="orbit-face">
          <style>
            .orbit-face{height:100%;background:oklch(18% .009 240);color:oklch(91% .01 230);font-family:system-ui,sans-serif;display:flex;flex-direction:column;overflow:hidden;container-type:inline-size}
            .orbit-face *{box-sizing:border-box}
            .orbit-head{display:flex;align-items:center;justify-content:space-between;padding:18px 24px 14px;border-bottom:1px solid #2b333d;flex-shrink:0}
            .orbit-brand{display:flex;align-items:baseline;gap:12px}.orbit-name{font-size:23px;font-weight:550;letter-spacing:.19em;line-height:1.2}.orbit-sub{font-size:10px;color:#8b9ba9;letter-spacing:.04em}.orbit-mark{font-size:10px;letter-spacing:.14em;color:#8b9ba9}
            .orbit-scene{flex:1;min-height:90px;position:relative;background:#11171e}
            .orbit-scene canvas{width:100%;height:100%;display:block;touch-action:none;cursor:grab}
            .orbit-scene[data-held=true] canvas{cursor:grabbing}
            .orbit-note{position:absolute;left:24px;top:20px;pointer-events:none}.orbit-note strong{display:block;font-size:44px;font-weight:350;letter-spacing:-.04em;line-height:1}.orbit-note small{display:block;margin-top:8px;color:#92a9bb;font-size:11px;font-variant-numeric:tabular-nums}
            .orbit-axis{position:absolute;left:24px;bottom:14px;font-size:10px;color:#8597a8;pointer-events:none}
            .orbit-coordinate{position:absolute;right:24px;bottom:14px;font-size:10px;color:#93b6c7;pointer-events:none;font-variant-numeric:tabular-nums}
            .orbit-panel{height:250px;flex-shrink:0;border-top:1px solid #2b333d;background:oklch(21% .009 240);position:relative}
            .orbit-row{position:absolute;left:4%;right:4%;font-size:9px;letter-spacing:.16em;color:#7f92a4;pointer-events:none;border-top:1px solid #303a44;padding-top:5px;line-height:1}
            .orbit-row-source{top:4%;border:0;padding-top:0}.orbit-row-filter{top:34%}.orbit-row-space{top:62%}
            .orbit-foot{height:30px;display:flex;align-items:center;justify-content:space-between;padding:0 24px;font-size:9px;letter-spacing:.06em;color:#8999a8;border-top:1px solid #2b333d;flex-shrink:0}
            .orbit-output{display:flex;align-items:center;gap:10px;font-variant-numeric:tabular-nums}.orbit-meter{width:50px;height:3px;background:#303d49;overflow:hidden}.orbit-meter i{display:block;height:100%;background:#a5c4c6;transform-origin:left;transform:scaleX(0);transition:transform 120ms ease-out}
            .orbit-face [role=slider] canvas{width:100%;height:100%;display:block}.orbit-face [role=slider]{border-radius:4px;transition:background 120ms ease-out;cursor:ew-resize}
            .orbit-face [role=slider]:hover{background:rgba(165,196,198,.04)}.orbit-face [role=slider]:focus-visible,.orbit-face select:focus-visible,.orbit-scene canvas:focus-visible{outline:2px solid #a5c4c6;outline-offset:3px}
            .orbit-face select:hover{border-color:#93acbc!important}.orbit-face select{cursor:pointer}
            .orbit-help{position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%)}
            .orbit-compact .orbit-head{padding:12px 20px 10px}.orbit-compact .orbit-name{font-size:20px}.orbit-compact .orbit-note{top:12px;left:20px}.orbit-compact .orbit-note strong{font-size:32px}.orbit-compact .orbit-panel{height:216px}.orbit-compact .orbit-scene{min-height:60px}.orbit-compact .orbit-axis{left:20px;bottom:10px}.orbit-compact .orbit-coordinate{right:20px;bottom:10px}.orbit-compact .orbit-foot{height:25px;padding:0 20px}.orbit-compact .orbit-note small{margin-top:5px}
            @container(max-width:430px){.orbit-sub,.orbit-mark{display:none}.orbit-coordinate{display:none}.orbit-head{padding-left:16px;padding-right:16px}.orbit-note,.orbit-compact .orbit-note{left:16px}.orbit-axis,.orbit-compact .orbit-axis{left:16px}}
            @media(prefers-reduced-motion:reduce){.orbit-meter i,.orbit-face [role=slider]{transition:none}}
          </style>
          <div class="orbit-head"><div class="orbit-brand"><span class="orbit-name">ORBIT</span><span class="orbit-sub">Unison synthesizer</span></div><span class="orbit-mark">MANIFOLD</span></div>
          <div class="orbit-scene"><div class="orbit-note"><strong></strong><small></small></div><span class="orbit-axis">Drag pitch + brightness \xB7 Shift for fine</span><span class="orbit-coordinate"></span><span class="orbit-help" id="orbit-pad-help">Left and right arrows change pitch. Up and down arrows change brightness. Hold Shift for fine adjustment.</span></div>
          <div class="orbit-panel"></div>
          <div class="orbit-foot"><span class="orbit-voices"></span><span class="orbit-output"><span class="orbit-meter" aria-hidden="true"><i></i></span><span class="orbit-energy">\u2212\u221E dB</span></span></div>
        </div>\\\`;
      const face = element.querySelector('.orbit-face');
      const surface = face.querySelector('.orbit-scene');
      const controlElement = face.querySelector('.orbit-panel');
      const pitchPath = '/pitch', cutoffPath = '/cutoff';
      const number = value => value.toFixed(value < 100 ? 1 : 0);
      const panel = mountControlPanel(controlElement, api, {
        height: 44, fontSize: 11, showChoiceLabels: true, accent: '#a5c4c6', background: '#28343e', text: '#dbe4ec',
        scales: { [pitchPath]: 'log', [cutoffPath]: 'log' },
        formatters: {
          [pitchPath]: value => number(value) + ' Hz',
          [cutoffPath]: value => value >= 1000 ? (value / 1000).toFixed(2) + ' kHz' : Math.round(value) + ' Hz',
          '/detune': value => number(value) + ' ct',
          '/spread': value => Math.round(value * 100) + '%',
          '/drive': value => value.toFixed(2),
          '/level': value => value > 0 ? (20 * Math.log10(value)).toFixed(1) + ' dB' : '\u2212\u221E dB',
        },
      });
      for (const [name, title] of [['source', 'SOURCE'], ['filter', 'FILTER'], ['space', 'SPACE / OUTPUT']]) {
        const label = document.createElement('div');
        label.className = 'orbit-row orbit-row-' + name; label.textContent = title; controlElement.append(label);
      }

      // The sculpture shows actual pitch, brightness, unison and output energy.
      const scene = new THREE.Scene(); scene.background = new THREE.Color('#11171e');
      const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 50); camera.position.set(0, 0, 4.8);
      const renderer = new THREE.WebGLRenderer({ antialias: true }); renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
      const canvas = renderer.domElement; canvas.tabIndex = 0;
      canvas.setAttribute('role', 'group'); canvas.setAttribute('aria-label', 'Orbit pitch and brightness pad');
      const help = face.querySelector('.orbit-help'); help.id = 'orbit-pad-' + crypto.randomUUID();
      canvas.setAttribute('aria-describedby', help.id); surface.prepend(canvas);
      scene.add(new THREE.HemisphereLight('#d1e6ed', '#19232e', 2.2));
      const light = new THREE.DirectionalLight('#b2d6db', 4); light.position.set(2, 3, 4); scene.add(light);
      const rim = new THREE.DirectionalLight('#748fae', 3); rim.position.set(-3, 1, -2); scene.add(rim);
      const body = new THREE.Group(); body.position.x = .5; scene.add(body);
      const resources = [], keep = resource => { resources.push(resource); return resource; };
      const core = new THREE.Mesh(keep(new THREE.IcosahedronGeometry(.49, 1)),
        keep(new THREE.MeshStandardMaterial({ color: '#719ba8', roughness: .28, metalness: .8, flatShading: true })));
      body.add(core);
      const shell = new THREE.Mesh(keep(new THREE.IcosahedronGeometry(.55, 1)),
        keep(new THREE.MeshBasicMaterial({ color: '#8cabb9', wireframe: true, transparent: true, opacity: .26 })));
      body.add(shell);
      const rings = [];
      for (let index = 0; index < 8; index++) {
        const ring = new THREE.Mesh(keep(new THREE.TorusGeometry(.77 + index * .065, .0045 + index * .0007, 6, 120)),
          keep(new THREE.MeshStandardMaterial({ color: index % 2 ? '#9aafbb' : '#a5c4c6', roughness: .35, metalness: .65 })));
        ring.rotation.set(index * .24, index * .16, 0); body.add(ring); rings.push(ring);
      }
      const note = face.querySelector('.orbit-note strong'), hz = face.querySelector('.orbit-note small');
      const names = ['C', 'C\u266F', 'D', 'D\u266F', 'E', 'F', 'F\u266F', 'G', 'G\u266F', 'A', 'A\u266F', 'B'];
      const motion = matchMedia('(prefers-reduced-motion: reduce)');
      let targetY = 0, targetZ = 0;
      function update() {
        const pitch = api.value(pitchPath), cutoff = api.value(cutoffPath);
        const voices = api.value('/voices') ?? 8;
        const midi = Math.round(69 + 12 * Math.log2(pitch / 440));
        note.textContent = names[((midi % 12) + 12) % 12] + (Math.floor(midi / 12) - 1);
        hz.textContent = pitch.toFixed(1) + ' Hz';
        face.querySelector('.orbit-coordinate').textContent = Math.round(cutoff) + ' Hz brightness';
        face.querySelector('.orbit-voices').textContent = voices + ' voices';
        targetY = Math.log(cutoff / 80) / Math.log(100) * 1.8;
        targetZ = (Math.log(pitch / 55) / Math.log(16) - .5) * .8;
        rings.forEach((ring, index) => { ring.visible = index < voices; ring.rotation.x = index * (.08 + api.value('/detune') / 150); });
        canvas.dataset.pitch = String(pitch); canvas.dataset.cutoff = String(cutoff);
      }

      // Relative gestures preserve the sound on contact. All edits use live bindings.
      let held = null, anchor;
      function move(event) {
        if (event.pointerId !== held) return;
        const rect = canvas.getBoundingClientRect(), fine = event.shiftKey ? .15 : 1;
        const dx = (event.clientX - anchor.x) / rect.width * fine;
        const dy = (anchor.y - event.clientY) / rect.height * fine;
        api.set(pitchPath, Math.max(55, Math.min(880, anchor.pitch * Math.pow(16, dx)))).catch(console.error);
        api.set(cutoffPath, Math.max(80, Math.min(8000, anchor.cutoff * Math.pow(100, dy)))).catch(console.error);
      }
      const down = event => {
        if (held !== null || event.button !== 0) return;
        held = event.pointerId; anchor = {x:event.clientX,y:event.clientY,pitch:api.value(pitchPath),cutoff:api.value(cutoffPath)};
        canvas.focus({preventScroll:true}); canvas.setPointerCapture(held); surface.dataset.held = 'true';
      };
      const cancel = () => { held = null; surface.dataset.held = 'false'; };
      const up = event => { if (event.pointerId !== held) return; move(event); if(canvas.hasPointerCapture(held))canvas.releasePointerCapture(held); cancel(); };
      const key = event => {
        const direction = {ArrowRight:1,ArrowLeft:-1,ArrowUp:1,ArrowDown:-1}[event.key];
        if (!direction) return; event.preventDefault();
        const path = event.key === 'ArrowRight' || event.key === 'ArrowLeft' ? pitchPath : cutoffPath;
        const min = path === pitchPath ? 55 : 80, max = path === pitchPath ? 880 : 8000;
        const value = api.value(path) * Math.pow(2, direction / (event.shiftKey ? 120 : 12));
        api.set(path, Math.max(min, Math.min(max, value))).catch(console.error);
      };
      const events = {pointerdown:down,pointermove:move,pointerup:up,pointercancel:cancel,lostpointercapture:cancel,keydown:key};
      for (const [name, handler] of Object.entries(events)) canvas.addEventListener(name, handler);
      const resize = new ResizeObserver(() => {
        face.classList.toggle('orbit-compact', element.clientHeight < 470);
        camera.aspect = surface.clientWidth / Math.max(1, surface.clientHeight);
        camera.position.z = Math.max(4.8, 1.7 / (Math.tan(camera.fov * Math.PI / 360) * camera.aspect));
        body.position.x = Math.min(.55, Math.tan(camera.fov * Math.PI / 360) * camera.position.z * camera.aspect * .18);
        camera.updateProjectionMatrix();
        renderer.setSize(surface.clientWidth, surface.clientHeight, false);
      });
      resize.observe(element); resize.observe(surface);
      const meter = face.querySelector('.orbit-meter i'), energy = face.querySelector('.orbit-energy');
      renderer.setAnimationLoop(() => {
        const rms = api.analysis()?.rms ?? 0, db = rms > 0 ? 20 * Math.log10(rms) : -Infinity;
        const easing = motion.matches ? 1 : .18;
        body.rotation.y += (targetY - body.rotation.y) * easing;
        body.rotation.z += (targetZ - body.rotation.z) * easing;
        core.scale.setScalar(motion.matches ? 1 : 1 + Math.min(.08, rms));
        energy.textContent = Number.isFinite(db) ? db.toFixed(1) + ' dB' : '\u2212\u221E dB';
        meter.style.transform = 'scaleX(' + Math.max(0, Math.min(1, (db + 60) / 60)) + ')';
        renderer.render(scene, camera);
      });
      return { update, dispose() {
        panel.dispose(); resize.disconnect(); renderer.setAnimationLoop(null);
        for (const [name, handler] of Object.entries(events)) canvas.removeEventListener(name, handler);
        resources.forEach(resource => resource.dispose()); renderer.dispose(); renderer.forceContextLoss(); face.remove();
      } };
    },
  };
}
\`;

// The plug-in face: its own module and layout, saved with this project.
device.webView({
  role: 'instrument',
  height: 520,
  dependencies: { three: '0.184.0', '@manifold/ui-web/control-panel': '0.1.0' },
  layout: presentationLayout,
  source: webViewSource,
});

export default device;
`;

  // packages/manifold/examples/ui-three-tone-source.generated.mjs
  var source9 = "import { createDevice, audio, oscillator, svf } from '@shamanicarts/manifold';\n\n// Drag the tone in 3D: left\u2013right sets its pitch, up\u2013down its brightness.\nconst device = createDevice({ id: 'three-tone', name: 'Three.js tone' });\ndevice.output('audio', audio.stereo);\n\nconst voice = device.add('voice', oscillator);\nconst filter = device.add('filter', svf);\nvoice.configure({ waveform: 1 });\nfilter.configure({ resonance: 0.6 });\n\nconst sound = { accent: '#38bdf8' };\ndevice.control('pitch', voice.parameters.frequency, {\n  label: 'Pitch',\n  min: 55,\n  max: 880,\n  default: 220,\n  unit: 'Hz',\n  group: 'Sound',\n  style: sound,\n});\ndevice.control('cutoff', filter.parameters.cutoff, {\n  label: 'Cutoff',\n  min: 80,\n  max: 8000,\n  default: 2400,\n  unit: 'Hz',\n  group: 'Sound',\n  style: sound,\n});\ndevice.control('level', voice.parameters.level, {\n  label: 'Level',\n  min: 0,\n  max: 0.3,\n  default: 0.12,\n  group: 'Sound',\n  style: sound,\n});\n\ndevice.connect(voice.outputs.out, filter.inputs.audio);\ndevice.connect(filter.outputs.out, device.outputs.audio);\n\n// The face is its own module, with an exact dependency on three. The web\n// host bundles it; it never runs on the audio or control thread.\nconst webViewSource = `import * as THREE from 'three';\n\nexport default function createView() {\n  return {\n    mount(element, api) {\n      // Scene \u2014 replace these shapes/materials to make the instrument yours.\n      const palette = { background: '#101b29', tone: '#38bdf8', rail: '#354259' };\n      const scene = new THREE.Scene();\n      scene.background = new THREE.Color(palette.background);\n      const camera = new THREE.OrthographicCamera(-1.6, 1.6, 1.2, -1.2, 0.1, 20);\n      camera.position.set(0, 0, 5);\n      const renderer = new THREE.WebGLRenderer({ antialias: true });\n      renderer.setPixelRatio(Math.min(devicePixelRatio, 2));\n      const canvas = renderer.domElement;\n      canvas.setAttribute('aria-label', 'Three.js pitch and cutoff surface');\n      canvas.style.cssText = 'width:100%;height:100%;display:block;touch-action:none';\n      element.append(canvas);\n\n      const geometry = new THREE.IcosahedronGeometry(0.18, 1);\n      const material = new THREE.MeshNormalMaterial();\n      const tone = new THREE.Mesh(geometry, material);\n      scene.add(tone);\n      const railGeometry = new THREE.PlaneGeometry(2.8, 1.8);\n      const railMaterial = new THREE.MeshBasicMaterial({ color: palette.rail, wireframe: true });\n      scene.add(new THREE.Mesh(railGeometry, railMaterial));\n      const glowGeometry = new THREE.RingGeometry(0.26, 0.28, 48);\n      const glowMaterial = new THREE.MeshBasicMaterial({ color: palette.tone });\n      const glow = new THREE.Mesh(glowGeometry, glowMaterial);\n      scene.add(glow);\n\n      // The device's control paths: the scene and the sliders read the same values.\n      const pitch = '/pitch';\n      const cutoff = '/cutoff';\n      const unit = (value, low, high) => Math.log(value / low) / Math.log(high / low);\n      function update() {\n        tone.position.x = (unit(api.value(pitch), 55, 880) - 0.5) * 2.8;\n        tone.position.y = (unit(api.value(cutoff), 80, 8000) - 0.5) * 1.8;\n        glow.position.copy(tone.position);\n        canvas.dataset.pitch = String(api.value(pitch));\n        canvas.dataset.cutoff = String(api.value(cutoff));\n      }\n\n      // Gesture \u2014 ray projection keeps dragging correct at every aspect ratio.\n      const ray = new THREE.Raycaster();\n      const pointer = new THREE.Vector2();\n      const plane = new THREE.Plane(new THREE.Vector3(0, 0, 1), 0);\n      const point = new THREE.Vector3();\n      let held = null;\n      function move(event) {\n        if (event.pointerId !== held) return;\n        const rect = canvas.getBoundingClientRect();\n        pointer.set((event.clientX - rect.left) / rect.width * 2 - 1,\n          1 - (event.clientY - rect.top) / rect.height * 2);\n        ray.setFromCamera(pointer, camera);\n        ray.ray.intersectPlane(plane, point);\n        const x = Math.max(0, Math.min(1, point.x / 2.8 + 0.5));\n        const y = Math.max(0, Math.min(1, point.y / 1.8 + 0.5));\n        api.set(pitch, 55 * Math.pow(16, x)).catch(() => {});\n        api.set(cutoff, 80 * Math.pow(100, y)).catch(() => {});\n      }\n      function down(event) {\n        if (held !== null || event.button !== 0) return;\n        held = event.pointerId;\n        canvas.setPointerCapture(held);\n        move(event);\n      }\n      function up(event) {\n        if (event.pointerId !== held) return;\n        move(event);\n        if (canvas.hasPointerCapture(held)) canvas.releasePointerCapture(held);\n        held = null;\n      }\n      function cancel() { held = null; }\n      canvas.addEventListener('pointerdown', down);\n      canvas.addEventListener('pointermove', move);\n      canvas.addEventListener('pointerup', up);\n      canvas.addEventListener('pointercancel', cancel);\n      canvas.addEventListener('lostpointercapture', cancel);\n\n      const resize = new ResizeObserver(() => {\n        const width = Math.max(1, element.clientWidth);\n        const height = Math.max(1, element.clientHeight);\n        camera.left = -1.2 * width / height;\n        camera.right = 1.2 * width / height;\n        camera.updateProjectionMatrix();\n        renderer.setSize(width, height, false);\n      });\n      resize.observe(element);\n      renderer.setAnimationLoop(() => {\n        tone.rotation.y += 0.006;\n        const rms = api.analysis()?.rms ?? 0;\n        glow.scale.setScalar(1 + Math.min(1, rms * 8));\n        renderer.render(scene, camera);\n      });\n      return { update, dispose() {\n        resize.disconnect();\n        renderer.setAnimationLoop(null);\n        canvas.removeEventListener('pointerdown', down);\n        canvas.removeEventListener('pointermove', move);\n        canvas.removeEventListener('pointerup', up);\n        canvas.removeEventListener('pointercancel', cancel);\n        canvas.removeEventListener('lostpointercapture', cancel);\n        geometry.dispose(); material.dispose();\n        railGeometry.dispose(); railMaterial.dispose();\n        glowGeometry.dispose(); glowMaterial.dispose();\n        renderer.dispose(); renderer.forceContextLoss();\n        canvas.remove();\n      } };\n    },\n  };\n}`;\n\ndevice.webView({ source: webViewSource, dependencies: { three: '0.184.0' }, height: 300 });\n\nexport default device;\n";

  // packages/manifold/examples/ui-styled-tone-source.generated.mjs
  var source10 = "import { createDevice, audio, oscillator, svf } from '@shamanicarts/manifold';\n\n// A self-contained tone with a styled face: no audio input, one stereo output.\nconst device = createDevice({ id: 'styled-tone', name: 'Styled tone' });\ndevice.output('audio', audio.stereo);\n\nconst voice = device.add('voice', oscillator);\nconst filter = device.add('filter', svf);\n\n// The palette: edit these colors, then Apply live. Both renderers use them.\nconst sound = { accent: '#f59e0b', background: '#302313', text: '#fff7ed' };\nconst color = { accent: '#38bdf8', background: '#112a36', text: '#e0f2fe' };\n\ndevice.label('sound-title', 'Make a tone', { group: 'Sound', fontSize: 22, style: sound });\ndevice.control('waveform', voice.parameters.waveform, {\n  label: 'Waveform',\n  min: 0,\n  max: 3,\n  default: 1,\n  group: 'Sound',\n  style: sound,\n});\ndevice.control('pitch', voice.parameters.frequency, {\n  label: 'Pitch',\n  min: 55,\n  max: 880,\n  default: 220,\n  unit: 'Hz',\n  group: 'Sound',\n  style: sound,\n});\ndevice.control('level', voice.parameters.level, {\n  label: 'Level',\n  min: 0,\n  max: 0.3,\n  default: 0.12,\n  group: 'Sound',\n  style: sound,\n});\n\ndevice.label('filter-title', 'Shape its color', { group: 'Filter', fontSize: 22, style: color });\ndevice.control('cutoff', filter.parameters.cutoff, {\n  label: 'Cutoff',\n  min: 80,\n  max: 8000,\n  default: 2400,\n  unit: 'Hz',\n  group: 'Filter',\n  style: color,\n});\ndevice.control('resonance', filter.parameters.resonance, {\n  label: 'Resonance',\n  min: 0.1,\n  max: 1,\n  default: 0.6,\n  group: 'Filter',\n  style: color,\n});\n\ndevice.connect(voice.outputs.out, filter.inputs.audio);\ndevice.connect(filter.outputs.out, device.outputs.audio);\n\nexport default device;\n";

  // packages/manifold/examples/ui-reactive-tone-source.generated.mjs
  var source11 = "import { createDevice, audio, oscillator } from '@shamanicarts/manifold';\n\n// A sine whose face is drawn from its own sound: pitch and level shape the\n// drawing, the readout and the colors on every frame.\nconst device = createDevice({ id: 'reactive-tone', name: 'Reactive tone' });\ndevice.output('audio', audio.stereo);\n\nconst voice = device.add('voice', oscillator);\nvoice.configure({ waveform: 0 });\n\nconst pitch = device.control('pitch', voice.parameters.frequency, {\n  label: 'Pitch',\n  min: 55,\n  max: 880,\n  default: 220,\n  unit: 'Hz',\n});\nconst level = device.control('level', voice.parameters.level, {\n  label: 'Level',\n  min: 0,\n  max: 0.3,\n  default: 0.12,\n});\n\ndevice.connect(voice.outputs.out, device.outputs.audio);\n\n// The drawing shows a 10 ms window of the wave; it illustrates, it is not a scope.\nconst windowSeconds = 0.01;\n\ndevice.present((ui, live) => {\n  const hz = live.value(pitch);\n  const loudness = live.value(level);\n  const hot = loudness > 0.2;\n  const style = {\n    accent: hot ? '#fb7185' : '#34d399',\n    background: '#102b29',\n    text: '#ecfdf5',\n  };\n  const points = Array.from({ length: 257 }, (_, index) => {\n    const x = index / 256;\n    const wave = Math.sin(2 * Math.PI * hz * windowSeconds * x);\n    return [x, 0.5 - wave * (loudness / level.max) * 0.42];\n  });\n  ui.curve({ id: 'wave', label: 'Sine \xB7 10 ms', group: 'Drawing', points, height: 160, style });\n  ui.label(`${Math.round(hz)} Hz \xB7 ${loudness.toFixed(2)}`, {\n    id: 'readout',\n    group: 'Play',\n    fontSize: 22,\n    style,\n  });\n  ui.control(pitch, { group: 'Play', style });\n  ui.control(level, { group: 'Play', style });\n  // Conditional layout: this appears only while the tone is loud.\n  if (hot) ui.label('Hot', { id: 'hot', group: 'Play', style: { text: '#fb7185' } });\n});\n\nexport default device;\n";

  // packages/manifold/examples/layered-looper-source.generated.mjs
  var source12 = "import { createEffect, loopCapture, sum2 } from '@shamanicarts/manifold';\n\n// Four loop layers record the same input. Each layer has its own record, play,\n// overdub, speed and direction; the layers are summed with the dry signal.\n// Add a layer by adding another loop and summing it in, from code or the graph.\nconst effect = createEffect({ id: 'layered-looper', name: 'Layered looper' });\n\nconst one = effect.add('layer-1', loopCapture);\nconst two = effect.add('layer-2', loopCapture);\nconst three = effect.add('layer-3', loopCapture);\nconst four = effect.add('layer-4', loopCapture);\nconst withOne = effect.add('with-1', sum2);\nconst withTwo = effect.add('with-2', sum2);\nconst withThree = effect.add('with-3', sum2);\nconst withFour = effect.add('with-4', sum2);\n\n// Each layer plays only its loop; the dry signal is summed in once below.\none.configure({ loopMix: 1 });\ntwo.configure({ loopMix: 1 });\nthree.configure({ loopMix: 1 });\nfour.configure({ loopMix: 1 });\n\neffect.control('record-1', one.parameters.record, { label: 'Record', min: 0, max: 1, default: 0, group: 'Layer 1' });\neffect.control('play-1', one.parameters.play, { label: 'Play', min: 0, max: 1, default: 0, group: 'Layer 1' });\neffect.control('overdub-1', one.parameters.overdub, { label: 'Overdub', min: 0, max: 1, default: 0, group: 'Layer 1' });\neffect.control('speed-1', one.parameters.speed, { label: 'Speed', min: 0.25, max: 2, default: 1, group: 'Layer 1' });\neffect.control('reverse-1', one.parameters.reverse, { label: 'Reverse', min: 0, max: 1, default: 0, group: 'Layer 1' });\n\neffect.control('record-2', two.parameters.record, { label: 'Record', min: 0, max: 1, default: 0, group: 'Layer 2' });\neffect.control('play-2', two.parameters.play, { label: 'Play', min: 0, max: 1, default: 0, group: 'Layer 2' });\neffect.control('overdub-2', two.parameters.overdub, { label: 'Overdub', min: 0, max: 1, default: 0, group: 'Layer 2' });\neffect.control('speed-2', two.parameters.speed, { label: 'Speed', min: 0.25, max: 2, default: 1, group: 'Layer 2' });\neffect.control('reverse-2', two.parameters.reverse, { label: 'Reverse', min: 0, max: 1, default: 0, group: 'Layer 2' });\n\neffect.control('record-3', three.parameters.record, { label: 'Record', min: 0, max: 1, default: 0, group: 'Layer 3' });\neffect.control('play-3', three.parameters.play, { label: 'Play', min: 0, max: 1, default: 0, group: 'Layer 3' });\neffect.control('overdub-3', three.parameters.overdub, { label: 'Overdub', min: 0, max: 1, default: 0, group: 'Layer 3' });\neffect.control('speed-3', three.parameters.speed, { label: 'Speed', min: 0.25, max: 2, default: 1, group: 'Layer 3' });\neffect.control('reverse-3', three.parameters.reverse, { label: 'Reverse', min: 0, max: 1, default: 0, group: 'Layer 3' });\n\neffect.control('record-4', four.parameters.record, { label: 'Record', min: 0, max: 1, default: 0, group: 'Layer 4' });\neffect.control('play-4', four.parameters.play, { label: 'Play', min: 0, max: 1, default: 0, group: 'Layer 4' });\neffect.control('overdub-4', four.parameters.overdub, { label: 'Overdub', min: 0, max: 1, default: 0, group: 'Layer 4' });\neffect.control('speed-4', four.parameters.speed, { label: 'Speed', min: 0.25, max: 2, default: 1, group: 'Layer 4' });\neffect.control('reverse-4', four.parameters.reverse, { label: 'Reverse', min: 0, max: 1, default: 0, group: 'Layer 4' });\n\neffect.connect(effect.inputs.audio, one.inputs.audio);\neffect.connect(effect.inputs.audio, two.inputs.audio);\neffect.connect(effect.inputs.audio, three.inputs.audio);\neffect.connect(effect.inputs.audio, four.inputs.audio);\neffect.connect(effect.inputs.audio, withOne.inputs.a);\neffect.connect(one.outputs.out, withOne.inputs.b);\neffect.connect(withOne.outputs.out, withTwo.inputs.a);\neffect.connect(two.outputs.out, withTwo.inputs.b);\neffect.connect(withTwo.outputs.out, withThree.inputs.a);\neffect.connect(three.outputs.out, withThree.inputs.b);\neffect.connect(withThree.outputs.out, withFour.inputs.a);\neffect.connect(four.outputs.out, withFour.inputs.b);\neffect.connect(withFour.outputs.out, effect.outputs.audio);\n\nexport default effect;\n";

  // packages/manifold/examples/arbitrary-io-source.generated.mjs
  var source13 = "import { createDevice, audio, gain } from '@shamanicarts/manifold';\n\n// A Device with buses of any width. Three channels and an optional mono input\n// come in; four independent channels and a mono send go out. Every channel is\n// routed by name: select picks channels of a bus or processor, join puts\n// channels of several sources together.\nconst device = createDevice({ id: 'arbitrary-io', name: 'Arbitrary I/O' });\nconst main = device.input('main', audio.channels(3), { name: 'Three-channel input' });\nconst aux = device.input('aux', audio.mono, { name: 'Optional mono input', optional: true });\nconst stems = device.output('stems', audio.channels(4), { name: 'Independent channels' });\nconst send = device.output('mono', audio.mono, { name: 'Mono send' });\n\nconst level = device.add('level', gain);\n\ndevice.control('level', level.parameters.level, { label: 'Send level', min: 0, max: 1, default: 0.5 });\n\n// The first two input channels pass through and feed the send.\ndevice.connect(main.select(0, 1), stems.select(0, 1));\ndevice.connect(main.select(0, 1), level.inputs.audio);\n// The third input channel and the optional input pass through as their own pair.\ndevice.connect(audio.join(main.select(2), aux), stems.select(2, 3));\n// The send plays the left channel of the level.\ndevice.connect(level.outputs.out.select(0), send);\n\nexport default device;\n";

  // packages/manifold/examples/primitive-library.mjs
  function literal5(value, indent = "", room = 72) {
    if (typeof value === "string") return `'${value.replace(/\\/g, "\\\\").replace(/'/g, "\\'")}'`;
    if (Array.isArray(value)) return `[${value.map((item) => literal5(item, indent)).join(", ")}]`;
    if (value && typeof value === "object") {
      const entries = Object.entries(value).map(
        ([key, item]) => `${/^[A-Za-z_$][\w$]*$/.test(key) ? key : literal5(key)}: ${literal5(item, indent + "  ")}`
      );
      const line = `{ ${entries.join(", ")} }`;
      if (!entries.length) return "{}";
      return line.length + indent.length <= room ? line : `{
${entries.map((e) => `${indent}  ${e},`).join("\n")}
${indent}}`;
    }
    return String(value);
  }
  function comment(text) {
    const lines = [];
    let line = "//";
    for (const word of text.split(/\s+/)) {
      if (line.length + word.length + 1 > 80 && line !== "//") {
        lines.push(line);
        line = "//";
      }
      line += " " + word;
    }
    return [...lines, line];
  }
  function program(id, label2, description, nodes, connections, { reference: reference2 = null, network = null } = {}) {
    const camel = (type) => type.replace(/[.-]([a-z])/g, (_, letter) => letter.toUpperCase());
    const access2 = (base, key) => /^[A-Za-z_$][\w$]*$/.test(key) ? `${base}.${key}` : `${base}[${JSON.stringify(key)}]`;
    const midiInput2 = nodes.find((spec) => spec.type === "midi-input");
    const processors = nodes.filter((spec) => spec !== midiInput2);
    const audioIn = connections.some(([from]) => from === 1);
    const kind = audioIn && !midiInput2 ? "effect" : midiInput2 && !audioIn ? "instrument" : "device";
    const factory = { effect: "createEffect", instrument: "createInstrument", device: "createDevice" }[kind];
    const definitions2 = [...new Set(processors.map((spec) => camel(spec.type)))];
    const variable = (spec) => camel(spec.name === "node" ? spec.type : spec.name);
    for (const spec of processors)
      if (definitions2.includes(variable(spec)) || ["audio", kind].includes(variable(spec)))
        throw new Error(`${id}: processor name ${spec.name} hides an import; give it its own name`);
    const keyOf = (spec) => spec.name === "node" ? spec.type : spec.name;
    const names = new Map(processors.map((spec) => [spec.id, variable(spec)]));
    const parameterNames = processors.flatMap((spec) => (WORKSPACE_TYPES[spec.type].parameters ?? []).map((p) => p.name));
    const lines = [];
    const controls = [];
    let tone2 = false;
    for (const spec of processors) {
      const name3 = names.get(spec.id);
      const contract = WORKSPACE_TYPES[spec.type];
      const configuration = Object.fromEntries(
        Object.entries(PORT_CATALOG[spec.type].configuration).filter(([, field2]) => spec.args?.[field2.argument] !== void 0).map(([key, field2]) => [key, PORT_CATALOG[spec.type].args[field2.argument]])
      );
      const config = { ...configuration, ...spec.config };
      lines.push(
        `const ${name3} = ${kind}.add('${keyOf(spec)}', ${camel(spec.type)}${Object.keys(config).length ? `, ${literal5({ config })}` : ""});`
      );
      const initial = {};
      for (const parameter2 of contract.parameters ?? []) {
        const value = spec.values?.[parameter2.id] ?? parameter2.default;
        const expose = (!spec.expose || spec.expose.includes(parameter2.id)) && !(spec.type === "phase-vocoder" && parameter2.id === 4);
        if (expose) {
          const range = spec.ranges?.[parameter2.id] ?? {};
          const unique2 = parameterNames.filter((n) => n === parameter2.name).length === 1;
          const key = unique2 ? parameter2.name : `${keyOf(spec)}-${parameter2.name}`;
          const options = {
            label: range.label ?? parameter2.label,
            min: range.min ?? parameter2.min,
            max: range.max ?? parameter2.max,
            default: value,
            ...processors.length > 1 ? { group: spec.parameterGroups?.[parameter2.id] ?? spec.label ?? contract.label } : {}
          };
          const call = `${kind}.control('${key}', ${access2(name3 + ".parameters", parameter2.name)}, `;
          controls.push(`${call}${literal5(options, "", 98 - call.length)});`);
        } else if (spec.values?.[parameter2.id] !== void 0 || spec.type === "wave-shaper" && parameter2.id === 7) {
          initial[parameter2.name] = value;
        }
      }
      if (Object.keys(initial).length)
        lines.push(`${name3}.configure(${literal5(initial)});`);
      for (const set of [...spec.partials ? [spec.partials] : [], ...spec.targets ?? []])
        lines.push(`${name3}.partials(${literal5(set)});`);
      if (spec.sample) {
        const { seconds = 0.6, frequency = 220 } = spec.sample;
        tone2 = true;
        lines.push(`${name3}.sample(decayingTone(${seconds}, ${frequency}), { rate: 48000, label: 'generated tone' });`);
      }
    }
    const port2 = (from, portName, direction) => {
      if (from === 1) return `${kind}.inputs.audio`;
      if (from === 3) return `${kind}.outputs.audio`;
      if (from === midiInput2?.id) return `${kind}.inputs.midi`;
      return access2(`${names.get(from)}.${direction}`, portName);
    };
    const wiring = connections.map(
      ([from, output2, to, input]) => `${kind}.connect(${port2(from, output2, "outputs")}, ${port2(to, input, "inputs")});`
    );
    const imports = [factory, ...kind === "device" ? ["audio", ...midiInput2 ? ["midi"] : []] : [], ...definitions2];
    const boundaries = kind === "device" ? [
      ...audioIn ? ["device.input('audio', audio.stereo);"] : [],
      ...midiInput2 ? ["device.input('midi', midi.events);"] : [],
      "device.output('audio', audio.stereo);"
    ] : [];
    const source14 = [
      ...comment(`${label2}: ${description}`),
      ...reference2 ? comment(`Based on ${reference2}.`) : [],
      `import { ${imports.join(", ")} } from '@shamanicarts/manifold';`,
      "",
      `const ${kind} = ${factory}(${literal5({ id, name: label2 })});`,
      ...boundaries,
      ...network ? [`${kind}.network(${literal5(network)});`] : [],
      "",
      ...lines,
      ...controls.length ? ["", ...controls] : [],
      "",
      ...wiring,
      ...tone2 ? [
        "",
        "// A short decaying tone, generated here so the example needs no sample file.",
        "function decayingTone(seconds, frequency, rate = 48000) {",
        "  const frames = Math.round(rate * seconds), pcm = new Float32Array(frames * 2);",
        "  for (let i = 0; i < frames; i++) {",
        "    const t = i / rate, v = 0.5 * Math.sin(2 * Math.PI * frequency * t) * Math.exp(-4 * t);",
        "    pcm[2 * i] = v;",
        "    pcm[2 * i + 1] = v;",
        "  }",
        "  return pcm;",
        "}"
      ] : [],
      "",
      `export default ${kind};`,
      ""
    ].join("\n");
    return Object.freeze({ id, label: label2, description, reference: reference2, source: source14 });
  }
  var node = (type, values = {}, extra = {}) => ({
    id: 4,
    type,
    name: "node",
    values,
    ...extra
  });
  var serial = [
    [1, "out", 4, "audio"],
    [4, "out", 3, "in"]
  ];
  var tone = (type = "oscillator", extra = {}) => node(type, { 1: 220, 2: 0.16 }, { name: "tone", ...extra });
  var a = (id, type, name3, values = {}, extra = {}) => ({
    id,
    type,
    name: name3,
    values,
    ...extra
  });
  var pair = [
    a(4, "oscillator", "low", { 1: 110, 2: 0.16 }),
    a(5, "oscillator", "high", { 0: 1, 1: 330, 2: 0.16 })
  ];
  var programs = Object.freeze([
    Object.freeze({ id: "ui-nacre", label: "Nacre \xB7 Spectral field device", description: "A playable iridescent chamber: FFT displacement, resonant distortion, sound-driven Chladni grains and physical Manifold controls.", reference: "Original authored effect over public Rust primitives", source: source7 }),
    Object.freeze({ id: "ui-orbit", label: "Orbit \xB7 Authored plugin face", description: "An eight-voice spectral drone with its own playable face, live inspector and editable control layout.", reference: "Authored instrument presentation over public Rust primitives", source: source8 }),
    Object.freeze({
      id: "layered-looper",
      label: "Layered looper",
      description: "Four loop layers record the input; each records, plays, overdubs, changes speed and reverses on its own.",
      reference: "Hand-written effect over the public loop capture primitive",
      source: source12
    }),
    Object.freeze({
      id: "arbitrary-io",
      label: "Arbitrary I/O",
      description: "Buses of any width: a three-channel and an optional mono input, four independent channels and a mono send, routed channel by channel.",
      reference: "Hand-written Device over the public bus contract",
      source: source13
    }),
    Object.freeze({
      id: "ui-three-tone",
      label: "UI \xB7 Three.js instrument",
      description: "Drag the 3D tone to change pitch and cutoff; edit its scene module alongside the sounding graph.",
      reference: "Custom web view over public graph bindings",
      source: source9
    }),
    Object.freeze({
      id: "ui-styled-tone",
      label: "UI \xB7 Styled instrument",
      description: "Compose colored groups, labels, sliders and choices in JS and egui; edit the palette live.",
      reference: "Portable presentation example",
      source: source10
    }),
    Object.freeze({
      id: "ui-reactive-tone",
      label: "UI \xB7 Reactive drawing",
      description: "Accepted pitch and level drive a custom drawing, live text, color and conditional layout.",
      reference: "Immediate presentation example",
      source: source11
    }),
    Object.freeze({
      id: "network-services",
      label: "Networking and Link",
      description: "TCP/UDP and OSC control a sounding graph; OSCQuery discovers accepted controls; Link tempo sets the Rust LFO rate.",
      reference: "Public host-service integration example",
      source: source2
    }),
    Object.freeze({
      id: "default",
      label: "Original live graph",
      description: "Original Gain \u2192 Width, with a live authored distortion insert.",
      reference: "DspLiveScripting/dsp/default_dsp.lua",
      source: source4
    }),
    Object.freeze({
      id: "fx-slots",
      label: "Original lazy FX slots",
      description: "Two serial slots. Selecting Width creates its primitive and gate; inactive amounts are remembered.",
      reference: "DspLiveScripting/dsp/fx_slot_swap_harness.lua",
      source: source6
    }),
    program("gain", "Gain", "Scale the incoming audio.", [node("gain", { 0: 1 }, { name: "level" })], serial),
    program(
      "fixed-gain",
      "Fixed gain",
      "Constant \xD74 gain; edit config.gain to change it.",
      [node("fixed-gain", {}, { name: "fixed", args: { a: 4 } })],
      serial
    ),
    program(
      "width",
      "Stereo widener",
      "Mid/side width with low-frequency mono protection; use stereo noise or a stereo file.",
      [node("stereo-widener", { 0: 1.6, 1: 160, 2: 1 }, { name: "widener" })],
      serial
    ),
    program(
      "distortion",
      "Distortion",
      "Drive, wet mix and output level. This is the Distortion primitive, distinct from legacy WaveShaper.",
      [node("distortion", { 0: 4, 1: 1, 2: 0.5 }, { name: "drive" })],
      serial
    ),
    program("svf", "SVF filter", "Four modes, cutoff and resonance.", [node("svf", {}, { name: "filter" })], serial),
    program(
      "oscillator",
      "Oscillator",
      "Five waveforms with frequency and level.",
      [tone()],
      [[4, "out", 3, "in"]]
    ),
    program(
      "extended-oscillator",
      "Extended oscillator",
      "Eight waveforms, drive, unison and additive rendering.",
      [tone("extended-oscillator")],
      [[4, "out", 3, "in"]]
    ),
    program(
      "pulse",
      "Pulse oscillator",
      "Frequency, level and pulse width.",
      [tone("pulse-oscillator", { values: { 1: 220, 2: 0.16, 4: 0.25 } })],
      [[4, "out", 3, "in"]]
    ),
    program(
      "adsr",
      "ADSR envelope",
      "Gate a constant tone through the core audio-rate envelope. Switch Gate on and off to hear attack and release.",
      [tone(), a(5, "adsr", "envelope", { 4: 0 }, { expose: [0, 1, 2, 3, 4] })],
      [
        [4, "out", 5, "audio"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "lfo-gain",
      "LFO \u2192 CV gain",
      "A typed control cable modulates input level. Rate, waveform, base and depth remain live.",
      [a(4, "lfo", "modulator"), a(5, "modulated-gain", "gain")],
      [
        [1, "out", 5, "audio"],
        [4, "uni", 5, "cv"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "crossfader",
      "Crossfader",
      "Blend a low sine and a higher saw using the core crossfader.",
      [...pair, a(6, "crossfader", "blend")],
      [
        [4, "out", 6, "a"],
        [5, "out", 6, "b"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "sum",
      "Audio sum",
      "Sum two independent tones; each input has its own editable level.",
      [...pair, a(6, "sum2", "sum")],
      [
        [4, "out", 6, "a"],
        [5, "out", 6, "b"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "mixer",
      "Stereo mixer",
      "Two active inputs with separate gain and pan, plus master level.",
      [...pair, a(6, "mixer", "mix", {}, { args: { a: 2, b: 1 }, expose: [0, 1, 2, 33, 34] })],
      [
        [4, "out", 6, "in-1"],
        [5, "out", 6, "in-2"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "phase-vocoder",
      "Phase vocoder",
      "Pitch, time and wet mix. FFT order is prepared from source, not changed in the audio callback.",
      [node("phase-vocoder", { 1: 7, 3: 1, 4: 11 }, { name: "spectral" })],
      serial
    ),
    program(
      "noise",
      "Noise generator",
      "The core deterministic stereo noise source, with live level and color.",
      [node("noise", { 0: 0.16 }, { name: "hiss" })],
      [[4, "out", 3, "in"]]
    ),
    program(
      "cv-slew",
      "CV slew",
      "Asymmetric rise and fall applied to a square LFO before it controls audio gain.",
      [
        tone(),
        a(5, "lfo", "modulator", { 0: 2 }),
        a(6, "slew-control", "slew", { 0: 800, 1: 400 }),
        a(7, "modulated-gain", "gain", { 0: 0.5, 1: 0.4 })
      ],
      [
        [4, "out", 7, "audio"],
        [5, "out", 6, "cv"],
        [6, "out", 7, "cv"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "attenuverter",
      "Attenuverter and bias",
      "Invert, scale and offset a typed control signal before it controls audio gain.",
      [
        tone(),
        a(5, "lfo", "modulator"),
        a(6, "attenuverter-bias", "amount", { 0: -0.8, 1: 0.2 }),
        a(7, "modulated-gain", "gain")
      ],
      [
        [4, "out", 7, "audio"],
        [5, "out", 6, "cv"],
        [6, "out", 7, "cv"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "sample-hold",
      "Sample and hold",
      "Sample, track or quantize one LFO using a separate trigger LFO. The stored value survives compatible source edits.",
      [
        tone(),
        a(5, "lfo", "source", { 1: 2 }),
        a(6, "lfo", "clock", { 0: 2, 1: 7 }),
        a(7, "sample-hold", "hold"),
        a(8, "modulated-gain", "gain")
      ],
      [
        [4, "out", 8, "audio"],
        [5, "out", 7, "cv"],
        [6, "uni", 7, "trigger"],
        [7, "out", 8, "cv"],
        [8, "out", 3, "in"]
      ]
    ),
    program(
      "cv-mix",
      "CV mixer",
      "Combine four typed control inputs and an offset; two LFO outputs are connected here.",
      [
        tone(),
        a(5, "lfo", "modulator"),
        a(6, "cv-mix", "mix", { 0: 0.8, 1: 0.2 }),
        a(7, "modulated-gain", "gain")
      ],
      [
        [4, "out", 7, "audio"],
        [5, "out", 6, "in-1"],
        [5, "inv", 6, "in-2"],
        [6, "out", 7, "cv"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "compare",
      "CV comparator",
      "Hysteresis converts a continuous LFO to a gate that modulates audio. Gate and trigger are distinct output ports.",
      [
        tone(),
        a(5, "lfo", "modulator"),
        a(6, "cv-compare", "compare", { 0: 2, 1: 0.2 }),
        a(7, "modulated-gain", "gain", { 0: 0.1, 1: 0.8 })
      ],
      [
        [4, "out", 7, "audio"],
        [5, "out", 6, "cv"],
        [6, "gate", 7, "cv"],
        [7, "out", 3, "in"]
      ],
      { reference: "Main/ui/behaviors/compare_runtime.lua" }
    ),
    program(
      "range",
      "CV range",
      "Clamp or remap the unipolar LFO into an authored range before it controls audio.",
      [
        tone(),
        a(5, "lfo", "modulator"),
        a(6, "cv-range", "range", { 0: 0.2, 1: 0.8, 2: 1 }),
        a(7, "modulated-gain", "gain")
      ],
      [
        [4, "out", 7, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "cv"],
        [7, "out", 3, "in"]
      ],
      { reference: "Main/ui/behaviors/range_mapper_runtime.lua" }
    ),
    program(
      "cv-chain",
      "CV chain",
      "One LFO shaped by attenuverter, slew and sample-and-hold, mixed with its inverse, sets the level of a tone.",
      [
        a(4, "oscillator", "tone"),
        a(5, "lfo", "modulator", { 1: 5 }),
        a(6, "attenuverter-bias", "amount", { 0: -0.8, 1: 0.2 }),
        a(7, "slew-control", "slew", { 0: 24, 1: 80 }),
        a(8, "sample-hold", "hold"),
        a(9, "cv-mix", "mix", { 1: 0.3 }),
        a(10, "modulated-gain", "gain")
      ],
      [
        [5, "out", 6, "cv"],
        [6, "out", 7, "cv"],
        [7, "out", 8, "cv"],
        [5, "uni", 8, "trigger"],
        [8, "out", 9, "in-1"],
        [5, "inv", 9, "in-2"],
        [9, "out", 10, "cv"],
        [4, "out", 10, "audio"],
        [10, "out", 3, "in"]
      ]
    ),
    program(
      "cv-decisions",
      "CV decisions",
      "A comparator turns a fast LFO into a gate and a trigger; the ranged gate and the trigger pulses are mixed into the level of a tone.",
      [
        a(4, "oscillator", "tone"),
        a(5, "lfo", "modulator", { 1: 20 }),
        a(6, "cv-compare", "compare", { 0: 2, 1: 0.2 }),
        a(7, "cv-range", "range", { 0: 0.1, 1: 0.8, 2: 1 }),
        a(8, "cv-mix", "mix", { 0: 0.5, 1: 0.5 }),
        a(9, "modulated-gain", "gain")
      ],
      [
        [5, "out", 6, "cv"],
        [6, "gate", 7, "cv"],
        [7, "out", 8, "in-1"],
        [6, "trig", 8, "in-2"],
        [8, "out", 9, "cv"],
        [4, "out", 9, "audio"],
        [9, "out", 3, "in"]
      ]
    ),
    program(
      "cv-filter",
      "CV filter",
      "An LFO controls cutoff through a typed CV cable; base cutoff, resonance and depth stay live.",
      [a(4, "lfo", "modulator", { 1: 1 }), a(5, "modulated-svf", "filter", { 1: 2e3, 3: 5e3 })],
      [
        [1, "out", 5, "audio"],
        [4, "uni", 5, "cv"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "ring",
      "Ring modulator",
      "Two actual oscillator primitives feed the carrier and modulator audio ports.",
      [...pair, a(6, "ring-modulator", "ring")],
      [
        [4, "out", 6, "carrier"],
        [5, "out", 6, "modulator"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "eq8",
      "Eight-band EQ",
      "Eight independent bands with seven filter shapes, output gain and wet mix. Band 4 starts as an audible low-pass.",
      [
        node(
          "eq8",
          { 15: 1, 16: 3, 17: 500 },
          {
            name: "eq",
            parameterGroups: Object.fromEntries(
              Array.from({ length: 42 }, (_, id) => [
                id,
                id < 40 ? "Band " + (Math.floor(id / 5) + 1) : "Output"
              ])
            )
          }
        )
      ],
      serial,
      { reference: "dsp/core/nodes/EQ8Node.h" }
    ),
    program(
      "mixer9",
      "Nine-input mixer",
      "Nine audio ports with a master level. Two independent tones occupy inputs 1 and 2; edit source to connect the remaining ports.",
      [...pair, a(6, "mixer9", "mixer", { 0: 0.7 })],
      [
        [4, "out", 6, "in-1"],
        [5, "out", 6, "in-2"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "wave-shaper",
      "WaveShaper",
      "Seven curves, drive/output dB, tone filters, bias and mix. Legacy tone factor legacyToneFactor is source-only and scales filter cutoff; it is not FIR oversampling.",
      [node("wave-shaper", { 1: 12, 2: -6, 3: 2e3, 4: 4e3 }, { name: "shaper", expose: [0, 1, 2, 3, 4, 5, 6] })],
      serial,
      { reference: "dsp/core/nodes/WaveShaperNode.cpp" }
    ),
    program(
      "legacy-filter",
      "Legacy Filter",
      "Original FilterNode scalar algorithm, with cutoff, resonance and wet mix. Distinct from the four-mode SVF primitive.",
      [node("legacy-filter", {}, { name: "filter" })],
      serial,
      { reference: "dsp/core/nodes/FilterNode.cpp" }
    ),
    program(
      "looper",
      "Quantized looper",
      "A chopped tone recorded into a loop layer. Record arms and ends a take, the take length snaps to the nearest musical division at the tempo, the finished take starts the transport, and the transport gates playback with pause, stop, overdub, speed, direction and seek.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 2 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop" }),
        a(7, "control-value", "record", { 0: 0 }, {
          label: "Looper",
          ranges: { 0: { min: 0, max: 1, label: "Record", choices: ["Idle", "Recording"] } }
        }),
        a(8, "record-state", "take"),
        a(9, "musical-quantizer", "quantize", { 0: 31, 1: 120 }, { label: "Quantize" }),
        a(10, "loop-layer", "loop", { 0: 120 }, { label: "Loop", args: [30] }),
        a(11, "control-value", "play", { 0: 0 }, {
          label: "Looper",
          ranges: { 0: { min: 0, max: 1, label: "Play", choices: ["Paused", "Playing"] } }
        }),
        a(12, "control-value", "stop", { 0: 0 }, {
          label: "Looper",
          ranges: { 0: { min: 0, max: 1, label: "Stop", choices: ["Idle", "Stop"] } }
        }),
        a(13, "transport-state", "transport"),
        a(16, "control-value", "pause", { 0: 0 }, {
          label: "Looper",
          ranges: { 0: { min: 0, max: 1, label: "Pause", choices: ["Idle", "Pause"] } }
        }),
        a(14, "control-value", "clear", { 0: 0 }, {
          label: "Looper",
          ranges: { 0: { min: 0, max: 1, label: "Clear", choices: ["Idle", "Clear"] } }
        }),
        a(15, "sum2", "mix", { 0: 1, 1: 1 }, { label: "Mix" }),
        a(17, "cv-mix", "start", { 0: 1, 1: 1, 2: 0, 3: 0 }, { label: "Start", expose: [] }),
        a(18, "playback-gate", "gate", { 0: 0 }, { label: "Gate", expose: [] })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 10, "audio"],
        [7, "out", 8, "record"],
        [8, "take", 9, "frames"],
        [9, "bars", 10, "commit"],
        // A finished take starts the transport, as does the Play control.
        [11, "out", 17, "in-1"],
        [9, "frames", 17, "in-2"],
        [17, "out", 13, "play"],
        [16, "out", 13, "pause"],
        [12, "out", 13, "stop"],
        [13, "playing", 10, "play"],
        [13, "reset", 10, "stop"],
        [14, "out", 10, "clear"],
        [10, "out", 18, "audio"],
        [13, "playing", 18, "playing"],
        [6, "out", 15, "a"],
        [18, "out", 15, "b"],
        [15, "out", 3, "in"]
      ],
      { reference: "manifold/dsp/looper_primitives_dsp.lua" }
    ),
    program(
      "mid-side",
      "Mid/side width",
      "Two tones panned hard left and right are encoded to mid/side, widened or narrowed, and decoded back to stereo.",
      [
        a(4, "oscillator", "left", { 1: 110, 2: 0.16 }, { label: "Left tone" }),
        a(5, "oscillator", "right", { 0: 1, 1: 330, 2: 0.16 }, { label: "Right tone" }),
        a(6, "mixer", "pan", { 33: -1, 34: 1 }, { args: { a: 2, b: 1 }, expose: [], label: "Pan" }),
        a(7, "mid-side", "encode", { 0: 0, 1: 1 }, { label: "Encoder", expose: [1] }),
        a(8, "mid-side", "decode", { 0: 1 }, { label: "Decoder", expose: [] })
      ],
      [
        [4, "out", 6, "in-1"],
        [5, "out", 6, "in-2"],
        [6, "out", 7, "audio"],
        [7, "out", 8, "audio"],
        [8, "out", 3, "in"]
      ],
      { reference: "dsp/core/nodes/MSEncoderNode.cpp, MSDecoderNode.cpp" }
    ),
    program(
      "comb",
      "Comb filter",
      "A saw tone through a comb filter with feedforward and feedback delay paths.",
      [
        a(4, "oscillator", "tone", { 0: 1, 1: 110, 2: 0.12 }, { label: "Tone" }),
        a(5, "comb", "combs", { 0: 2, 1: 1, 2: 0.8, 3: 0.5 }, { label: "Comb", args: [50] })
      ],
      [
        [4, "out", 5, "audio"],
        [5, "out", 3, "in"]
      ],
      { reference: "dsp/core/nodes/CombNode.cpp" }
    ),
    program(
      "allpass",
      "Allpass",
      "A chopped tone through a Schroeder allpass: the level is preserved while the transients are smeared.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 4 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "allpass", "diffuser", { 0: 20, 1: 0.9 }, { label: "Allpass", args: [50] })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ],
      { reference: "dsp/core/nodes/AllpassNode.cpp" }
    ),
    program(
      "frequency-shift",
      "Frequency shifter",
      "A tone shifted by a fixed number of hertz through a Hilbert single-sideband shifter.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "frequency-shift", "shift", { 0: 50, 1: 1 }, { label: "Shifter" })
      ],
      [
        [4, "out", 5, "audio"],
        [5, "out", 3, "in"]
      ],
      { reference: "dsp/core/nodes/FrequencyShiftNode.cpp" }
    ),
    program(
      "switch",
      "Clocked audio switch",
      "A clock gate alternates two tones through a click-free audio switch every eighth note.",
      [
        ...pair,
        a(6, "clock", "beat", { 0: 120, 1: 3 }, { label: "Clock" }),
        a(7, "audio-switch", "selector", { 0: 0 }, { label: "Switch" })
      ],
      [
        [4, "out", 7, "in-1"],
        [5, "out", 7, "in-2"],
        [6, "gate", 7, "select"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "clock",
      "Tempo-synced decay",
      "Clock ticks pass through an edge detector into a ramp; an inverted curve turns each ramp into a decay that shapes the tone level every quarter note.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "clock", "beat", { 0: 120, 1: 2 }, { label: "Clock" }),
        a(6, "edge-detector", "edge", { 0: 0.5, 1: 0 }, { label: "Edge", expose: [] }),
        a(7, "ramp", "sweep", { 0: 400, 1: 0 }, { label: "Ramp" }),
        a(8, "cv-curve", "curve", { 0: 4, 1: 1 }, { label: "Curve" }),
        a(9, "modulated-gain", "level", { 0: 0, 1: 1 }, { label: "Level", expose: [] })
      ],
      [
        [5, "tick", 6, "cv"],
        [6, "rise", 7, "trigger"],
        [7, "out", 8, "cv"],
        [8, "out", 9, "cv"],
        [4, "out", 9, "audio"],
        [9, "out", 3, "in"]
      ]
    ),
    program(
      "cv-math",
      "CV math",
      "An LFO combined with a constant through a chosen operation drives the tone level.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "modulator", { 0: 0, 1: 1 }, { label: "LFO" }),
        a(6, "control-value", "depth", { 0: 0.5 }, { label: "Depth", ranges: { 0: { min: -1, max: 1, label: "Depth" } } }),
        a(7, "cv-math", "math", { 0: 2, 1: 0 }, { label: "Math" }),
        a(8, "modulated-gain", "level", { 0: 0.5, 1: 0.5 }, { label: "Level", expose: [] })
      ],
      [
        [5, "out", 7, "a"],
        [6, "out", 7, "b"],
        [7, "out", 8, "cv"],
        [4, "out", 8, "audio"],
        [8, "out", 3, "in"]
      ]
    ),
    program(
      "cv-select",
      "CV select",
      "Four preset levels; the selector picks which one drives the tone level.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "control-value", "quiet", { 0: 0.1 }, { label: "Presets", ranges: { 0: { min: 0, max: 1, label: "Preset 1" } } }),
        a(6, "control-value", "soft", { 0: 0.4 }, { label: "Presets", ranges: { 0: { min: 0, max: 1, label: "Preset 2" } } }),
        a(7, "control-value", "loud", { 0: 0.7 }, { label: "Presets", ranges: { 0: { min: 0, max: 1, label: "Preset 3" } } }),
        a(8, "control-value", "full", { 0: 1 }, { label: "Presets", ranges: { 0: { min: 0, max: 1, label: "Preset 4" } } }),
        a(9, "cv-select", "select", { 0: 0 }, { label: "Select" }),
        a(10, "modulated-gain", "level", { 0: 0, 1: 1 }, { label: "Level", expose: [] })
      ],
      [
        [5, "out", 9, "in-1"],
        [6, "out", 9, "in-2"],
        [7, "out", 9, "in-3"],
        [8, "out", 9, "in-4"],
        [9, "out", 10, "cv"],
        [4, "out", 10, "audio"],
        [10, "out", 3, "in"]
      ]
    ),
    program(
      "cv-convert",
      "CV convert",
      "A level in decibels converted to a linear gain for the tone.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "control-value", "level", { 0: -12 }, { label: "Level", ranges: { 0: { min: -60, max: 0, label: "Level dB" } } }),
        a(6, "cv-convert", "convert", { 0: 0 }, { label: "Convert" }),
        a(7, "modulated-gain", "gain", { 0: 0, 1: 1 }, { label: "Gain", expose: [] })
      ],
      [
        [5, "out", 6, "cv"],
        [6, "out", 7, "cv"],
        [4, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "analysis",
      "Signal analysis",
      "A tone measured for RMS, peak and pitch; the pitch is converted to a MIDI note number, which scaled by 1/127 sets the tone level.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "signal-analysis", "analysis", {}, { label: "Analysis" }),
        a(6, "cv-convert", "note", { 0: 3 }, { label: "Note", expose: [] }),
        a(7, "cv-math", "scale", { 0: 2, 1: 1 / 127 }, { label: "Scale", expose: [] }),
        a(8, "modulated-gain", "level", { 0: 0, 1: 1 }, { label: "Level", expose: [] })
      ],
      [
        [4, "out", 5, "audio"],
        [5, "pitch", 6, "cv"],
        [6, "out", 7, "a"],
        [7, "out", 8, "cv"],
        [4, "out", 8, "audio"],
        [8, "out", 3, "in"]
      ]
    ),
    program(
      "edge",
      "Edge-gated tone",
      "A free-running ramp crosses an adjustable threshold; the edge detector state gates the tone, so the threshold sets the duty cycle.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "ramp", "sweep", { 0: 500, 1: 2 }, { label: "Ramp" }),
        a(6, "edge-detector", "edge", { 0: 0.5, 1: 0 }, { label: "Edge" }),
        a(7, "playback-gate", "gate", { 0: 0 }, { label: "Gate", expose: [] })
      ],
      [
        [5, "out", 6, "cv"],
        [6, "state", 7, "playing"],
        [4, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ]
    ),
    // Every remaining audio processor in the catalog, each on a generated source
    // so it sounds in Studio without an input device.
    ...[
      ["compressor", "Compressor", "A chopped tone through the compressor.", { 0: -24, 1: 4 }, "chop"],
      ["limiter", "Limiter", "A hot tone through the limiter.", { 0: -12 }, "hot"],
      ["stereo-delay", "Stereo delay", "A chopped tone through the stereo delay.", { 0: 250, 1: 375, 2: 0.4, 7: 0.5 }, "chop"],
      ["phaser", "Phaser", "A saw tone through the phaser.", { 0: 0.4, 1: 0.8 }, "saw"],
      ["chorus", "Chorus", "A saw tone through the chorus.", {}, "saw"],
      ["reverb", "Reverb", "A chopped tone through the reverb.", { 0: 0.8, 2: 0.5 }, "chop"],
      ["multitap-delay", "Multitap delay", "A chopped tone through the eight-tap delay.", { 0: 4, 2: 0.5 }, "chop"],
      ["transient-shaper", "Transient shaper", "A chopped tone through the transient shaper.", { 0: 0.8 }, "chop"],
      ["bit-crusher", "Bit crusher", "A tone crushed to few bits.", { 0: 4, 1: 8 }, "saw"],
      ["three-band-eq", "Three-band EQ", "A saw tone through the three-band EQ.", { 0: 6, 5: -6 }, "saw"],
      ["formant-filter", "Formant filter", "A saw tone through vowel formants.", { 0: 0.5 }, "saw"],
      ["resonator", "Resonator", "Noise through the resonator.", { 1: 440, 2: 40 }, "noise"],
      ["reverse-delay", "Reverse delay", "A chopped tone through the reverse delay.", { 3: 0.6 }, "chop"],
      ["stutter", "Stutter", "A tone through the stutter.", { 4: 1 }, "saw"],
      ["pitch-shifter", "Pitch shifter", "A tone shifted up a fifth.", { 0: 7 }, "tone"],
      ["shimmer", "Shimmer", "A chopped tone through the shimmer.", { 3: 0.5 }, "chop"],
      ["spectrum-analyzer", "Spectrum analyzer", "A saw tone through the eight-band spectrum analyzer.", {}, "saw"],
      ["fft-spectrum", "FFT spectrum", "A saw tone through the FFT spectrum.", {}, "saw"],
      ["envelope-follower", "Envelope follower", "A chopped tone through the audio envelope follower.", {}, "chop"],
      ["slew-audio", "Audio slew", "A saw tone slewed into a softer shape.", { 0: 40, 1: 40 }, "saw"]
    ].map(([type, label2, description, values, src]) => {
      const sources = {
        tone: [tone("oscillator", { label: "Tone" })],
        saw: [a(4, "oscillator", "tone", { 0: 1, 1: 110, 2: 0.16 }, { label: "Tone" })],
        hot: [a(4, "oscillator", "tone", { 0: 1, 1: 110, 2: 0.9 }, { label: "Tone" })],
        noise: [a(4, "noise", "hiss", { 0: 0.3 }, { label: "Noise" })],
        chop: [
          tone("oscillator", { label: "Tone" }),
          a(5, "lfo", "pattern", { 0: 2, 1: 3 }, { label: "Pattern" }),
          a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] })
        ]
      };
      const nodes = sources[src];
      const last = src === "chop" ? 6 : 4;
      const wiring = src === "chop" ? [[4, "out", 6, "audio"], [5, "uni", 6, "cv"]] : [];
      return program(
        type,
        label2,
        description,
        [...nodes, a(7, type, "fx", values, { label: label2 })],
        [...wiring, [last, "out", 7, "audio"], [7, "out", 3, "in"]]
      );
    }),
    program(
      "envelope-control",
      "Envelope control",
      "The envelope of a chopped tone, as a control signal, ducks a second steady tone.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 3 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "envelope-control", "envelope", {}, { label: "Envelope" }),
        a(8, "oscillator", "pad", { 1: 330, 2: 0.16 }, { label: "Pad" }),
        a(9, "attenuverter-bias", "invert", { 0: -1, 1: 1 }, { label: "Invert", expose: [] }),
        a(10, "modulated-gain", "duck", { 0: 0, 1: 1 }, { label: "Duck", expose: [] }),
        a(11, "sum2", "mix", { 0: 1, 1: 1 }, { label: "Mix" })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "audio"],
        [7, "out", 9, "cv"],
        [9, "out", 10, "cv"],
        [8, "out", 10, "audio"],
        [6, "out", 11, "a"],
        [10, "out", 11, "b"],
        [11, "out", 3, "in"]
      ]
    ),
    program(
      "constant",
      "Constant and linear blend",
      "A constant audio signal blended against a tone.",
      [tone("oscillator", { label: "Tone" }), a(5, "constant", "offset", { 0: 0.1 }, { label: "Constant" }), a(6, "linear-blend", "blend", { 0: 0.5 }, { label: "Blend" })],
      [
        [4, "out", 6, "a"],
        [5, "out", 6, "b"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "phrase-gain",
      "Phrase gain",
      "A chopped tone gained by a control phrase from an LFO.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "modulator", { 0: 0, 1: 0.5 }, { label: "LFO" }),
        a(6, "phrase-gain", "phrase", { 0: 1, 1: 0.2 }, { label: "Phrase gain" })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "audio-fm",
      "Audio FM",
      "A modulator tone frequency-modulates a carrier.",
      [
        a(4, "oscillator", "carrier", { 1: 220, 2: 0.16 }, { label: "Carrier" }),
        a(5, "oscillator", "modulator", { 1: 55, 2: 1 }, { label: "Modulator" }),
        a(6, "audio-fm", "fm", { 0: 0.5, 1: 1 }, { label: "FM" })
      ],
      [
        [4, "out", 6, "carrier"],
        [5, "out", 6, "modulator"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "audio-sync",
      "Audio sync",
      "A modulator tone hard-syncs a carrier.",
      [
        a(4, "oscillator", "carrier", { 0: 1, 1: 330, 2: 0.16 }, { label: "Carrier" }),
        a(5, "oscillator", "modulator", { 1: 110, 2: 1 }, { label: "Modulator" }),
        a(6, "audio-sync", "sync", { 0: 1, 1: 1 }, { label: "Sync" })
      ],
      [
        [4, "out", 6, "carrier"],
        [5, "out", 6, "modulator"],
        [6, "out", 3, "in"]
      ]
    ),
    program(
      "loop-capture",
      "Loop capture",
      "The monolithic loop capture node on a chopped tone: record, play, overdub, speed and direction.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 3 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "loop-capture", "loop", { 5: 1 }, { label: "Loop", args: [8] })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "retrospective-capture",
      "Retrospective capture",
      "A retrospective capture ring keeps the last eight seconds of a chopped tone for the host to lift out.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 3 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "retrospective-capture", "capture", {}, { label: "Capture", args: [8] })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "granulator",
      "Granulator",
      "A tone through the granulator with grain size, density, position, pitch and spray.",
      [tone("oscillator", { label: "Tone" }), a(5, "granulator", "grains", { 2: 0.05, 5: 1, 8: 1 }, { label: "Granulator" })],
      [
        [4, "out", 5, "audio"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "effect-slot-legacy",
      "Main FX slot",
      "The original Main effect slot on a chopped tone, with its effect choice and five mapped parameters.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 3 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "effect-slot-legacy", "slot", { 0: 1, 1: 1 }, { label: "FX slot" })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 7, "audio"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "partial-shape",
      "Partial shape",
      "A flat eight-partial set driven by a waveform's harmonic series, then stretched, tilted or normalised, into a sine bank: partial sets as a signal between nodes.",
      [
        a(4, "partial-set", "set", {}, { label: "Flat set", partials: { fundamental: 220, values: [220, 1, 0, 0, 440, 1, 0, 0, 660, 1, 0, 0, 880, 1, 0, 0, 1100, 1, 0, 0, 1320, 1, 0, 0, 1540, 1, 0, 0, 1760, 1, 0, 0] } }),
        a(5, "partial-drive", "drive", { 0: 1 }, { label: "Drive" }),
        a(6, "partial-shape", "shape", { 0: 0, 1: 1, 2: 0 }, { label: "Shape" }),
        a(7, "sine-bank", "bank", { 0: 220, 1: 0.5 }, { label: "Sine bank", expose: [0, 1] })
      ],
      [
        [4, "out", 5, "partials"],
        [5, "out", 6, "partials"],
        [6, "out", 7, "partials"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "partial-morph",
      "Partial morph",
      "Two authored partial sets, a buzzy four-harmonic saw and a single partial a twelfth up, morphed by position into one sine bank; Main's wave-to-sample morph as a node.",
      [
        a(4, "partial-set", "saw", {}, { label: "Saw set", partials: { fundamental: 220, values: [220, 1, 0, 0, 440, 0.5, 0, 0, 660, 0.333, 0, 0, 880, 0.25, 0, 0] } }),
        a(5, "partial-set", "pure", {}, { label: "Pure set", partials: { fundamental: 220, values: [660, 1, 0, 0] } }),
        a(6, "partial-morph", "morph", { 0: 0, 1: 1, 2: 0 }, { label: "Morph" }),
        a(7, "sine-bank", "bank", { 0: 220, 1: 0.5 }, { label: "Sine bank", expose: [0] })
      ],
      [
        [4, "out", 6, "a"],
        [5, "out", 6, "b"],
        [6, "out", 7, "partials"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "temporal-resynth",
      "Temporal resynthesis",
      "A key plays a one-shot sample region whose playhead sweeps a four-frame partial table into a sine bank, gated by the region's playing output: Main's temporal resynthesis from Lego blocks, with the sample itself silent.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "sample-region", "region", { 0: 0.5, 2: 1 }, { label: "Region", sample: { seconds: 0.6, frequency: 220 }, expose: [0, 1, 2] }),
        a(6, "temporal-resynth", "table", { 0: 0.5, 1: 1, 2: 1 }, {
          label: "Temporal table",
          // Four frames rising A3, D4, G4, C5, each with a quieter octave; the
          // table glides between them on a log scale as the playhead moves.
          targets: [
            { target: 0, fundamental: 220, values: [220, 1, 0, 0, 440, 0.35, 0, 0] },
            { target: 1, fundamental: 220, values: [294, 1, 0, 0, 588, 0.35, 0, 0] },
            { target: 2, fundamental: 220, values: [392, 1, 0, 0, 784, 0.35, 0, 0] },
            { target: 3, fundamental: 220, values: [523, 1, 0, 0, 1046, 0.35, 0, 0] }
          ]
        }),
        a(7, "sine-bank", "bank", { 0: 220, 1: 0.5 }, { label: "Sine bank", expose: [0] }),
        a(8, "modulated-gain", "gate", { 0: 0, 1: 1 }, { label: "Playing gate", expose: [] })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "position", 6, "position"],
        [6, "out", 7, "partials"],
        [5, "playing", 8, "cv"],
        [7, "out", 8, "audio"],
        [8, "out", 3, "in"]
      ]
    ),
    program(
      "osc-control",
      "OSC and UDP as CV",
      "Two control inputs, each addressed by its instance path: /device/osc-control/processors/level opens a gain and /device/osc-control/processors/pitch sets a sine frequency, from OSC floats or JSON datagrams. Connect networking, then send to the shown ports.",
      [
        a(4, "control-input", "level", { 0: 0, 1: 20 }, { label: "Level (remote)" }),
        a(5, "control-input", "pitch", { 0: 220, 1: 20 }, { label: "Pitch (remote)", ranges: { 0: { min: 20, max: 2e3 } } }),
        a(6, "oscillator", "sine", { 0: 0, 1: 220, 2: 0.5 }, { label: "Sine", expose: [0, 2] }),
        a(7, "modulated-gain", "gate", { 0: 0, 1: 1 }, { label: "Remote gain", expose: [] })
      ],
      [
        [5, "out", 6, "frequency"],
        [6, "out", 7, "audio"],
        [4, "out", 7, "cv"],
        [7, "out", 3, "in"]
      ],
      { network: { osc: "127.0.0.1:0", udp: "127.0.0.1:0" } }
    ),
    program(
      "link-clock",
      "Link clock as CV",
      "The host Link session drives the graph: the clock gate pulses a sine on every beat and its bar phase sweeps the pitch, at whatever tempo the session runs. Connect networking to join Link.",
      [
        a(4, "link-clock", "clock", { 0: 4 }, { label: "Link clock" }),
        a(5, "cv-math", "scale", { 0: 2, 1: 440 }, { label: "Phase \xD7 440 Hz", expose: [] }),
        a(6, "cv-math", "offset", { 0: 0, 1: 220 }, { label: "+ 220 Hz", expose: [] }),
        a(7, "oscillator", "sine", { 0: 0, 1: 220, 2: 0.5 }, { label: "Sine", expose: [0, 2] }),
        a(8, "modulated-gain", "gate", { 0: 0, 1: 1 }, { label: "Beat gate", expose: [] })
      ],
      [
        [4, "phase", 5, "a"],
        [5, "out", 6, "a"],
        [6, "out", 7, "frequency"],
        [7, "out", 8, "audio"],
        [4, "gate", 8, "cv"],
        [8, "out", 3, "in"]
      ],
      { network: { link: { enabled: true, tempo: 120, quantum: 4 } } }
    ),
    program(
      "midi-cv",
      "MIDI CC and bend as CV",
      "The mod wheel (CC 1) opens a gain on a sine and the pitch wheel moves its frequency \xB1110 Hz, both through control cables and parameter ports: MIDI continuous control as ordinary CV.",
      [
        a(4, "midi-input", "keys", {}, { label: "MIDI" }),
        a(5, "midi-cc", "wheel", { 0: 1 }, { label: "Mod wheel" }),
        a(6, "midi-bend", "bend", {}, { label: "Pitch wheel" }),
        a(7, "oscillator", "sine", { 0: 0, 1: 220, 2: 0.5 }, { label: "Sine", expose: [0, 2] }),
        a(8, "cv-math", "scale", { 0: 2, 1: 110 }, { label: "Bend \xD7 110 Hz", expose: [] }),
        a(9, "cv-math", "offset", { 0: 0, 1: 220 }, { label: "+ 220 Hz", expose: [] }),
        a(10, "modulated-gain", "gate", { 0: 0, 1: 1 }, { label: "Wheel gain", expose: [] })
      ],
      [
        [4, "out", 5, "midi"],
        [4, "out", 6, "midi"],
        [6, "out", 8, "a"],
        [8, "out", 9, "a"],
        [9, "out", 7, "frequency"],
        [7, "out", 10, "audio"],
        [5, "out", 10, "cv"],
        [10, "out", 3, "in"]
      ],
      // No keyboard: this graph reads only CC 1 and the pitch wheel. Play it from a
      // MIDI device chosen in Settings → MIDI input.
      {}
    ),
    program(
      "keytrack",
      "Keytrack",
      "A key's pitch, through the voice allocator and a keytrack node in sample mode, sets a one-shot sample region's speed through its parameter port: the 220 Hz tone plays at the key's ratio to the root.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "voice-allocator", "voice", {}, { label: "Voice", config: { voices: 1 } }),
        a(6, "keytrack", "track", { 0: 60, 1: 0, 2: 1 }, { label: "Keytrack" }),
        a(7, "sample-region", "region", { 2: 1 }, { label: "Region", sample: { seconds: 1.6, frequency: 220 }, expose: [0, 1, 2] })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "pitch-1", 6, "pitch"],
        [6, "ratio", 7, "speed"],
        [4, "out", 7, "midi"],
        [7, "out", 3, "in"]
      ]
    ),
    program(
      "pitch-motion",
      "Pitch motion",
      "Main's FM/Sync motion from Lego blocks: a key's pitch and gate drive a pitch-motion node whose speed output and retrigger pulses play a one-shot sample region; in Sync mode the region retriggers at the key's frequency, in FM mode its speed wobbles at that rate.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "voice-allocator", "voice", {}, { label: "Voice", config: { voices: 1 } }),
        a(6, "keytrack", "track", { 0: 60, 1: 0, 2: 1 }, { label: "Keytrack", expose: [] }),
        a(7, "pitch-motion", "motion", { 0: 0, 1: 0.5, 2: 0.5 }, { label: "Motion" }),
        a(8, "sample-region", "region", { 2: 1 }, { label: "Region", sample: { seconds: 1.6, frequency: 220 }, expose: [1] }),
        a(9, "cv-feedback", "playhead", {}, { label: "Playhead (previous block)" })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "pitch-1", 6, "pitch"],
        [5, "gate-1", 7, "gate"],
        [6, "frequency", 7, "frequency"],
        [6, "ratio", 7, "speed"],
        // Main read the previous block's playhead; cv-feedback is that read.
        [8, "position", 9, "cv"],
        [9, "out", 7, "position"],
        [7, "speed", 8, "speed"],
        [7, "retrigger", 8, "trigger"],
        [4, "out", 8, "midi"],
        [8, "out", 3, "in"]
      ]
    ),
    program(
      "sine-bank",
      "Sine bank",
      "An authored eight-partial harmonic set played by the sine bank, with frequency, unison, detune, spread and drive.",
      [a(4, "sine-bank", "bank", { 0: 220, 1: 0.5 }, {
        label: "Sine bank",
        partials: { fundamental: 220, values: [220, 1, 0, 0, 440, 0.5, 0, 0, 660, 0.333, 0, 0, 880, 0.25, 0, 0, 1100, 0.2, 0, 0, 1320, 0.167, 0, 0, 1540, 0.143, 0, 0, 1760, 0.125, 0, 0] }
      })],
      [[4, "out", 3, "in"]],
      { reference: "dsp/core/nodes/SineBankNode.cpp" }
    ),
    // MIDI processors: the on-screen keyboard plays the midi-input node.
    ...[
      ["midi-transpose", "MIDI transpose", "Keyboard notes transposed by semitones into a synth voice.", "midi-transpose", { 0: 7 }],
      ["midi-note-filter", "MIDI note filter", "Only keyboard notes inside the range reach the synth voice.", "midi-note-filter", { 0: 55, 1: 67 }],
      ["midi-scale-quantizer", "MIDI scale quantizer", "Keyboard notes snapped to a scale before the synth voice.", "midi-scale-quantizer", { 0: 0, 1: 1 }],
      ["midi-velocity-mapper", "MIDI velocity mapper", "Keyboard velocity curved and offset before the synth voice.", "midi-velocity-mapper", { 0: 1, 2: 0.2 }],
      ["midi-arpeggiator", "MIDI arpeggiator", "Held keyboard notes arpeggiated into the synth voice; Hold keeps them playing.", "midi-arpeggiator", { 0: 6, 4: 1 }]
    ].map(
      ([id, label2, description, type, values]) => program(
        id,
        label2,
        description,
        [a(4, "midi-input", "keys", {}, { label: "Keys" }), a(5, type, "fx", values, { label: label2 }), a(6, "voice-synth", "voice", { 0: 1, 5: 0.5 }, { label: "Voice" })],
        [
          [4, "out", 5, "midi"],
          [5, "out", 6, "midi"],
          [6, "out", 3, "in"]
        ]
      )
    ),
    program(
      "main-voice",
      "Main voice from blocks",
      "One Main voice rebuilt from the harvested primitives instead of the main-voice-bank kernel: a key drives keytrack (both layers), pitch-motion (FM/Sync between the sample speed and the wave frequency), a looping sample region, a driven partial set in a sine bank, an ADSR on the mix and a velocity gain.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "voice-allocator", "voice", {}, { label: "Voice", config: { voices: 1 } }),
        a(6, "keytrack", "track", { 0: 60, 1: 0, 2: 2 }, { label: "Keytrack", expose: [0, 1, 2] }),
        a(7, "pitch-motion", "motion", { 0: 1, 1: 0.3, 2: 0.5, 3: 0.2 }, { label: "Motion", expose: [0, 1, 2, 3] }),
        a(8, "sample-region", "region", { 2: 0 }, { label: "Sample layer", sample: { seconds: 1, frequency: 220 }, expose: [1] }),
        a(9, "cv-feedback", "playhead", {}, { label: "Playhead (previous block)" }),
        a(10, "partial-set", "set", {}, { label: "Partials", partials: { fundamental: 220, values: [220, 1, 0, 0, 440, 1, 0, 0, 660, 1, 0, 0, 880, 1, 0, 0, 1100, 1, 0, 0, 1320, 1, 0, 0, 1540, 1, 0, 0, 1760, 1, 0, 0] } }),
        a(11, "partial-drive", "drive", { 0: 1 }, { label: "Wave drive" }),
        a(12, "sine-bank", "wave", { 0: 220, 1: 0.35 }, { label: "Wave layer", expose: [1] }),
        a(13, "mixer", "layers", { 0: 0.8 }, { label: "Layers", config: { inputs: 2 }, expose: [0, 1, 2] }),
        a(14, "adsr", "env", { 0: 0.01, 1: 0.3, 2: 0.7, 3: 0.4 }, { label: "Envelope", expose: [0, 1, 2, 3] }),
        a(15, "modulated-gain", "vel", { 0: 0, 1: 1 }, { label: "Velocity", expose: [] })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "pitch-1", 6, "pitch"],
        [5, "gate-1", 7, "gate"],
        [6, "frequency", 7, "frequency"],
        [6, "ratio", 7, "speed"],
        [8, "position", 9, "cv"],
        [9, "out", 7, "position"],
        [7, "speed", 8, "speed"],
        [7, "retrigger", 8, "trigger"],
        [4, "out", 8, "midi"],
        [7, "frequency", 12, "frequency"],
        [10, "out", 11, "partials"],
        [11, "out", 12, "partials"],
        [8, "out", 13, "in-1"],
        [12, "out", 13, "in-2"],
        [13, "out", 14, "audio"],
        [5, "gate-1", 14, "gate"],
        [14, "out", 15, "audio"],
        [5, "velocity-1", 15, "cv"],
        [15, "out", 3, "in"]
      ],
      { reference: "my-plugin Main voice (sample_synth.lua + MainVoiceBank), composed from public primitives" }
    ),
    program(
      "poly",
      "Polyphonic voices",
      "A 4-voice synth composed from Lego blocks: a voice allocator hands each note a gate, pitch and velocity lane; each lane drives an oscillator frequency and an ADSR gate through parameter ports; the envelope level feeds back so releasing voices are stolen last.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "voice-allocator", "voices", {}, { label: "Voices", config: { voices: 4 } }),
        a(11, "oscillator", "osc1", { 0: 1, 2: 0.2 }, { label: "Osc 1", expose: [0] }),
        a(21, "adsr", "env1", { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 }, { label: "Env 1", expose: [0, 1, 2, 3] }),
        a(31, "modulated-gain", "vel1", { 0: 0, 1: 1 }, { label: "Vel 1", expose: [] }),
        a(51, "cv-feedback", "fb1", {}, { label: "Level 1" }),
        a(12, "oscillator", "osc2", { 0: 1, 2: 0.2 }, { label: "Osc 2", expose: [0] }),
        a(22, "adsr", "env2", { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 }, { label: "Env 2", expose: [0, 1, 2, 3] }),
        a(32, "modulated-gain", "vel2", { 0: 0, 1: 1 }, { label: "Vel 2", expose: [] }),
        a(52, "cv-feedback", "fb2", {}, { label: "Level 2" }),
        a(13, "oscillator", "osc3", { 0: 1, 2: 0.2 }, { label: "Osc 3", expose: [0] }),
        a(23, "adsr", "env3", { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 }, { label: "Env 3", expose: [0, 1, 2, 3] }),
        a(33, "modulated-gain", "vel3", { 0: 0, 1: 1 }, { label: "Vel 3", expose: [] }),
        a(53, "cv-feedback", "fb3", {}, { label: "Level 3" }),
        a(14, "oscillator", "osc4", { 0: 1, 2: 0.2 }, { label: "Osc 4", expose: [0] }),
        a(24, "adsr", "env4", { 0: 0.01, 1: 0.2, 2: 0.6, 3: 0.4 }, { label: "Env 4", expose: [0, 1, 2, 3] }),
        a(34, "modulated-gain", "vel4", { 0: 0, 1: 1 }, { label: "Vel 4", expose: [] }),
        a(54, "cv-feedback", "fb4", {}, { label: "Level 4" }),
        a(40, "mixer", "mix", { 0: 0.7 }, { label: "Mix", config: { inputs: 4 }, expose: [0] })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "pitch-1", 11, "frequency"],
        [5, "gate-1", 21, "gate"],
        [11, "out", 21, "audio"],
        [21, "out", 31, "audio"],
        [5, "velocity-1", 31, "cv"],
        [21, "level", 51, "cv"],
        [51, "out", 5, "level-1"],
        [31, "out", 40, "in-1"],
        [5, "pitch-2", 12, "frequency"],
        [5, "gate-2", 22, "gate"],
        [12, "out", 22, "audio"],
        [22, "out", 32, "audio"],
        [5, "velocity-2", 32, "cv"],
        [22, "level", 52, "cv"],
        [52, "out", 5, "level-2"],
        [32, "out", 40, "in-2"],
        [5, "pitch-3", 13, "frequency"],
        [5, "gate-3", 23, "gate"],
        [13, "out", 23, "audio"],
        [23, "out", 33, "audio"],
        [5, "velocity-3", 33, "cv"],
        [23, "level", 53, "cv"],
        [53, "out", 5, "level-3"],
        [33, "out", 40, "in-3"],
        [5, "pitch-4", 14, "frequency"],
        [5, "gate-4", 24, "gate"],
        [14, "out", 24, "audio"],
        [24, "out", 34, "audio"],
        [5, "velocity-4", 34, "cv"],
        [24, "level", 54, "cv"],
        [54, "out", 5, "level-4"],
        [34, "out", 40, "in-4"],
        [40, "out", 3, "in"]
      ]
    ),
    program(
      "voice-synth",
      "Voice synth",
      "A polyphonic synth voice played from the on-screen keyboard.",
      [a(4, "midi-input", "keys", {}, { label: "Keys" }), a(5, "voice-synth", "voice", { 0: 1, 5: 0.5 }, { label: "Voice" })],
      [
        [4, "out", 5, "midi"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "sample-region",
      "Sample region",
      "A generated tone as PCM, played once per key at half speed; the region's playhead position sweeps a sine from 200 to 800 Hz and its playing gate opens that sine only while the sample runs.",
      [
        a(4, "midi-input", "keys", {}, { label: "Keys" }),
        a(5, "sample-region", "region", { 0: 0.5, 2: 1 }, { label: "Region", sample: { seconds: 0.6, frequency: 220 } }),
        a(6, "cv-math", "scale", { 0: 2, 1: 600 }, { label: "Position \xD7 600" }),
        a(7, "cv-math", "offset", { 0: 0, 1: 200 }, { label: "+ 200 Hz" }),
        a(8, "oscillator", "sine", { 0: 0, 1: 200, 2: 0.4 }, { label: "Swept sine" }),
        a(9, "modulated-gain", "gate", { 0: 0, 1: 1 }, { label: "Playing gate" }),
        a(10, "mixer", "mix", { 0: 0.8 }, { label: "Mix", config: { inputs: 2 }, expose: [0] })
      ],
      [
        [4, "out", 5, "midi"],
        [5, "position", 6, "a"],
        [6, "out", 7, "a"],
        [7, "out", 8, "frequency"],
        [5, "playing", 9, "cv"],
        [8, "out", 9, "audio"],
        [5, "out", 10, "in-1"],
        [9, "out", 10, "in-2"],
        [10, "out", 3, "in"]
      ]
    ),
    program(
      "sample-instrument",
      "Sample instrument",
      "A generated tone as PCM, played as a key-tracked sample instrument from the keyboard.",
      [a(4, "midi-input", "keys", {}, { label: "Keys" }), a(5, "sample-instrument", "sampler", { 0: 57 }, { label: "Instrument", sample: { seconds: 0.6, frequency: 220 } })],
      [
        [4, "out", 5, "midi"],
        [5, "out", 3, "in"]
      ]
    ),
    program(
      "forward-commit",
      "Forward commit scheduler",
      "Arm commits a bar count at the tempo; when the time elapses the scheduler fires a commit into a loop layer. Record mode and tempo inference sit alongside.",
      [
        tone("oscillator", { label: "Tone" }),
        a(5, "lfo", "pattern", { 0: 2, 1: 2 }, { label: "Pattern" }),
        a(6, "modulated-gain", "chop", { 0: 0, 1: 1 }, { label: "Chop", expose: [] }),
        a(7, "control-value", "arm", { 0: 0 }, { label: "Scheduler", ranges: { 0: { min: 0, max: 8, label: "Arm bars" } } }),
        a(8, "control-value", "clear", { 0: 0 }, { label: "Scheduler", ranges: { 0: { min: 0, max: 1, label: "Clear", choices: ["Idle", "Clear"] } } }),
        a(9, "forward-commit-scheduler", "scheduler", { 0: 120 }, { label: "Scheduler" }),
        a(10, "loop-layer", "loop", { 0: 120 }, { label: "Loop", args: [30] }),
        a(11, "record-mode-policy", "mode", { 0: 0 }, { label: "Record mode" }),
        a(12, "tempo-inference", "tempo", { 0: 120 }, { label: "Tempo inference" }),
        a(13, "sum2", "mix", { 0: 1, 1: 1 }, { label: "Mix" })
      ],
      [
        [4, "out", 6, "audio"],
        [5, "uni", 6, "cv"],
        [6, "out", 10, "audio"],
        [7, "out", 9, "arm"],
        [8, "out", 9, "clear"],
        [9, "fire", 10, "commit"],
        [9, "fire", 12, "take"],
        [11, "tempo", 10, "play"],
        [6, "out", 13, "a"],
        [10, "out", 13, "b"],
        [13, "out", 3, "in"]
      ]
    )
  ]);
  function getProgram(id) {
    const value = programs.find((entry) => entry.id === id);
    if (!value) throw Error(`Unknown live primitive program: ${id}`);
    return value;
  }

  // packages/manifold/examples/live-primitives-controller.mjs
  function createProject(host, saved = null) {
    return createLiveCreatorProject(host, getProgram("default").source, saved);
  }
  function restoreProject(host, saved) {
    return createProject(host, saved);
  }
  return __toCommonJS(live_primitives_controller_exports);
})();
