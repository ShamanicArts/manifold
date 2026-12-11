"use strict";
var ManifoldProject = (() => {
  var __defProp = Object.defineProperty;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  var __typeError = (msg) => {
    throw TypeError(msg);
  };
  var __export = (target, all) => {
    for (var name in all)
      __defProp(target, name, { get: all[name], enumerable: true });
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
  var __accessCheck = (obj, member, msg) => member.has(obj) || __typeError("Cannot " + msg);
  var __privateGet = (obj, member, getter) => (__accessCheck(obj, member, "read from private field"), getter ? getter.call(obj) : member.get(obj));
  var __privateAdd = (obj, member, value) => member.has(obj) ? __typeError("Cannot add the same private member more than once") : member instanceof WeakSet ? member.add(obj) : member.set(obj, value);
  var __privateSet = (obj, member, value, setter) => (__accessCheck(obj, member, "write to private field"), setter ? setter.call(obj, value) : member.set(obj, value), value);
  var __privateMethod = (obj, member, method) => (__accessCheck(obj, member, "access private method"), method);
  var __privateWrapper = (obj, member, setter, getter) => ({
    set _(value) {
      __privateSet(obj, member, value, setter);
    },
    get _() {
      return __privateGet(obj, member, getter);
    }
  });

  // packages/manifold/examples/fx-slot-swap.mjs
  var fx_slot_swap_exports = {};
  __export(fx_slot_swap_exports, {
    applySlot: () => applySlot,
    buildGraph: () => buildGraph,
    createProject: () => createProject,
    creatorSource: () => creatorSource,
    reconcileSlots: () => reconcileSlots,
    restoreProject: () => restoreProject,
    source: () => source2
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
    const labels = new Map((spec.parameters ?? []).map((parameter) => [parameter.id, parameter]));
    if (labels.size !== ports.parameters.length) throw new Error(`Parameter count differs for ${id}`);
    const parameters = ports.parameters.map((contract) => {
      const display = labels.get(contract.id);
      const choiceValues = display?.choices?.map((_, index) => display.choiceValues?.[index] ?? index);
      if (!display || Boolean(display.choices || display.discrete) !== contract.discrete || choiceValues && (choiceValues.length !== display.choices.length || choiceValues[0] !== contract.min || choiceValues.at(-1) !== contract.max || choiceValues.some((value, index) => !Number.isInteger(value) || value < contract.min || value > contract.max || index > 0 && value <= choiceValues[index - 1]))) {
        throw new Error(`Parameter contract differs for ${id}:${contract.id}`);
      }
      const name = PARAMETER_NAMES[id]?.[contract.id];
      if (!name) throw new Error(`Missing author parameter name for ${id}:${contract.id}`);
      return { ...contract, ...display, name };
    });
    if (!NODE_METADATA[id]) throw new Error(`Missing node description for ${id}`);
    return [id, {
      ...NODE_METADATA[id],
      label: spec.label,
      ...spec.fixedId === void 0 ? {} : { fixedId: spec.fixedId },
      ...parameters.length ? { parameters } : {},
      code: ports.code,
      args: ports.args,
      configuration: ports.configuration,
      inputs: ports.inputs.map((port) => port.signal),
      // Parameter ports carry the author name of the parameter they modulate.
      inputNames: ports.inputs.map((port) => port.parameter === void 0 ? port.name : PARAMETER_NAMES[id][port.parameter]),
      inputParameters: ports.inputs.map((port) => port.parameter ?? null),
      output: ports.outputs[0]?.signal ?? null,
      outputs: ports.outputs.map((port) => port.signal),
      outputNames: ports.outputs.map((port) => port.name)
    }];
  }));
  var mixerParameterId = (index, pan) => index < 32 ? index + (pan ? 33 : 1) : 67 + (index - 32) * 2 + Number(pan);
  var validMixerInputs = (inputs) => Number.isInteger(inputs) && inputs >= 1 && Math.fround(inputs) === inputs && mixerParameterId(inputs - 1, true) <= 4294967295;
  var VOICE_LANES = ["gate", "note", "pitch", "velocity"];
  var validVoiceCount = (voices) => Number.isInteger(voices) && voices >= 1 && Math.fround(voices) === voices;
  var withParameterPorts = (spec, signalInputs, signalNames) => ({
    ...spec,
    inputs: [...signalInputs, ...spec.parameters.map(() => "control")],
    inputNames: [...signalNames, ...spec.parameters.map((parameter) => parameter.name)],
    inputParameters: [...signalInputs.map(() => null), ...spec.parameters.map((parameter) => parameter.id)]
  });
  function configuredWorkspaceType(node) {
    const base = WORKSPACE_TYPES[node.type];
    if (node.type === "voice-allocator") {
      const voices = node.a ?? base.args.a;
      if (!validVoiceCount(voices)) throw new Error("Voice allocator voices must be a positive integer");
      const lanes = Array.from({ length: voices }, (_, voice) => VOICE_LANES.map((lane) => `${lane}-${voice + 1}`)).flat();
      return withParameterPorts(
        { ...base, output: "control", outputs: lanes.map(() => "control"), outputNames: lanes },
        ["midi", ...Array.from({ length: voices }, () => "control")],
        ["midi", ...Array.from({ length: voices }, (_, voice) => `level-${voice + 1}`)]
      );
    }
    if (node.type !== "mixer") return base;
    const count = node.a ?? base.args.a;
    if (!validMixerInputs(count)) throw new Error("Mixer inputs must fit the graph port and parameter representation");
    const inputNames = Array.from({ length: count }, (_, index) => `in-${index + 1}`);
    const parameter = (index, pan) => ({
      ...base.parameters.find((entry) => entry.id === (pan ? 33 : 1)),
      id: mixerParameterId(index, pan),
      name: `input${index + 1}${pan ? "Pan" : "Gain"}`,
      label: `Input ${index + 1} ${pan ? "pan" : "gain"}`
    });
    const parameters = [
      base.parameters[0],
      ...Array.from({ length: count }, (_, i) => parameter(i, false)),
      ...Array.from({ length: count }, (_, i) => parameter(i, true))
    ];
    return withParameterPorts({ ...base, parameters }, inputNames.map(() => "audio"), inputNames);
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
        for (let offset = 0; offset < encoded.length; offset += 8190) {
          part += String.fromCharCode(...encoded.subarray(offset, offset + 8190));
        }
        parts.push(part);
      }
    }
    return parts.join("");
  }
  var BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  function validMetadata({ sourceRate, frames, label }) {
    return Number.isInteger(sourceRate) && sourceRate >= 8e3 && sourceRate <= 384e3 && Number.isSafeInteger(frames) && frames >= 1 && Number.isSafeInteger(frames * 8) && typeof label === "string";
  }
  function encodeSampleAsset(nodeId, stereo2, sourceRate, label) {
    const frames = stereo2?.length / 2;
    if (!(stereo2 instanceof Float32Array) || !validMetadata({ sourceRate, frames, label }) || stereo2.some((sample) => !Number.isFinite(sample))) {
      throw new TypeError("Invalid decoded stereo sample");
    }
    const bytes = new Uint8Array(stereo2.length * 4);
    const view = new DataView(bytes.buffer);
    for (let index = 0; index < stereo2.length; index++) view.setFloat32(index * 4, stereo2[index], true);
    return { nodeId, sourceRate, frames, label, pcmF32Base64: encodedBytes(bytes) };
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
    inputs: spec.inputNames.map((name, i) => spec.inputParameters?.[i] == null ? { name, signal: spec.inputs[i] } : { name, signal: spec.inputs[i], parameter: spec.inputParameters[i] }),
    outputs: spec.outputNames.map((name, i) => ({ name, signal: spec.outputs[i] }))
  });
  var nodePorts = (node) => specPorts(configuredWorkspaceType(node));
  var nodeParameters = (node) => configuredWorkspaceType(node).parameters ?? [];
  var compareEdge = (a, b) => a.to - b.to || a.inputPort - b.inputPort;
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
  var comparePath = (a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0;
  var validArguments = (type, node) => Object.entries(PORT_CATALOG[type].args).every(([key, value]) => {
    const field = Object.values(PORT_CATALOG[type].configuration).find((field2) => field2.argument === key);
    return field ? Number.isFinite(node[key]) && node[key] >= field.min && node[key] <= (field.max ?? Infinity) && (type !== "mixer" || key !== "a" || validMixerInputs(node[key])) && (!["loop-capture", "retrospective-capture"].includes(type) || key !== "a" || node[key] > 0) : node[key] === value;
  });
  var configuredNode = (type, node, config) => {
    if (!record(config)) fail("invalid-configuration", "Constructor configuration must be an object");
    const result = { ...node };
    for (const [name, value] of Object.entries(config)) {
      const field = PORT_CATALOG[type].configuration[name];
      if (!Object.hasOwn(PORT_CATALOG[type].configuration, name) || !Number.isFinite(value) || value < field.min || value > (field.max ?? Infinity) || type === "mixer" && name === "inputs" && !validMixerInputs(value) || name === "capacitySeconds" && value <= 0) fail("invalid-configuration", `Invalid ${type} constructor field ${name}`);
      result[field.argument] = value;
    }
    return result;
  };
  function validateIoLayout(layout, nodes) {
    if (!exactKeys(layout, ["version", "inputs", "outputs", "inputBindings", "outputBindings"]) || layout.version !== 1) {
      fail("invalid-io", "Expected an I/O layout version 1");
    }
    const types = new Map(nodes.map((node) => [node.id, node.type]));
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
      if (!exactKeys(binding, ["nodeId", "channels"]) || !Number.isInteger(binding.nodeId) || !["input.raw", "input.sidechain", "input.monitor"].includes(types.get(binding.nodeId)) || bound.has(binding.nodeId) || !Array.isArray(binding.channels) || binding.channels.length !== 2) {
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
    for (const node of nodes) if (["input.raw", "input.sidechain", "input.monitor"].includes(node.type) && !bound.has(node.id)) {
      fail("invalid-io", "Every host input node needs an explicit binding, including silence");
    }
    for (const route of layout.outputBindings) {
      if (route === null) continue;
      if (!exactKeys(route, ["nodeId", "outputPort", "channel"]) || !Number.isInteger(route.nodeId) || !Number.isInteger(route.outputPort) || route.outputPort < 0 || !Number.isInteger(route.channel) || route.channel < 0 || route.channel > 1 || PORT_CATALOG[types.get(route.nodeId)]?.outputs[route.outputPort]?.signal !== "audio") {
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
    const nodes = new Set(signal.nodes.map((node) => node.id));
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
    const nodes = new Map(signal.nodes.map((node) => [node.id, node]));
    const parameters = new Map(signal.initialParameters.map((entry) => [`${entry.nodeId}:${entry.id}`, entry.value]));
    const paths = /* @__PURE__ */ new Set();
    const targets = /* @__PURE__ */ new Set();
    const result = [];
    for (const entry of endpoints) {
      if (!exactKeys(entry, ["path", "kind", "nodeId", "id", "min", "max", "default"]) || entry.kind !== "parameter" || typeof entry.path !== "string" || !endpointPath.test(entry.path) || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id) || !Number.isFinite(entry.min) || !Number.isFinite(entry.max) || !Number.isFinite(entry.default) || Math.fround(entry.min) >= Math.fround(entry.max) || entry.default < entry.min || entry.default > entry.max) {
        fail("invalid-endpoint", "Parameter endpoint has an invalid path, shape, or range");
      }
      const target = `${entry.nodeId}:${entry.id}`;
      const node = nodes.get(entry.nodeId);
      const spec = node && nodeParameters(node).find((parameter) => parameter.id === entry.id);
      if (!spec || !parameters.has(target) || entry.min < spec.min || entry.max > spec.max || Math.fround(parameters.get(target)) < Math.fround(entry.min) || Math.fround(parameters.get(target)) > Math.fround(entry.max) || spec.discrete && [entry.min, entry.max, entry.default].some((value) => !Number.isInteger(value))) {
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
    }).sort((a, b) => a.slot - b.slot));
  }
  function validateHostBindings(signal, bindings) {
    if (!Array.isArray(bindings)) {
      fail("invalid-host-bindings", "Expected host bindings");
    }
    const parameters = new Set(signal.initialParameters.map((entry) => `${entry.nodeId}:${entry.id}`));
    const slots = /* @__PURE__ */ new Set();
    const targets = /* @__PURE__ */ new Set();
    return stable(bindings.map((entry) => {
      if (!exactKeys(entry, ["slot", "nodeId", "id"]) || !Number.isInteger(entry.slot) || entry.slot < 0 || entry.slot > 4294967295 - 16777216 || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id)) {
        fail("invalid-host-binding", "Host binding has invalid fields");
      }
      const target = `${entry.nodeId}:${entry.id}`;
      if (!parameters.has(target) || slots.has(entry.slot) || targets.has(target)) {
        fail("invalid-host-binding", "Host slot and graph parameter must each be unique");
      }
      slots.add(entry.slot);
      targets.add(target);
      return copy(entry);
    }).sort((a, b) => a.slot - b.slot));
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
    constructor(node, name) {
      Object.defineProperty(this, "node", { value: node });
      this.name = name;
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
      const node = candidate.find(this.node.id);
      candidate.setParameter(node, id, initial);
      candidate.registerParameter(path, node, id, { min, max, default: initial });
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
    input(name) {
      return __privateMethod(this, _NodeHandle_instances, port_fn).call(this, "inputs", name);
    }
    output(name) {
      return __privateMethod(this, _NodeHandle_instances, port_fn).call(this, "outputs", name);
    }
    parameter(name) {
      const names = this.graph.describeNode(this).parameters.map((p) => p.name).filter(Boolean);
      if (!names.includes(name)) fail("unknown-parameter", `${this.type} has no named parameter ${name}; available: ${names.join(", ") || "numeric parameters only"}`);
      return new ParameterRef(this, name);
    }
  };
  _NodeHandle_instances = new WeakSet();
  port_fn = function(direction, name) {
    this.graph.assertHandle(this);
    const ports = this.graph.describeNode(this)[direction];
    const index = ports.findIndex((port) => port.name === name);
    if (index < 0) fail(
      "unknown-port",
      `${this.type} has no ${direction} port ${name}`,
      { nodeId: this.id, direction, name }
    );
    return new PortRef(this.graph, this.id, this.generation, direction, index, ports[index]);
  };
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
    setInputSource(source3) {
      if (__privateGet(this, _io)) fail("declared-io", "Use declared input buses instead of the legacy input recipe");
      if (!["none", "external"].includes(source3)) {
        fail("invalid-input-source", "Input source must be external or none");
      }
      if (__privateGet(this, _inputSource) !== source3) {
        __privateSet(this, _inputSource, source3);
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    setSidechainSource(source3) {
      if (__privateGet(this, _io)) fail("declared-io", "Use declared input buses instead of the legacy sidechain recipe");
      if (!["none", "oscillator", "microphone"].includes(source3)) {
        fail("invalid-sidechain-source", "Sidechain source must be none, oscillator, or microphone");
      }
      if (__privateGet(this, _sidechainSource) !== source3) {
        __privateSet(this, _sidechainSource, source3);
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
    registerCaptureSource(handle, name, kind = "custom", id = null) {
      this.assertHandle(handle);
      if (!["loop-capture", "retrospective-capture"].includes(handle.type) || typeof name !== "string" || !name || name.trim() !== name || name.length > 80 || !["input", "sidechain", "layer", "custom"].includes(kind) || __privateGet(this, _captureSources).some((source3) => source3.nodeId === handle.id)) {
        fail("invalid-capture-source", "Capture source needs a unique prepared capture node, name, and kind");
      }
      const used = new Set(__privateGet(this, _captureSources).map((source3) => source3.id));
      const sourceId = id ?? Array.from({ length: 256 }, (_, candidate) => candidate).find((candidate) => !used.has(candidate));
      if (!Number.isInteger(sourceId) || sourceId < 0 || sourceId > 255 || used.has(sourceId)) {
        fail("invalid-capture-source", "Capture source ID must be a unique byte");
      }
      __privateGet(this, _captureSources).push({ id: sourceId, nodeId: handle.id, name, kind });
      __privateGet(this, _defaultCaptureSourceId) ?? __privateSet(this, _defaultCaptureSourceId, sourceId);
      __privateGet(this, _selectedCaptureSourceId) ?? __privateSet(this, _selectedCaptureSourceId, sourceId);
      __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source3) => source3.id === __privateGet(this, _selectedCaptureSourceId)).nodeId);
      __privateWrapper(this, _revision)._++;
      return this;
    }
    selectCaptureSource(id) {
      if (!__privateGet(this, _captureSources).some((source3) => source3.id === id)) {
        fail("unknown-capture-source", "Capture source ID is not registered");
      }
      if (__privateGet(this, _selectedCaptureSourceId) !== id) {
        __privateSet(this, _selectedCaptureSourceId, id);
        __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source3) => source3.id === id).nodeId);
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
      const required2 = ["inputs", "outputs", "nodes", "connections", "initialParameters"];
      const keys = Object.keys(signal ?? {});
      if (!record(signal) || required2.some((key) => !Object.hasOwn(signal, key)) || keys.some((key) => ![
        ...required2,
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
      for (const node of signal.nodes) {
        const spec = record(node) && Object.hasOwn(WORKSPACE_TYPES, node.type) ? WORKSPACE_TYPES[node.type] : void 0;
        if (!spec || !Number.isInteger(node.id) || node.id < 1 || node.id > 4294967295 || seen.has(node.id) || !exactKeys(node, ["id", "type", ...Object.keys(spec.args)]) || !validArguments(node.type, node)) {
          fail("invalid-project-node", "Project has an unknown, duplicate, or invalid graph node");
        }
        seen.add(node.id);
        if (node.id === 1 || node.id === 3) {
          if (node.type !== (node.id === 1 ? "input.raw" : "output")) {
            fail("invalid-project-boundary", "Project boundary IDs have the wrong type");
          }
        } else {
          const config = Object.fromEntries(Object.entries(PORT_CATALOG[node.type].configuration).map(([name, field]) => [name, node[field.argument]]));
          graph.add(node.type, { id: node.id, config });
        }
      }
      if (!seen.has(1) || !seen.has(3)) fail("missing-project-boundary", "Project needs input and output boundary nodes");
      if (signal.captureSources !== void 0 || signal.defaultCaptureSourceId !== void 0 || signal.selectedCaptureSourceId !== void 0) {
        if (!Array.isArray(signal.captureSources) || signal.captureSources.length < 1) {
          fail("invalid-capture-sources", "Project capture registry must contain a source");
        }
        for (const source3 of signal.captureSources) {
          if (!exactKeys(source3, ["id", "nodeId", "name", "kind"])) {
            fail("invalid-capture-source", "Project capture source has invalid fields");
          }
          const handle = graph.find(source3.nodeId);
          if (!handle) fail("invalid-capture-source", "Project capture source node is missing");
          graph.registerCaptureSource(handle, source3.name, source3.kind, source3.id);
        }
        if (!__privateGet(graph, _captureSources).some((source3) => source3.id === signal.defaultCaptureSourceId) || !__privateGet(graph, _captureSources).some((source3) => source3.id === signal.selectedCaptureSourceId && source3.nodeId === signal.selectedCaptureNodeId)) {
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
          const node = graph.find(asset?.nodeId);
          if (!node || !PCM_ASSET_TYPES.has(node.type) || __privateGet(graph, _assets).has(node.id)) {
            fail("invalid-asset-node", "PCM asset needs a unique compatible graph node");
          }
          let portable;
          try {
            portable = validateSampleAsset(asset);
          } catch {
            fail("invalid-asset", "Sample asset has invalid metadata or PCM");
          }
          if (portable.nodeId !== node.id) fail("invalid-asset-node", "PCM asset node changed during validation");
          __privateGet(graph, _assets).set(node.id, portable);
        }
      }
      if (project.targets !== void 0) {
        if (!Array.isArray(project.targets)) fail("invalid-targets", "Expected partial targets");
        for (const target of project.targets) {
          const node = graph.find(target?.nodeId);
          if (!node) fail("invalid-target-node", "Partial target needs a graph node");
          const validated = validatePartialTarget(node, target);
          const key = `${node.id}:${validated.target}`;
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
      const parameters = /* @__PURE__ */ new Set();
      for (const entry of signal.initialParameters) {
        if (!exactKeys(entry, ["nodeId", "id", "value"]) || !Number.isInteger(entry.nodeId) || !Number.isInteger(entry.id)) {
          fail("invalid-project-parameter", "Project parameter has invalid fields");
        }
        const handle = graph.find(entry.nodeId);
        const key = `${entry.nodeId}:${entry.id}`;
        if (!handle || parameters.has(key) || !__privateGet(graph, _parameters).has(key)) {
          fail("invalid-project-parameter", "Project parameter is unknown or repeated");
        }
        parameters.add(key);
        graph.setParameter(handle, entry.id, entry.value);
      }
      for (const key of __privateGet(graph, _parameters).keys()) {
        if (parameters.has(key)) continue;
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
    setSampleAsset(handle, stereo2, sourceRate, label = "") {
      this.assertHandle(handle);
      if (!PCM_ASSET_TYPES.has(handle.type)) {
        fail("invalid-asset-node", "PCM needs a compatible sample or loop node");
      }
      if (__privateGet(this, _sampleBindings).has(handle.id)) {
        fail("invalid-asset-node", "Remove the shared sample binding before assigning PCM");
      }
      let asset;
      try {
        asset = encodeSampleAsset(handle.id, stereo2, sourceRate, label);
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
        for (const [target, source3] of __privateGet(this, _sampleBindings)) {
          if (source3 === handle.id) __privateGet(this, _sampleBindings).delete(target);
        }
        __privateWrapper(this, _revision)._++;
      }
      return this;
    }
    bindSampleAsset(source3, target) {
      this.assertHandle(source3);
      this.assertHandle(target);
      if (source3.type !== "sample-region" || target.type !== "sample-region" || source3.id === target.id || !__privateGet(this, _assets).has(source3.id) || __privateGet(this, _assets).has(target.id)) {
        fail("invalid-sample-binding", "Bind a region with PCM to a distinct unowned region");
      }
      if (__privateGet(this, _sampleBindings).get(target.id) !== source3.id) {
        __privateGet(this, _sampleBindings).set(target.id, source3.id);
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
      return stable([...__privateGet(this, _sampleBindings)].sort((a, b) => a[0] - b[0]).map(([nodeId, sourceNodeId]) => ({ sourceNodeId, nodeId })));
    }
    listSampleAssets() {
      return stable([...__privateGet(this, _assets).values()].sort((a, b) => a.nodeId - b.nodeId).map(copy));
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
      return stable([...__privateGet(this, _targets).values()].sort((a, b) => a.nodeId - b.nodeId || a.target - b.target).map(copy));
    }
    assertHandle(handle) {
      if (!(handle instanceof NodeHandle) || handle.graph !== this || __privateGet(this, _generations).get(handle.id) !== handle.generation || __privateGet(this, _nodes).get(handle.id)?.type !== handle.type) {
        fail("stale-handle", "Node handle does not refer to a current graph instance");
      }
    }
    /** Actual configured ports and parameters, shared by lookup and mutation. */
    describeNode(handle) {
      this.assertHandle(handle);
      const node = __privateGet(this, _nodes).get(handle.id);
      return stable({ ...copy(node), ...copy(nodePorts(node)), parameters: copy(nodeParameters(node)) });
    }
    add(type, { id, config = {} } = {}) {
      getPrimitive(type);
      if (!Number.isInteger(id) || id < 1 || id > 4294967295 || __privateGet(this, _nodes).has(id)) {
        fail("invalid-id", "Node ID must be an unused integer in the unsigned 32-bit node ID format", { id });
      }
      if (type === "output" || id === 1 || id === 3) {
        fail("reserved-boundary", "Input and output boundary nodes have fixed IDs");
      }
      const node = configuredNode(type, { id, type, ...PORT_CATALOG[type].args }, config);
      const handle = __privateMethod(this, _GraphWorkspace_instances, insert_fn).call(this, id, type);
      __privateGet(this, _nodes).set(id, node);
      if (type === "mixer") {
        const supported = new Set(nodeParameters(node).map((parameter) => parameter.id));
        for (const [key, parameter] of __privateGet(this, _parameters)) {
          if (parameter.nodeId === id && !supported.has(parameter.id)) __privateGet(this, _parameters).delete(key);
        }
        for (const parameter of nodeParameters(node)) {
          const key = `${id}:${parameter.id}`;
          if (!__privateGet(this, _parameters).has(key)) __privateGet(this, _parameters).set(key, { nodeId: id, id: parameter.id, value: parameter.default });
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
          const supported = new Set(nodeParameters(next).map((parameter) => parameter.id));
          if ([...__privateGet(this, _edges).values()].some((edge) => edge.to === handle.id && edge.inputPort >= next.a) || [...__privateGet(this, _endpoints).values(), ...__privateGet(this, _hostBindings).values()].some((entry) => entry.nodeId === handle.id && !supported.has(entry.id))) {
            fail("configuration-in-use", "Remove cables and published parameters before removing their ports");
          }
          for (const [key, parameter] of __privateGet(this, _parameters)) if (parameter.nodeId === handle.id && !supported.has(parameter.id)) {
            __privateGet(this, _parameters).delete(key);
            __privateGet(this, _omittedParameters).delete(key);
          }
          for (const parameter of nodeParameters(next)) {
            const key = `${handle.id}:${parameter.id}`;
            if (!__privateGet(this, _parameters).has(key)) __privateGet(this, _parameters).set(key, { nodeId: handle.id, id: parameter.id, value: parameter.default });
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
      for (const node of __privateGet(this, _nodes).values()) if (["loop-capture", "retrospective-capture"].includes(node.type)) {
        bytes += Math.max(1, Math.round(Math.fround(Math.fround(sampleRate) * Math.fround(node.a)))) * 8;
        if (!Number.isSafeInteger(bytes)) fail("resource-size-overflow", "Capture storage size cannot be represented");
      }
      return bytes;
    }
    find(id) {
      const node = __privateGet(this, _nodes).get(id);
      return node ? new NodeHandle(this, id, __privateGet(this, _generations).get(id), node.type) : void 0;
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
      for (let i = 0; i < queue.length; i++) {
        for (const edge of __privateGet(this, _edges).values()) {
          if (edge.from === queue[i] && !descendants.has(edge.to) && __privateGet(this, _nodes).get(edge.to)?.type !== "cv-feedback") {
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
      if (__privateGet(this, _captureSources).some((source3) => source3.nodeId === handle.id)) {
        __privateSet(this, _captureSources, __privateGet(this, _captureSources).filter((source3) => source3.nodeId !== handle.id));
        if (__privateGet(this, _defaultCaptureSourceId) !== null && !__privateGet(this, _captureSources).some((source3) => source3.id === __privateGet(this, _defaultCaptureSourceId))) {
          __privateSet(this, _defaultCaptureSourceId, __privateGet(this, _captureSources)[0]?.id ?? null);
        }
        if (__privateGet(this, _selectedCaptureSourceId) !== null && !__privateGet(this, _captureSources).some((source3) => source3.id === __privateGet(this, _selectedCaptureSourceId))) {
          __privateSet(this, _selectedCaptureSourceId, __privateGet(this, _defaultCaptureSourceId));
        }
        __privateSet(this, _selectedCaptureNodeId, __privateGet(this, _captureSources).find((source3) => source3.id === __privateGet(this, _selectedCaptureSourceId))?.nodeId ?? null);
      }
      if (__privateGet(this, _selectedCaptureNodeId) === handle.id) __privateSet(this, _selectedCaptureNodeId, null);
      __privateGet(this, _assets).delete(handle.id);
      for (const key of __privateGet(this, _targets).keys()) {
        if (key.startsWith(`${handle.id}:`)) __privateGet(this, _targets).delete(key);
      }
      for (const [target, source3] of __privateGet(this, _sampleBindings)) {
        if (source3 === handle.id || target === handle.id) __privateGet(this, _sampleBindings).delete(target);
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
      const spec = nodeParameters(__privateGet(this, _nodes).get(handle.id)).find((parameter) => parameter.id === id);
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
      for (const parameter of this.snapshot().initialParameters) {
        const key = `${parameter.nodeId}:${parameter.id}`;
        if (targets.has(key)) continue;
        let slot = 0;
        while (occupied.has(slot)) slot++;
        if (parameter.nodeId === endpoint.nodeId && parameter.id === endpoint.id) return slot;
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
      return stable([...__privateGet(this, _hostAssignments).values()].sort((a, b) => a.slot - b.slot).map(copy));
    }
    listHostBindings() {
      return stable([...__privateGet(this, _hostBindings).values()].sort((a, b) => a.slot - b.slot).map(copy));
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
        nodes: [...__privateGet(this, _nodes).values()].sort((a, b) => a.id - b.id).map(copy),
        connections: [...__privateGet(this, _edges).values()].sort(compareEdge).map(copy),
        initialParameters: [...__privateGet(this, _parameters).values()].sort((a, b) => a.nodeId - b.nodeId || a.id - b.id).map(copy),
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
    for (const parameter of WORKSPACE_TYPES[type].parameters ?? []) {
      __privateGet(this, _parameters).set(`${id}:${parameter.id}`, { nodeId: id, id: parameter.id, value: parameter.default });
    }
    return new NodeHandle(this, id, generation, type);
  };
  assertPort_fn = function(ref, direction) {
    if (!(ref instanceof PortRef) || ref.graph !== this || ref.direction !== direction || __privateGet(this, _generations).get(ref.nodeId) !== ref.generation || !__privateGet(this, _nodes).has(ref.nodeId) || nodePorts(__privateGet(this, _nodes).get(ref.nodeId))[direction][ref.index]?.name !== ref.name) {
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
  function validatePartialTarget(node, entry) {
    const targets = PARTIAL_TARGET_TYPES[node.type];
    const target = entry?.target ?? 0;
    if (!targets) fail("invalid-target-node", `${node.type} does not play partial sets`);
    if (!targets.includes(target)) fail("invalid-target-node", `${node.type} has no partial target ${target}`);
    const fundamental = entry?.fundamental;
    if (!Number.isFinite(fundamental) || fundamental <= 0 || fundamental > 24e3) fail("invalid-target", "Partial fundamental must be 0\u201324000 Hz");
    const values = entry?.values;
    if (!Array.isArray(values) || values.length === 0 || values.length % 4 !== 0 || values.length > MAX_PARTIALS * 4 || values.some((value) => !Number.isFinite(value))) fail("invalid-target", `Partial values are 1\u2013${MAX_PARTIALS} finite (frequency, amplitude, phase, decay) rows`);
    for (let row = 0; row < values.length; row += 4) {
      if (values[row] < 0 || values[row] > 24e3 || values[row + 1] < 0 || values[row + 3] < 0) fail("invalid-target", "Partial frequency 0\u201324000 Hz, amplitude and decay non-negative");
    }
    return Object.freeze({ nodeId: node.id, target, fundamental, values: Object.freeze(values.map(Number)) });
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
    sampleAsset(nodeId, stereo2, sourceRate, label, applySample) {
      if (typeof applySample !== "function") fail("sample-unavailable", "Prepared host has no sample adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, async () => {
        const staged = __privateGet(this, _graph).fork();
        const node = staged.find(nodeId);
        if (!node) fail("missing-node", `Sample node ${nodeId} is unavailable`);
        staged.setSampleAsset(node, stereo2, sourceRate, label);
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
    parameterWithControl(parameter, { path, value } = {}) {
      if (!__privateGet(this, _applyParameter)) fail("parameter-unavailable", "Prepared host has no parameter adapter");
      return __privateMethod(this, _LiveGraphSession_instances, enqueue_fn).call(this, () => __privateMethod(this, _LiveGraphSession_instances, parameterChange_fn).call(this, parameter?.nodeId, parameter?.id, parameter?.value, { path, value }));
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
      const node = staged.find(nodeId);
      if (!node) fail("missing-node", `Published parameter node ${nodeId} is unavailable`);
      staged.setParameter(node, id, value);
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
      const source3 = staged.find(from);
      if (!source3) fail("missing-node", `Source node ${from} is unavailable`);
      sourcePort = source3.output(output2);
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
        const node = staged.find(edit.nodeId);
        if (!node) fail("missing-node", `Parameter node ${edit.nodeId} is unavailable`);
        staged.setParameter(node, edit.id, edit.value);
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
    const node = staged.find(nodeId);
    if (!node) fail("missing-node", `Parameter node ${nodeId} is unavailable`);
    staged.setParameter(node, id, value);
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

  // packages/manifold/examples/fx-slot-creator-source.generated.mjs
  var source = "// Imports \u2014 public graph tools and the DSP definitions this sketch uses.\n// Examples name imports so you can trace each tool to its module.\n// Alternative: import * as manifold from 'manifold/graph';\n// Then use manifold.createGraphWorkspace(), manifold.gain, etc.\nimport { createGraphWorkspace, GraphContractError } from '@shamanicarts/manifold/graph';\nimport {\n  gain as gainDefinition,\n  stereoWidener as stereoWidenerDefinition,\n  sum2 as sum2Definition,\n} from '@shamanicarts/manifold/primitives';\n\nexport default function createProject() {\n  // Interface and reusable graph definition \u2014 stable paths retain saved controls.\n  const SLOT = {\n    slotA: {\n      source: 4,\n      gain: 6,\n      gate: 7,\n      mix: 8,\n      width: 14,\n      widthGate: 15,\n    },\n    slotB: {\n      source: 8,\n      gain: 10,\n      gate: 11,\n      mix: 12,\n      width: 16,\n      widthGate: 17,\n    },\n  };\n  const selectPath = (name) => `/test/fxslot/${name}/select`;\n  const amountPath = (name, effect) => `/test/fxslot/${name}/${effect}/amount`;\n  const nodePath = (name, role) => `/test/fxslot/${name}/nodes/${role}`;\n  const required = (graph, path) => {\n    const node = graph.findInstance(path);\n    if (!node) throw new GraphContractError('missing-instance', `Missing graph instance: ${path}`);\n    return node;\n  };\n  const nextId = (graph, preferred) => {\n    if (!graph.find(preferred)) return preferred;\n    for (let id = 2; id <= 65535; id++) if (!graph.find(id)) return id;\n    throw new GraphContractError('project-size', 'No free graph node IDs');\n  };\n  const inputPath = '/test/fxslot/nodes/input_trim',\n    masterPath = '/test/fxslot/nodes/master';\n  function buildGraph() {\n    const graph = createGraphWorkspace().setInputSource('external');\n    const inputTrim = graph.add(gainDefinition.type, { id: 4 });\n    graph.registerInstance(inputPath, inputTrim);\n    inputTrim.parameter('level').set(1);\n    graph.registerParameter(\n      '/test/fxslot/input_gain',\n      inputTrim,\n      inputTrim.parameter('level').description.id,\n      { min: 0, max: 2, default: 1 },\n    );\n    graph.bindHostSlot(0, inputTrim, inputTrim.parameter('level').description.id);\n    graph.connect(graph.input.output('out'), inputTrim.input('audio'));\n    for (const [name, ids] of Object.entries(SLOT)) {\n      const source = graph.find(ids.source);\n      const gain = graph.add(gainDefinition.type, { id: ids.gain });\n      const gate = graph.add(gainDefinition.type, { id: ids.gate });\n      const mix = graph.add(sum2Definition.type, { id: ids.mix });\n      graph.registerInstance(nodePath(name, 'gain'), gain);\n      graph.registerInstance(nodePath(name, 'gain_gate'), gate);\n      graph.registerInstance(nodePath(name, 'mix'), mix);\n      gain.parameter('level').set(0.8);\n      gate.parameter('level').set(1);\n      graph.connect(source.output('out'), gain.input('audio'));\n      graph.connect(gain.output('out'), gate.input('audio'));\n      graph.connect(gate.output('out'), mix.input('a'));\n      graph.registerControl(selectPath(name), {\n        min: 0,\n        max: 1,\n        default: 0,\n        discrete: true,\n      });\n      graph.registerControl(amountPath(name, 'gain'), {\n        min: 0,\n        max: 2,\n        default: 0.8,\n      });\n      graph.registerControl(amountPath(name, 'width'), {\n        min: 0,\n        max: 2,\n        default: 1.6,\n      });\n    }\n    const master = graph.add(gainDefinition.type, { id: 13 });\n    graph.registerInstance(masterPath, master);\n    master.parameter('level').set(1);\n    graph.connect(graph.find(12).output('out'), master.input('audio'));\n    graph.connect(master.output('out'), graph.output.input('in'));\n    return graph;\n  }\n  function slotName(path) {\n    return Object.keys(SLOT).find((name) => path.startsWith(`/test/fxslot/${name}/`));\n  }\n  function applySlot(graph, path, value) {\n    const name = slotName(path);\n    if (!name || !Number.isFinite(value)) {\n      throw new GraphContractError('unknown-control', `Unknown FX slot control: ${path}`);\n    }\n    const ids = SLOT[name];\n    if (path === selectPath(name)) {\n      const selected = Math.max(0, Math.min(1, Math.floor(value + 0.5)));\n      graph.setControl(path, selected);\n      const widthPath = nodePath(name, 'width');\n      const gatePath = nodePath(name, 'width_gate');\n      if (selected === 1 && !graph.findInstance(widthPath)) {\n        const width = graph.add(stereoWidenerDefinition.type, {\n          id: nextId(graph, ids.width),\n        });\n        const gate = graph.add(gainDefinition.type, {\n          id: nextId(graph, ids.widthGate),\n        });\n        graph.registerInstance(widthPath, width);\n        graph.registerInstance(gatePath, gate);\n        width.parameter('width').set(graph.findControl(amountPath(name, 'width')).value);\n        width.parameter('monoLowCutoff').set(160);\n        width.parameter('monoLow').set(1);\n        gate.parameter('level').set(0);\n        const source = name === 'slotA' ? inputPath : nodePath('slotA', 'mix');\n        graph.connect(required(graph, source).output('out'), width.input('audio'));\n        graph.connect(width.output('out'), gate.input('audio'));\n        graph.connect(gate.output('out'), required(graph, nodePath(name, 'mix')).input('b'));\n      }\n      graph.setParameter(required(graph, nodePath(name, 'gain_gate')), 0, selected === 0 ? 1 : 0);\n      if (graph.findInstance(gatePath)) {\n        graph.setParameter(required(graph, gatePath), 0, selected === 1 ? 1 : 0);\n      }\n      return;\n    }\n    for (const effect of ['gain', 'width']) {\n      if (path !== amountPath(name, effect)) continue;\n      graph.setControl(path, value);\n      const node = graph.findInstance(nodePath(name, effect));\n      if (node) graph.setParameter(node, 0, value);\n      return;\n    }\n    throw new GraphContractError('unknown-control', `Unknown FX slot control: ${path}`);\n  }\n  function reconcileSlots(graph, previous) {\n    for (const name of Object.keys(SLOT)) {\n      const visited = previous.instances?.some((entry) => entry.path === nodePath(name, 'width'));\n      const selection = graph.findControl(selectPath(name)).value;\n      if (visited && !graph.findInstance(nodePath(name, 'width')))\n        applySlot(graph, selectPath(name), 1);\n      // Stored amounts are the canonical per-effect memory, including inactive effects.\n      for (const effect of ['gain', 'width'])\n        applySlot(\n          graph,\n          amountPath(name, effect),\n          graph.findControl(amountPath(name, effect)).value,\n        );\n      applySlot(graph, selectPath(name), selection);\n    }\n  }\n  // Composition \u2014 prepare the authored input-to-output graph.\n  const graph = buildGraph();\n  // Presentation \u2014 retained and immediate views share these paths.\n  const view = [\n    {\n      id: 'input',\n      type: 'parameter',\n      path: '/test/fxslot/input_gain',\n      label: 'Input gain',\n      group: 'Routing',\n    },\n  ];\n  for (const name of Object.keys(SLOT)) {\n    const group = name === 'slotA' ? 'Slot A' : 'Slot B';\n    view.push({\n      id: name + '-select',\n      type: 'control',\n      path: selectPath(name),\n      label: 'Effect',\n      choices: ['Gain', 'Width'],\n      group,\n    });\n    for (const effect of ['gain', 'width'])\n      view.push({\n        id: name + '-' + effect,\n        type: 'control',\n        path: amountPath(name, effect),\n        label: effect === 'gain' ? 'Gain amount' : 'Width amount',\n        group,\n      });\n  }\n  // Live behavior \u2014 submit edits through the acknowledged session.\n  function onControl(session, path, value) {\n    session.transaction((graph) => applySlot(graph, path, value));\n  }\n  function paint(ui) {\n    for (const component of view) ui[component.type](component.path, component);\n  }\n  // Host hooks \u2014 live controls call onControl; paint renders accepted state.\n  return { graph, view, paint, onControl, reconcile: reconcileSlots };\n}\n";

  // packages/manifold/audio-graphs.js
  var AUDIO_CATALOG = Object.fromEntries(
    listPrimitives().map((p) => [p.type, { ...p, parameters: p.parameters ?? [] }])
  );

  // packages/manifold/device.js
  var references = /* @__PURE__ */ new WeakMap();
  var fail2 = (message) => {
    throw new GraphContractError("invalid-device", message);
  };
  var reference = (data, visible) => {
    const ref = Object.freeze(visible);
    references.set(ref, data);
    return ref;
  };
  var audioKind = (channels) => Object.freeze({ signal: "audio", channels });
  var mono = audioKind(1);
  var stereo = audioKind(2);
  var lanesOf = (ref) => {
    const data = references.get(ref);
    if (data.lanes) return data.lanes;
    const count = data.boundary ? data.channels : 2;
    return Array.from({ length: count }, (_, channel) => ({ ref, channel }));
  };
  var select = (ref) => (...channels) => {
    const data = references.get(ref);
    const lanes = lanesOf(ref);
    if (!channels.length || channels.some((c) => !Number.isInteger(c) || c < 0 || c >= lanes.length))
      fail2(`Select channels 0 to ${lanes.length - 1} of ${data.key ?? data.name}`);
    return audioReference(
      { owner: data.owner, direction: data.direction, signal: "audio", lanes: channels.map((c) => lanes[c]) },
      { channels: channels.length }
    );
  };
  var audioReference = (data, visible) => {
    const ref = reference(data, { ...visible, select: (...channels) => select(ref)(...channels) });
    return ref;
  };
  var audio = Object.freeze({
    mono,
    stereo,
    /** A bus of any width; one and two channels are mono and stereo. */
    channels(count) {
      if (!Number.isInteger(count) || count < 1) fail2("An audio bus has a whole number of channels, at least one");
      return count === 1 ? mono : count === 2 ? stereo : audioKind(count);
    },
    /** Channels of several sources as one source, for example a stereo pair from two mono buses. */
    join(...sources) {
      const datas = sources.map((ref) => references.get(ref));
      if (!datas.length || datas.some((d) => !d || d.signal !== "audio" || d.direction !== "outputs" || d.owner !== datas[0].owner))
        fail2("Join audio sources of one Device");
      return audioReference(
        { owner: datas[0].owner, direction: "outputs", signal: "audio", lanes: sources.flatMap(lanesOf) },
        { channels: sources.reduce((n, ref) => n + lanesOf(ref).length, 0) }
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

  // packages/manifold/examples/fx-slot-swap.mjs
  var SLOT = Object.freeze({
    slotA: { source: 4, gain: 6, gate: 7, mix: 8, width: 14, widthGate: 15 },
    slotB: { source: 8, gain: 10, gate: 11, mix: 12, width: 16, widthGate: 17 }
  });
  var selectPath = (name) => `/test/fxslot/${name}/select`;
  var amountPath = (name, effect) => `/test/fxslot/${name}/${effect}/amount`;
  var nodePath = (name, role) => `/test/fxslot/${name}/nodes/${role}`;
  var inputPath = "/test/fxslot/nodes/input_trim";
  var masterPath = "/test/fxslot/nodes/master";
  var required = (graph, path) => {
    const node = graph.findInstance(path);
    if (!node) throw new GraphContractError("missing-instance", `Missing graph instance: ${path}`);
    return node;
  };
  var nextId = (graph, preferred) => {
    if (!graph.find(preferred)) return preferred;
    for (let id = 2; id <= 65535; id++) if (!graph.find(id)) return id;
    throw new GraphContractError("project-size", "No free graph node IDs");
  };
  function restoreLegacyInstancePaths(graph) {
    if (graph.listInstances().length) return graph;
    const requiredNodes = [
      [inputPath, 4, "gain"],
      [masterPath, 13, "gain"],
      ...Object.entries(SLOT).flatMap(([name, ids]) => [
        [nodePath(name, "gain"), ids.gain, "gain"],
        [nodePath(name, "gain_gate"), ids.gate, "gain"],
        [nodePath(name, "mix"), ids.mix, "sum2"]
      ])
    ];
    if (!requiredNodes.every(([, id, type]) => graph.find(id)?.type === type)) {
      throw new GraphContractError(
        "unsupported-project",
        "Unidentified FX slot graph needs instance paths"
      );
    }
    for (const ids of Object.values(SLOT)) {
      const width = graph.find(ids.width);
      const gate = graph.find(ids.widthGate);
      if (Boolean(width) !== Boolean(gate) || width && width.type !== "stereo-widener" || gate && gate.type !== "gain") {
        throw new GraphContractError(
          "unsupported-project",
          "Legacy FX slot has an incomplete effect pair"
        );
      }
    }
    for (const [path, id] of requiredNodes) graph.registerInstance(path, graph.find(id));
    for (const [name, ids] of Object.entries(SLOT)) {
      if (graph.find(ids.width)?.type === "stereo-widener" && graph.find(ids.widthGate)?.type === "gain") {
        graph.registerInstance(nodePath(name, "width"), graph.find(ids.width));
        graph.registerInstance(nodePath(name, "width_gate"), graph.find(ids.widthGate));
      }
    }
    return graph;
  }
  function validateProjectGraph(graph) {
    const requiredNodes = [
      [inputPath, "gain"],
      [masterPath, "gain"],
      ...Object.keys(SLOT).flatMap((name) => [
        [nodePath(name, "gain"), "gain"],
        [nodePath(name, "gain_gate"), "gain"],
        [nodePath(name, "mix"), "sum2"]
      ])
    ];
    if (requiredNodes.some(([path, type]) => graph.findInstance(path)?.type !== type) || graph.findParameter("/test/fxslot/input_gain")?.nodeId !== graph.findInstance(inputPath).id) {
      throw new GraphContractError(
        "unsupported-project",
        "FX slot graph is missing its named nodes or input endpoint"
      );
    }
    for (const name of Object.keys(SLOT)) {
      const width = graph.findInstance(nodePath(name, "width"));
      const gate = graph.findInstance(nodePath(name, "width_gate"));
      if (Boolean(width) !== Boolean(gate) || width && width.type !== "stereo-widener" || gate && gate.type !== "gain") {
        throw new GraphContractError(
          "unsupported-project",
          "FX slot has an incomplete named effect pair"
        );
      }
      if (![selectPath(name), amountPath(name, "gain"), amountPath(name, "width")].every(
        (path) => graph.findControl(path)
      )) {
        throw new GraphContractError(
          "unsupported-project",
          "FX slot graph is missing project controls"
        );
      }
    }
    return graph;
  }
  function buildGraph() {
    const graph = createGraphWorkspace().setInputSource("external");
    const inputTrim = graph.add(gain.type, { id: 4 });
    graph.registerInstance(inputPath, inputTrim);
    inputTrim.parameter("level").set(1);
    graph.registerParameter(
      "/test/fxslot/input_gain",
      inputTrim,
      inputTrim.parameter("level").description.id,
      { min: 0, max: 2, default: 1 }
    );
    graph.bindHostSlot(0, inputTrim, inputTrim.parameter("level").description.id);
    graph.connect(graph.input.output("out"), inputTrim.input("audio"));
    for (const [name, ids] of Object.entries(SLOT)) {
      const source3 = graph.find(ids.source);
      const gain2 = graph.add(gain.type, { id: ids.gain });
      const gate = graph.add(gain.type, { id: ids.gate });
      const mix = graph.add(sum2.type, { id: ids.mix });
      graph.registerInstance(nodePath(name, "gain"), gain2);
      graph.registerInstance(nodePath(name, "gain_gate"), gate);
      graph.registerInstance(nodePath(name, "mix"), mix);
      gain2.parameter("level").set(0.8);
      gate.parameter("level").set(1);
      graph.connect(source3.output("out"), gain2.input("audio"));
      graph.connect(gain2.output("out"), gate.input("audio"));
      graph.connect(gate.output("out"), mix.input("a"));
      graph.registerControl(selectPath(name), {
        min: 0,
        max: 1,
        default: 0,
        discrete: true
      });
      graph.registerControl(amountPath(name, "gain"), {
        min: 0,
        max: 2,
        default: 0.8
      });
      graph.registerControl(amountPath(name, "width"), {
        min: 0,
        max: 2,
        default: 1.6
      });
    }
    const master = graph.add(gain.type, { id: 13 });
    graph.registerInstance(masterPath, master);
    master.parameter("level").set(1);
    graph.connect(graph.find(12).output("out"), master.input("audio"));
    graph.connect(master.output("out"), graph.output.input("in"));
    return graph;
  }
  function slotName(path) {
    return Object.keys(SLOT).find((name) => path.startsWith(`/test/fxslot/${name}/`));
  }
  function applySlot(graph, path, value) {
    const name = slotName(path);
    if (!name || !Number.isFinite(value)) {
      throw new GraphContractError("unknown-control", `Unknown FX slot control: ${path}`);
    }
    const ids = SLOT[name];
    if (path === selectPath(name)) {
      const selected = Math.max(0, Math.min(1, Math.floor(value + 0.5)));
      graph.setControl(path, selected);
      const widthPath = nodePath(name, "width");
      const gatePath = nodePath(name, "width_gate");
      if (selected === 1 && !graph.findInstance(widthPath)) {
        const width = graph.add(stereoWidener.type, {
          id: nextId(graph, ids.width)
        });
        const gate = graph.add(gain.type, {
          id: nextId(graph, ids.widthGate)
        });
        graph.registerInstance(widthPath, width);
        graph.registerInstance(gatePath, gate);
        width.parameter("width").set(graph.findControl(amountPath(name, "width")).value);
        width.parameter("monoLowCutoff").set(160);
        width.parameter("monoLow").set(1);
        gate.parameter("level").set(0);
        const source3 = name === "slotA" ? inputPath : nodePath("slotA", "mix");
        graph.connect(required(graph, source3).output("out"), width.input("audio"));
        graph.connect(width.output("out"), gate.input("audio"));
        graph.connect(gate.output("out"), required(graph, nodePath(name, "mix")).input("b"));
      }
      graph.setParameter(required(graph, nodePath(name, "gain_gate")), 0, selected === 0 ? 1 : 0);
      if (graph.findInstance(gatePath)) {
        graph.setParameter(required(graph, gatePath), 0, selected === 1 ? 1 : 0);
      }
      return;
    }
    for (const effect of ["gain", "width"]) {
      if (path !== amountPath(name, effect)) continue;
      graph.setControl(path, value);
      const node = graph.findInstance(nodePath(name, effect));
      if (node) graph.setParameter(node, 0, value);
      return;
    }
    throw new GraphContractError("unknown-control", `Unknown FX slot control: ${path}`);
  }
  function reconcileSlots(graph, previous) {
    for (const name of Object.keys(SLOT)) {
      const visited = previous.instances?.some((entry) => entry.path === nodePath(name, "width"));
      const selection = graph.findControl(selectPath(name)).value;
      if (visited && !graph.findInstance(nodePath(name, "width")))
        applySlot(graph, selectPath(name), 1);
      for (const effect of ["gain", "width"])
        applySlot(graph, amountPath(name, effect), graph.findControl(amountPath(name, effect)).value);
      applySlot(graph, selectPath(name), selection);
    }
  }
  function createProject(host, graph = buildGraph()) {
    if (typeof host.replaceGraph !== "function") {
      throw new GraphContractError(
        "structural-unavailable",
        "FX swap requires prepared graph replacement"
      );
    }
    const session = createLiveGraphSession(
      validateProjectGraph(restoreLegacyInstancePaths(graph)),
      (route) => host.setRoute(route),
      (edit) => host.setParameter(edit),
      (graph2) => host.replaceGraph(graph2),
      null,
      typeof host.readPublishedParameters === "function" ? () => host.readPublishedParameters() : null
    );
    return Object.freeze({
      session,
      toProject: () => session.toProject(),
      adoptPublishedParameters: (edits) => session.adoptPublishedParameters(edits),
      synchronizeParameters: () => session.adoptPublishedParameters([]),
      async set(path, value) {
        if (path === "/test/fxslot/input_gain") return session.parameterPath(path, value);
        return session.transaction((graph2) => applySlot(graph2, path, value));
      }
    });
  }
  function restoreProject(host, saved) {
    return createProject(host, GraphWorkspace.fromProject(saved));
  }
  function creatorSource() {
    return `// Imports \u2014 public graph tools and the DSP definitions this sketch uses.
import { createGraphWorkspace, GraphContractError } from '@shamanicarts/manifold/graph';
import { gain as gainDefinition, stereoWidener as stereoWidenerDefinition, sum2 as sum2Definition } from '@shamanicarts/manifold/primitives';

export default function createProject() {
// Interface and reusable graph definition \u2014 stable paths retain saved controls.
const SLOT=${JSON.stringify(SLOT, null, 2)};
${[selectPath, amountPath, nodePath, required, nextId].map((fn, i) => `const ${["selectPath", "amountPath", "nodePath", "required", "nextId"][i]}=(${fn.toString()});`).join("\n")}
const inputPath=${JSON.stringify(inputPath)}, masterPath=${JSON.stringify(masterPath)};
${buildGraph.toString()}
${slotName.toString()}
${applySlot.toString()}
${reconcileSlots.toString()}
// Composition \u2014 prepare the authored input-to-output graph.
const graph=buildGraph();
// Presentation \u2014 retained and immediate views share these paths.
const view=[{id:'input',type:'parameter',path:'/test/fxslot/input_gain',label:'Input gain',group:'Routing'}];
for(const name of Object.keys(SLOT)){
  const group=name==='slotA'?'Slot A':'Slot B';
  view.push({id:name+'-select',type:'control',path:selectPath(name),label:'Effect',choices:['Gain','Width'],group});
  for(const effect of ['gain','width'])view.push({id:name+'-'+effect,type:'control',path:amountPath(name,effect),label:effect==='gain'?'Gain amount':'Width amount',group});
}
// Live behavior \u2014 submit edits through the acknowledged session.
function onControl(session,path,value){session.transaction(graph=>applySlot(graph,path,value));}
function paint(ui){for(const component of view)ui[component.type](component.path,component);}
// Host hooks \u2014 live controls call onControl; paint renders accepted state.
return {graph,view,paint,onControl,reconcile:reconcileSlots};
}`;
  }
  var source2 = source;
  return __toCommonJS(fx_slot_swap_exports);
})();
