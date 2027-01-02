// @ts-self-types="./catalog.generated.d.ts"
// Generated from manifold-core graph metadata. Run scripts/update-port-catalog.sh.
export const PORT_CATALOG = {
  "ad-envelope": {
    "args": {},
    "code": 113,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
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
      },
      {
        "name": "endOfAttack",
        "signal": "control"
      },
      {
        "name": "endOfCycle",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.005,
        "discrete": false,
        "id": 0,
        "max": 5.0,
        "min": 0.0001
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 1,
        "max": 10.0,
        "min": 0.001
      },
      {
        "default": 2.0,
        "discrete": false,
        "id": 2,
        "max": 4.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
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
      },
      {
        "name": "endOfAttack",
        "signal": "control"
      },
      {
        "name": "endOfCycle",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.05,
        "discrete": false,
        "id": 0,
        "max": 5.0,
        "min": 0.0001
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 1,
        "max": 5.0,
        "min": 0.001
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 3,
        "max": 10.0,
        "min": 0.001
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1000000.0,
        "min": 0.0
      }
    ]
  },
  "allpass": {
    "args": {
      "a": 10.0
    },
    "code": 94,
    "configuration": {
      "maxDelayMs": {
        "argument": "a",
        "default": 10.0,
        "max": 2000.0,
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
        "default": 2.0,
        "discrete": false,
        "id": 0,
        "max": 2000.0,
        "min": 0.0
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
  "analog-filter": {
    "args": {
      "a": 1.0
    },
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 126,
    "configuration": {
      "oversample": {
        "argument": "a",
        "default": 1.0,
        "max": 8.0,
        "min": 1.0
      }
    },
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "fm",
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 1200.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 2,
        "max": 1.05,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "attenuverter-bias": {
    "args": {
      "a": 1.0,
      "b": 0.0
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "audio-switch": {
    "args": {
      "a": 0.0
    },
    "code": 87,
    "configuration": {
      "select": {
        "argument": "a",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "audio-tap": {
    "args": {},
    "code": 131,
    "configuration": {},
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
  "automation-lane": {
    "args": {},
    "code": 145,
    "configuration": {},
    "inputs": [
      {
        "name": "phase",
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
        "name": "cv",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 4.0,
        "discrete": false,
        "id": 0,
        "max": 1024.0,
        "min": 0.5
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": -20000.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 20000.0,
        "min": -20000.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 3,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 4,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 6,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "biquad": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 169,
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.707,
        "discrete": false,
        "id": 2,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "bit-crusher": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true
    },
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
        "default": 8.0,
        "discrete": false,
        "id": 0,
        "max": 16.0,
        "min": 2.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 1,
        "max": 64.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "bowed-string": {
    "args": {},
    "capabilities": {
      "supportsPanic": true
    },
    "code": 151,
    "configuration": {},
    "inputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "exciter",
        "signal": "audio"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "pitchHz",
        "signal": "control"
      },
      {
        "name": "pressure",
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
        "default": 220.0,
        "discrete": false,
        "id": 0,
        "max": 4200.0,
        "min": 32.0
      },
      {
        "default": 3.2,
        "discrete": false,
        "id": 1,
        "max": 8.0,
        "min": 0.5
      },
      {
        "default": 0.55,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.14,
        "discrete": false,
        "id": 3,
        "max": 0.45,
        "min": 0.05
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.55,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 5.4,
        "discrete": false,
        "id": 6,
        "max": 10.0,
        "min": 0.5
      },
      {
        "default": 0.18,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 8,
        "max": 1.5,
        "min": 0.0
      }
    ]
  },
  "bus-mixer": {
    "args": {},
    "code": 142,
    "configuration": {},
    "inputs": [
      {
        "name": "ch1",
        "signal": "audio"
      },
      {
        "name": "ch2",
        "signal": "audio"
      },
      {
        "name": "ch3",
        "signal": "audio"
      },
      {
        "name": "ch4",
        "signal": "audio"
      },
      {
        "name": "ch5",
        "signal": "audio"
      },
      {
        "name": "ch6",
        "signal": "audio"
      },
      {
        "name": "ch7",
        "signal": "audio"
      },
      {
        "name": "ch8",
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
      }
    ],
    "outputs": [
      {
        "name": "audio",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 12,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 15,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 16,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 17,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 18,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 19,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 20,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 21,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 22,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 23,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 24,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 25,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 26,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 27,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 28,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 29,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 30,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 31,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 32,
        "max": 12.0,
        "min": -60.0
      }
    ]
  },
  "channel-strip": {
    "args": {},
    "code": 141,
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
      }
    ],
    "outputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "auxA",
        "signal": "audio"
      },
      {
        "name": "auxB",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 20.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 15.0,
        "min": -15.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 4,
        "max": 6000.0,
        "min": 200.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 15.0,
        "min": -15.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 15.0,
        "min": -15.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 12.0,
        "min": -60.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 10,
        "max": 1.5,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 1.5,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "chaos-osc": {
    "args": {},
    "code": 153,
    "configuration": {},
    "inputs": [
      {
        "name": "sync",
        "signal": "control"
      },
      {
        "name": "excite",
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
        "signal": "audio"
      },
      {
        "name": "cv",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 110.0,
        "discrete": false,
        "id": 1,
        "max": 4000.0,
        "min": 0.05
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 4,
        "max": 1.5,
        "min": 0.0
      }
    ]
  },
  "chord-engine": {
    "args": {},
    "code": 157,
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
      }
    ],
    "outputs": [
      {
        "name": "midi",
        "signal": "midi"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 2.0,
        "discrete": true,
        "id": 1,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 6.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.18,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 4095.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 250.0,
        "min": 0.0
      }
    ]
  },
  "chorus": {
    "args": {
      "a": 0.6,
      "b": 0.45
    },
    "capabilities": {
      "supportsStereoParams": true
    },
    "code": 35,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "modCv",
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
        "default": 0.6,
        "discrete": false,
        "id": 0,
        "max": 10.0,
        "min": 0.05
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 2,
        "max": 4.0,
        "min": 1.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.1,
        "discrete": false,
        "id": 4,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 8,
        "max": 8.0,
        "min": 0.0
      }
    ]
  },
  "clip-player": {
    "args": {},
    "capabilities": {
      "acceptsPcmAsset": true
    },
    "code": 143,
    "configuration": {},
    "inputs": [
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "phase",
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
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "phase",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 0.99,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.01
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 4.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 240.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 12.0,
        "min": -36.0
      },
      {
        "default": 6.0,
        "discrete": false,
        "id": 8,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": false,
        "id": 9,
        "max": 1024.0,
        "min": -1.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 10,
        "max": 1024.0,
        "min": 0.25
      }
    ]
  },
  "clock": {
    "args": {
      "a": 120.0,
      "b": 2.0
    },
    "code": 89,
    "configuration": {
      "division": {
        "argument": "b",
        "default": 2.0,
        "max": 9.0,
        "min": 0.0
      },
      "tempo": {
        "argument": "a",
        "default": 120.0,
        "max": 300.0,
        "min": 20.0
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
        "default": 120.0,
        "discrete": false,
        "id": 0,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 2.0,
        "discrete": true,
        "id": 1,
        "max": 9.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 3,
        "max": 0.95,
        "min": 0.05
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "comb": {
    "args": {
      "a": 50.0
    },
    "code": 93,
    "configuration": {
      "maxDelayMs": {
        "argument": "a",
        "default": 50.0,
        "max": 2000.0,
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
        "default": 2.0,
        "discrete": false,
        "id": 0,
        "max": 2000.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 4.0,
        "min": -4.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 4.0,
        "min": -4.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 0.999,
        "min": -0.999
      }
    ]
  },
  "compressor": {
    "args": {
      "a": 0.0
    },
    "code": 24,
    "configuration": {
      "lookaheadMs": {
        "argument": "a",
        "default": 0.0,
        "max": 10.0,
        "min": 0.0
      }
    },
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
      },
      {
        "name": "parameter:5",
        "parameter": 5,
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
        "default": -12.0,
        "discrete": false,
        "id": 0,
        "max": 0.0,
        "min": -60.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 1,
        "max": 100.0,
        "min": 1.0
      },
      {
        "default": 10.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.01
      },
      {
        "default": 100.0,
        "discrete": false,
        "id": 3,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 20.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 40.0,
        "min": 0.0
      },
      {
        "default": 20.0,
        "discrete": false,
        "id": 9,
        "max": 1000.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 20000.0,
        "discrete": false,
        "id": 12,
        "max": 20000.0,
        "min": 60.0
      }
    ]
  },
  "constant": {
    "args": {
      "a": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": -1.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 5.0,
        "discrete": false,
        "id": 1,
        "max": 500.0,
        "min": 0.0
      }
    ]
  },
  "control-value": {
    "args": {
      "a": 0.0
    },
    "code": 82,
    "configuration": {
      "value": {
        "argument": "a",
        "default": 0.0,
        "max": 1000000.0,
        "min": -1000000.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1000000.0,
        "min": -1000000.0
      }
    ]
  },
  "convolver": {
    "args": {},
    "capabilities": {
      "acceptsPcmAsset": true
    },
    "code": 148,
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
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 16000.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 800.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 12.0,
        "min": -24.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "crossfade-router": {
    "args": {},
    "code": 147,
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
        "name": "c",
        "signal": "audio"
      },
      {
        "name": "d",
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
        "name": "audio",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 12.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "crossfader": {
    "args": {
      "a": 0.0,
      "b": 1.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.05,
        "discrete": false,
        "id": 2,
        "max": 0.5,
        "min": 0.0
      }
    ]
  },
  "cv-convert": {
    "args": {
      "a": 0.0
    },
    "code": 88,
    "configuration": {
      "mode": {
        "argument": "a",
        "default": 0.0,
        "max": 9.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 9.0,
        "min": 0.0
      }
    ]
  },
  "cv-curve": {
    "args": {
      "a": 0.0,
      "b": 1.0
    },
    "code": 85,
    "configuration": {
      "amount": {
        "argument": "b",
        "default": 1.0,
        "max": 1.0,
        "min": 0.0
      },
      "shape": {
        "argument": "a",
        "default": 0.0,
        "max": 4.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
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
      "a": 0.0,
      "b": 0.0
    },
    "code": 84,
    "configuration": {
      "constant": {
        "argument": "b",
        "default": 0.0,
        "max": 1000000.0,
        "min": -1000000.0
      },
      "operation": {
        "argument": "a",
        "default": 0.0,
        "max": 7.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1000000.0,
        "min": -1000000.0
      }
    ]
  },
  "cv-mix": {
    "args": {
      "a": 1.0,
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
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "cv-quantizer": {
    "args": {},
    "code": 163,
    "configuration": {},
    "inputs": [
      {
        "name": "in",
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
      },
      {
        "name": "changed",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 2.0,
        "discrete": true,
        "id": 0,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 4095.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "cv-select": {
    "args": {
      "a": 0.0
    },
    "code": 86,
    "configuration": {
      "select": {
        "argument": "a",
        "default": 0.0,
        "max": 7.0,
        "min": 0.0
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
        "name": "in-5",
        "signal": "control"
      },
      {
        "name": "in-6",
        "signal": "control"
      },
      {
        "name": "in-7",
        "signal": "control"
      },
      {
        "name": "in-8",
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      }
    ]
  },
  "dc-blocker": {
    "args": {
      "a": 20.0
    },
    "code": 110,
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
        "default": 20.0,
        "discrete": false,
        "id": 0,
        "max": 100.0,
        "min": 5.0
      }
    ]
  },
  "ddsp-voice": {
    "args": {},
    "code": 199,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "pitch",
        "signal": "control"
      },
      {
        "name": "loudness",
        "signal": "control"
      },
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
      }
    ],
    "outputs": [
      {
        "name": "partials",
        "signal": "partials"
      },
      {
        "name": "noise",
        "signal": "audio"
      },
      {
        "name": "f0Out",
        "signal": "control"
      },
      {
        "name": "loudnessOut",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 7.0,
        "min": 0.0
      }
    ]
  },
  "delay": {
    "args": {
      "a": 200.0
    },
    "code": 112,
    "configuration": {
      "maxDelayMs": {
        "argument": "a",
        "default": 200.0,
        "max": 2000.0,
        "min": 1.0
      }
    },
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
        "default": 15.0,
        "discrete": false,
        "id": 0,
        "max": 2000.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 0.98,
        "min": -0.98
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 50.0,
        "min": 0.0
      }
    ]
  },
  "delay-tap": {
    "args": {
      "a": 2000.0
    },
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 177,
    "configuration": {
      "maxDelayMs": {
        "argument": "a",
        "default": 2000.0,
        "max": 8000.0,
        "min": 10.0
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
        "default": 20.0,
        "discrete": false,
        "id": 0,
        "max": 4000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 2,
        "max": 200.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "diffuser": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 123,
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.5,
        "min": 0.1
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 2,
        "max": 8.0,
        "min": 2.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 3,
        "max": 5.0,
        "min": 0.05
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.15,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "distortion": {
    "args": {
      "a": 2.0,
      "b": 0.7
    },
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 17,
    "configuration": {
      "oversample": {
        "argument": "a",
        "default": 2.0,
        "max": 8.0,
        "min": 1.0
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
        "default": 4.0,
        "discrete": false,
        "id": 0,
        "max": 30.0,
        "min": 1.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "early-reflections": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 124,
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
        "default": 3.0,
        "discrete": true,
        "id": 0,
        "max": 6.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.5,
        "min": 0.25
      },
      {
        "default": 10.0,
        "discrete": false,
        "id": 2,
        "max": 250.0,
        "min": 0.0
      },
      {
        "default": 6500.0,
        "discrete": false,
        "id": 3,
        "max": 18000.0,
        "min": 800.0
      },
      {
        "default": 90.0,
        "discrete": false,
        "id": 4,
        "max": 1000.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": -1.0
      }
    ]
  },
  "edge-detector": {
    "args": {
      "a": 0.5,
      "b": 0.0
    },
    "code": 91,
    "configuration": {
      "holdMs": {
        "argument": "b",
        "default": 0.0,
        "max": 1000.0,
        "min": 0.0
      },
      "threshold": {
        "argument": "a",
        "default": 0.5,
        "max": 1.0,
        "min": -1.0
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
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1000.0,
        "min": 0.0
      }
    ]
  },
  "envelope-control": {
    "args": {
      "a": 10.0,
      "b": 120.0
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
        "default": 10.0,
        "discrete": false,
        "id": 0,
        "max": 500.0,
        "min": 0.01
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 5000.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 16.0,
        "min": 0.01
      },
      {
        "default": 80.0,
        "discrete": false,
        "id": 3,
        "max": 4000.0,
        "min": 5.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "envelope-follower": {
    "args": {
      "a": 10.0,
      "b": 120.0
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
        "default": 10.0,
        "discrete": false,
        "id": 0,
        "max": 500.0,
        "min": 0.01
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 5000.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 16.0,
        "min": 0.01
      },
      {
        "default": 80.0,
        "discrete": false,
        "id": 3,
        "max": 4000.0,
        "min": 5.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "eq8": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 1,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 60.0,
        "discrete": false,
        "id": 2,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 7,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 250.0,
        "discrete": false,
        "id": 12,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 14,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 15,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 16,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 500.0,
        "discrete": false,
        "id": 17,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 18,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 19,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 20,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 21,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 22,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 23,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 24,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 25,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 26,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 2500.0,
        "discrete": false,
        "id": 27,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 28,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 29,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 30,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 31,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 6000.0,
        "discrete": false,
        "id": 32,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 33,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 34,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 35,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 2.0,
        "discrete": true,
        "id": 36,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 12000.0,
        "discrete": false,
        "id": 37,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 38,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 39,
        "max": 24.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 40,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 41,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 42,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 43,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 44,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 45,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 46,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 47,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 48,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 49,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 50,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 51,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 52,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 53,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 54,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 55,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 56,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 57,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "euclidean-seq": {
    "args": {},
    "code": 154,
    "configuration": {},
    "inputs": [
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "reset",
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
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "velocity",
        "signal": "control"
      },
      {
        "name": "phase",
        "signal": "control"
      },
      {
        "name": "step",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 16.0,
        "discrete": true,
        "id": 1,
        "max": 32.0,
        "min": 1.0
      },
      {
        "default": 5.0,
        "discrete": true,
        "id": 2,
        "max": 32.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 31.0,
        "min": 0.0
      },
      {
        "default": 60.0,
        "discrete": true,
        "id": 4,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 100.0,
        "discrete": true,
        "id": 5,
        "max": 127.0,
        "min": 1.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 7,
        "max": 0.95,
        "min": 0.05
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 10,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 11,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 65535.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 13,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "event-counter": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 175,
    "configuration": {},
    "inputs": [
      {
        "name": "clock",
        "signal": "control"
      },
      {
        "name": "reset",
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
        "name": "index",
        "signal": "control"
      },
      {
        "name": "wrap",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 4.0,
        "discrete": true,
        "id": 0,
        "max": 65536.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 1,
        "max": 65536.0,
        "min": 1.0
      }
    ]
  },
  "extended-oscillator": {
    "args": {
      "a": 220.0,
      "b": 0.0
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
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 16000.0,
        "min": 20.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 4,
        "max": 0.99,
        "min": 0.01
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 20.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 10,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 12,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 14,
        "max": 32.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 15,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 16,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "fdn-tank": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 125,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "insert",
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
      }
    ],
    "outputs": [
      {
        "name": "out",
        "signal": "audio"
      },
      {
        "name": "send",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 2.8,
        "discrete": false,
        "id": 1,
        "max": 60.0,
        "min": 0.15
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 3.0,
        "min": 0.25
      },
      {
        "default": 5500.0,
        "discrete": false,
        "id": 3,
        "max": 18000.0,
        "min": 500.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.1
      },
      {
        "default": 200.0,
        "discrete": false,
        "id": 5,
        "max": 600.0,
        "min": 60.0
      },
      {
        "default": 1.15,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.5
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 7,
        "max": 4.0,
        "min": 0.05
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 250.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 12,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 15,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 16,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 17,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "feedback-return": {
    "args": {
      "a": 0.0,
      "b": 2000.0
    },
    "code": 121,
    "configuration": {
      "busId": {
        "argument": "a",
        "default": 0.0,
        "max": 63.0,
        "min": 0.0
      },
      "maxDelayMs": {
        "argument": "b",
        "default": 2000.0,
        "max": 5000.0,
        "min": 10.0
      }
    },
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
        "default": 250.0,
        "discrete": false,
        "id": 0,
        "max": 5000.0,
        "min": 0.75
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 5000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "feedback-send": {
    "args": {
      "a": 0.0,
      "b": 2000.0
    },
    "code": 120,
    "configuration": {
      "busId": {
        "argument": "a",
        "default": 0.0,
        "max": 63.0,
        "min": 0.0
      },
      "maxDelayMs": {
        "argument": "b",
        "default": 2000.0,
        "max": 5000.0,
        "min": 10.0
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
        "default": 0.5,
        "discrete": false,
        "id": 0,
        "max": 1.25,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "feedback-zone": {
    "args": {
      "a": 2048.0
    },
    "code": 119,
    "configuration": {
      "maxDelaySamples": {
        "argument": "a",
        "default": 2048.0,
        "max": 4096.0,
        "min": 1.0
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 4096.0,
        "min": 1.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 0.9995,
        "min": -0.9995
      },
      {
        "default": 24000.0,
        "discrete": false,
        "id": 2,
        "max": 24000.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "fft-spectrum": {
    "args": {
      "a": 0.45,
      "b": -72.0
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
        "min": 0.0
      },
      {
        "default": -72.0,
        "discrete": false,
        "id": 1,
        "max": -24.0,
        "min": -96.0
      }
    ]
  },
  "fixed-gain": {
    "args": {
      "a": 4.0
    },
    "code": 67,
    "configuration": {
      "gain": {
        "argument": "a",
        "default": 4.0,
        "max": 4.0,
        "min": -4.0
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
  "fm-operator": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 130,
    "configuration": {},
    "inputs": [
      {
        "name": "pm",
        "signal": "audio"
      },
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 15.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 16.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 50.0,
        "min": -50.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 440.0,
        "discrete": false,
        "id": 5,
        "max": 16000.0,
        "min": 1.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 12.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "foa-binaural": {
    "args": {},
    "code": 136,
    "configuration": {},
    "inputs": [
      {
        "name": "foa",
        "signal": "ambisonics"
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
        "name": "audio",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.5,
        "min": 0.5
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "foa-decoder": {
    "args": {},
    "code": 137,
    "configuration": {},
    "inputs": [
      {
        "name": "foa",
        "signal": "ambisonics"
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
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "rear",
        "signal": "audio"
      },
      {
        "name": "centerLfe",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.75,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 12.0,
        "min": -24.0
      }
    ]
  },
  "foa-encoder": {
    "args": {},
    "code": 134,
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
        "name": "foa",
        "signal": "ambisonics"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 180.0,
        "min": -180.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 90.0,
        "min": -90.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 180.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "foa-mixer": {
    "args": {},
    "code": 138,
    "configuration": {},
    "inputs": [
      {
        "name": "a",
        "signal": "ambisonics"
      },
      {
        "name": "b",
        "signal": "ambisonics"
      },
      {
        "name": "c",
        "signal": "ambisonics"
      },
      {
        "name": "d",
        "signal": "ambisonics"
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
        "name": "foa",
        "signal": "ambisonics"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "foa-reverb": {
    "args": {},
    "code": 139,
    "configuration": {},
    "inputs": [
      {
        "name": "foa",
        "signal": "ambisonics"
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
        "name": "foa",
        "signal": "ambisonics"
      }
    ],
    "parameters": [
      {
        "default": 2.8,
        "discrete": false,
        "id": 0,
        "max": 20.0,
        "min": 0.2
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 3.0,
        "min": 0.3
      },
      {
        "default": 6500.0,
        "discrete": false,
        "id": 2,
        "max": 18000.0,
        "min": 600.0
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 180.0,
        "min": -180.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "foa-rotator": {
    "args": {},
    "code": 135,
    "configuration": {},
    "inputs": [
      {
        "name": "foa",
        "signal": "ambisonics"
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
        "name": "foa",
        "signal": "ambisonics"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 180.0,
        "min": -180.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 90.0,
        "min": -90.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 180.0,
        "min": -180.0
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 3,
        "max": 100.0,
        "min": 0.0
      }
    ]
  },
  "formant-filter": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true
    },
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 6.0,
        "discrete": false,
        "id": 2,
        "max": 20.0,
        "min": 1.0
      },
      {
        "default": 1.2,
        "discrete": false,
        "id": 3,
        "max": 8.0,
        "min": 0.5
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 300.0,
        "min": 0.0
      }
    ]
  },
  "forward-commit-scheduler": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
        "default": 120.0,
        "discrete": false,
        "id": 0,
        "max": 300.0,
        "min": 20.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 5000.0,
        "min": -5000.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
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
        "max": 8.0,
        "min": 0.0
      }
    ]
  },
  "gain-computer": {
    "args": {},
    "code": 170,
    "configuration": {},
    "inputs": [
      {
        "name": "level",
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
        "name": "gain",
        "signal": "control"
      },
      {
        "name": "gainDb",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": -18.0,
        "discrete": false,
        "id": 1,
        "max": 0.0,
        "min": -80.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 2,
        "max": 40.0,
        "min": 1.0
      },
      {
        "default": 6.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 18.0,
        "min": 0.0
      },
      {
        "default": 40.0,
        "discrete": false,
        "id": 5,
        "max": 80.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": -115.0,
        "discrete": false,
        "id": 7,
        "max": 0.0,
        "min": -120.0
      }
    ]
  },
  "granulator": {
    "args": {
      "a": 0.0,
      "b": 0.0
    },
    "capabilities": {
      "acceptsPcmAsset": true,
      "supportsAtomicParameterCommit": true,
      "transfersState": true
    },
    "code": 51,
    "configuration": {
      "immediateFirstGrain": {
        "argument": "b",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
      },
      "resetSeed": {
        "argument": "a",
        "default": 0.0,
        "max": 16777215.0,
        "min": 0.0
      }
    },
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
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
      }
    ],
    "outputs": [
      {
        "name": "out",
        "signal": "audio"
      },
      {
        "name": "cloudActivity",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 80.0,
        "discrete": false,
        "id": 0,
        "max": 500.0,
        "min": 1.0
      },
      {
        "default": 20.0,
        "discrete": false,
        "id": 1,
        "max": 100.0,
        "min": 1.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 3.0,
        "min": 0.0
      }
    ]
  },
  "hammer-bank": {
    "args": {},
    "capabilities": {
      "supportsNoteOccurrenceId": true,
      "supportsPanic": true,
      "transfersLiveState": true
    },
    "code": 191,
    "configuration": {},
    "inputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "exciter",
        "signal": "audio"
      },
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "pitchNote",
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
      }
    ],
    "parameters": [
      {
        "default": 3.4,
        "discrete": false,
        "id": 0,
        "max": 12.0,
        "min": 0.3
      },
      {
        "default": 0.14,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.015
      },
      {
        "default": 0.28,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.54,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.18,
        "discrete": false,
        "id": 4,
        "max": 0.45,
        "min": 0.04
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "harmonic-fm-shifter": {
    "args": {},
    "code": 166,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "detectedHz",
        "signal": "control"
      },
      {
        "name": "harmonicsCv",
        "signal": "control"
      },
      {
        "name": "ratioCv",
        "signal": "control"
      },
      {
        "name": "fmCv",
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
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 4.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "hilbert-transform": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 171,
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
        "name": "inPhase",
        "signal": "audio"
      },
      {
        "name": "quadrature",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 180.0,
        "min": -180.0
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
        "default": 60.0,
        "discrete": false,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "lfo": {
    "args": {
      "a": 2.0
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
        "signal": "control"
      },
      {
        "name": "inv",
        "signal": "control"
      },
      {
        "name": "uni",
        "signal": "control"
      },
      {
        "name": "phase",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 2.0,
        "discrete": false,
        "id": 1,
        "max": 20.0,
        "min": 0.05
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 3,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 4,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "limiter": {
    "args": {
      "a": 2.0,
      "b": 1.0
    },
    "code": 25,
    "configuration": {
      "lookaheadMs": {
        "argument": "a",
        "default": 2.0,
        "max": 10.0,
        "min": 0.0
      },
      "truePeak": {
        "argument": "b",
        "default": 1.0,
        "max": 1.0,
        "min": 0.0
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
        "default": -1.0,
        "discrete": false,
        "id": 0,
        "max": 0.0,
        "min": -24.0
      },
      {
        "default": 60.0,
        "discrete": false,
        "id": 1,
        "max": 500.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 18.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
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
        "max": 1.0,
        "min": 0.0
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
        "default": 4.0,
        "discrete": false,
        "id": 0,
        "max": 64.0,
        "min": 0.25
      }
    ]
  },
  "loop-capture": {
    "args": {
      "a": 2.0,
      "b": 1.0
    },
    "capabilities": {
      "acceptsPcmAsset": true,
      "captureRing": true,
      "transfersState": true
    },
    "code": 20,
    "configuration": {
      "capacitySeconds": {
        "argument": "a",
        "default": 2.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "loop-layer": {
    "args": {
      "a": 30.0
    },
    "capabilities": {
      "acceptsPcmAsset": true,
      "loopLayer": true,
      "transfersState": true
    },
    "code": 74,
    "configuration": {
      "capacitySeconds": {
        "argument": "a",
        "default": 30.0,
        "min": 0.0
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
        "default": 120.0,
        "discrete": false,
        "id": 0,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 16.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "loudness-meter": {
    "args": {},
    "code": 146,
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
        "name": "audio",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": -14.0,
        "discrete": false,
        "id": 1,
        "max": -6.0,
        "min": -24.0
      }
    ]
  },
  "main-voice-bank": {
    "args": {
      "a": 9.0
    },
    "capabilities": {
      "acceptsPcmAsset": true,
      "partialTargetSlots": 2,
      "supportsPanic": true,
      "transfersState": true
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 60.0,
        "discrete": false,
        "id": 2,
        "max": 84.0,
        "min": 36.0
      },
      {
        "default": 2.0,
        "discrete": true,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.005,
        "discrete": false,
        "id": 11,
        "max": 0.5,
        "min": 0.001
      },
      {
        "default": 0.08,
        "discrete": false,
        "id": 12,
        "max": 1.0,
        "min": 0.001
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.16,
        "discrete": false,
        "id": 14,
        "max": 2.0,
        "min": 0.001
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 15,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 16,
        "max": 4.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 17,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 18,
        "max": 0.6,
        "min": 0.05
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 19,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "markov-melody": {
    "args": {},
    "code": 158,
    "configuration": {},
    "inputs": [
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "reset",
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
      }
    ],
    "outputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "pitchCv",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "phase",
        "signal": "control"
      },
      {
        "name": "step",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 2,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 3,
        "max": 6.0,
        "min": 2.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.15,
        "discrete": false,
        "id": 6,
        "max": 0.7,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": true,
        "id": 7,
        "max": 32.0,
        "min": 4.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 8,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 118.0,
        "discrete": false,
        "id": 9,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 4095.0,
        "min": 0.0
      }
    ]
  },
  "membrane-drum": {
    "args": {},
    "code": 152,
    "configuration": {},
    "inputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "exciter",
        "signal": "audio"
      },
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "pitchHz",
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
      }
    ],
    "parameters": [
      {
        "default": 110.0,
        "discrete": false,
        "id": 0,
        "max": 800.0,
        "min": 30.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 1,
        "max": 4.0,
        "min": 0.04
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 2,
        "max": 24.0,
        "min": 0.0
      },
      {
        "default": 45.0,
        "discrete": false,
        "id": 3,
        "max": 300.0,
        "min": 5.0
      },
      {
        "default": 0.3,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 8,
        "max": 1.5,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.24,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "micro-looper": {
    "args": {
      "a": 0.6,
      "b": 0.0
    },
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 178,
    "configuration": {
      "keepHistoryWarm": {
        "argument": "b",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
      },
      "maxLoopSeconds": {
        "argument": "a",
        "default": 0.6,
        "max": 4.0,
        "min": 0.6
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
        "default": 40.0,
        "discrete": false,
        "id": 0,
        "max": 4000.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 4.0,
        "min": -2.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 3,
        "max": 0.5,
        "min": 0.02
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 6,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 7,
        "max": 300.0,
        "min": 20.0
      }
    ]
  },
  "microtonal-mapper": {
    "args": {},
    "code": 159,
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
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "freqHz",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 69.0,
        "discrete": true,
        "id": 1,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 440.0,
        "discrete": false,
        "id": 2,
        "max": 466.0,
        "min": 392.0
      },
      {
        "default": 48.0,
        "discrete": false,
        "id": 3,
        "max": 48.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "mid-side": {
    "args": {
      "a": 0.0,
      "b": 1.0
    },
    "code": 83,
    "configuration": {
      "mode": {
        "argument": "a",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
      },
      "width": {
        "argument": "b",
        "default": 1.0,
        "max": 2.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "midi-arpeggiator": {
    "args": {
      "a": 8.0,
      "b": 0.0
    },
    "code": 59,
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
        "name": "select",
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
      }
    ],
    "outputs": [
      {
        "name": "out",
        "signal": "midi"
      },
      {
        "name": "phase",
        "signal": "control"
      },
      {
        "name": "step",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 8.0,
        "discrete": false,
        "id": 0,
        "max": 20.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 4.0,
        "min": 1.0
      },
      {
        "default": 0.6,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.05
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 6,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 7,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 2.0,
        "min": 0.0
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
        "default": 16.0,
        "discrete": true,
        "id": 0,
        "max": 16.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": false,
        "id": 1,
        "max": 500.0,
        "min": 0.0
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
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 16.0,
        "discrete": true,
        "id": 1,
        "max": 16.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.0
      }
    ]
  },
  "midi-channel-split": {
    "args": {
      "a": 0.0
    },
    "code": 117,
    "configuration": {
      "channel": {
        "argument": "a",
        "default": 0.0,
        "max": 15.0,
        "min": 0.0
      }
    },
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
        "name": "match",
        "signal": "midi"
      },
      {
        "name": "other",
        "signal": "midi"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 15.0,
        "min": 0.0
      }
    ]
  },
  "midi-clip": {
    "args": {
      "a": 2.0
    },
    "code": 144,
    "configuration": {
      "slots": {
        "argument": "a",
        "default": 2.0,
        "max": 16.0,
        "min": 2.0
      }
    },
    "inputs": [
      {
        "name": "phase",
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
      }
    ],
    "outputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "phase",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 1,
        "max": 1024.0,
        "min": 0.5
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 2,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 15.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 1.0,
        "min": 0.0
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
  "midi-merge": {
    "args": {},
    "code": 116,
    "configuration": {},
    "inputs": [
      {
        "name": "in-1",
        "signal": "midi"
      },
      {
        "name": "in-2",
        "signal": "midi"
      },
      {
        "name": "in-3",
        "signal": "midi"
      },
      {
        "name": "in-4",
        "signal": "midi"
      }
    ],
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
      "a": 36.0,
      "b": 96.0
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
        "default": 36.0,
        "discrete": true,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 96.0,
        "discrete": true,
        "id": 1,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "midi-note-split": {
    "args": {
      "a": 60.0
    },
    "code": 118,
    "configuration": {
      "splitNote": {
        "argument": "a",
        "default": 60.0,
        "max": 127.0,
        "min": 0.0
      }
    },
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
        "name": "low",
        "signal": "midi"
      },
      {
        "name": "high",
        "signal": "midi"
      }
    ],
    "parameters": [
      {
        "default": 60.0,
        "discrete": true,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      }
    ]
  },
  "midi-output": {
    "args": {},
    "code": 115,
    "configuration": {},
    "inputs": [
      {
        "name": "midi",
        "signal": "midi"
      }
    ],
    "outputs": [],
    "parameters": []
  },
  "midi-scale-quantizer": {
    "args": {
      "a": 0.0,
      "b": 1.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 1,
        "max": 6.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 3.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 4095.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "midi-switch": {
    "args": {
      "a": 0.0
    },
    "code": 109,
    "configuration": {
      "select": {
        "argument": "a",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
      }
    },
    "inputs": [
      {
        "name": "in-1",
        "signal": "midi"
      },
      {
        "name": "in-2",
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "midi-transpose": {
    "args": {
      "a": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      }
    ]
  },
  "midi-velocity-mapper": {
    "args": {
      "a": 1.0,
      "b": 0.0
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": -1.0
      }
    ]
  },
  "mixer": {
    "args": {
      "a": 32.0,
      "b": 1.0
    },
    "code": 9,
    "configuration": {
      "inputs": {
        "argument": "a",
        "default": 32.0,
        "min": 1.0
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 11,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 12,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 13,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 14,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 15,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 16,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 17,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 18,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 19,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 20,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 21,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 22,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 23,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 24,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 25,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 26,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 27,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 28,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 29,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 30,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 31,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 32,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 33,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 34,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 35,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 36,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 37,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 38,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 39,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 40,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 41,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 42,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 43,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 44,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 45,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 46,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 47,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 48,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 49,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 50,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 51,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 52,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 53,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 54,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 55,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 56,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 57,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 58,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 59,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 60,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 61,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 62,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 63,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 64,
        "max": 1.0,
        "min": -1.0
      }
    ]
  },
  "mod-delay": {
    "args": {
      "a": 5000.0
    },
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 122,
    "configuration": {
      "maxDelayMs": {
        "argument": "a",
        "default": 5000.0,
        "max": 5000.0,
        "min": 10.0
      }
    },
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "insert",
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
      },
      {
        "name": "send",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 250.0,
        "discrete": false,
        "id": 0,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 375.0,
        "discrete": false,
        "id": 1,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 2,
        "max": 1.15,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.6,
        "discrete": false,
        "id": 5,
        "max": 8.0,
        "min": 0.05
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 6,
        "max": 12.0,
        "min": 0.0
      },
      {
        "default": 80.0,
        "discrete": false,
        "id": 7,
        "max": 2000.0,
        "min": 20.0
      },
      {
        "default": 8000.0,
        "discrete": false,
        "id": 8,
        "max": 20000.0,
        "min": 800.0
      },
      {
        "default": 0.15,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": true,
        "id": 11,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 6.0,
        "discrete": true,
        "id": 12,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 15,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 16,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "mod-matrix": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 168,
    "configuration": {},
    "inputs": [
      {
        "name": "src-1",
        "signal": "control"
      },
      {
        "name": "src-2",
        "signal": "control"
      },
      {
        "name": "src-3",
        "signal": "control"
      },
      {
        "name": "src-4",
        "signal": "control"
      },
      {
        "name": "src-5",
        "signal": "control"
      },
      {
        "name": "src-6",
        "signal": "control"
      },
      {
        "name": "src-7",
        "signal": "control"
      },
      {
        "name": "src-8",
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
        "name": "out-1",
        "signal": "control"
      },
      {
        "name": "out-2",
        "signal": "control"
      },
      {
        "name": "out-3",
        "signal": "control"
      },
      {
        "name": "out-4",
        "signal": "control"
      },
      {
        "name": "out-5",
        "signal": "control"
      },
      {
        "name": "out-6",
        "signal": "control"
      },
      {
        "name": "out-7",
        "signal": "control"
      },
      {
        "name": "out-8",
        "signal": "control"
      },
      {
        "name": "out-9",
        "signal": "control"
      },
      {
        "name": "out-10",
        "signal": "control"
      },
      {
        "name": "out-11",
        "signal": "control"
      },
      {
        "name": "out-12",
        "signal": "control"
      },
      {
        "name": "out-13",
        "signal": "control"
      },
      {
        "name": "out-14",
        "signal": "control"
      },
      {
        "name": "out-15",
        "signal": "control"
      },
      {
        "name": "out-16",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 3.0,
        "discrete": false,
        "id": 0,
        "max": 50.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 10,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 12,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 14,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 15,
        "max": 1000000.0,
        "min": -1000000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 16,
        "max": 1000000.0,
        "min": -1000000.0
      }
    ]
  },
  "modal-bank": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 128,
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 6.0,
        "min": 0.0
      },
      {
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 4000.0,
        "min": 25.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 2.0,
        "discrete": false,
        "id": 4,
        "max": 15.0,
        "min": 0.05
      },
      {
        "default": 0.22,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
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
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": -2.0
      }
    ]
  },
  "modulated-svf": {
    "args": {
      "a": 2000.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 3200.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.75,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.1
      },
      {
        "default": 2000.0,
        "discrete": false,
        "id": 3,
        "max": 20000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 10.0,
        "min": 0.0
      }
    ]
  },
  "mseg": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 133,
    "configuration": {},
    "inputs": [
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "phase",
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
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 20.0,
        "min": 0.05
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 3,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 4,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.5,
        "discrete": false,
        "id": 7,
        "max": 50.0,
        "min": 0.0
      }
    ]
  },
  "multiband-dynamics": {
    "args": {},
    "capabilities": {
      "supportsAtomicParameterCommit": true
    },
    "code": 149,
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
        "default": 160.0,
        "discrete": false,
        "id": 0,
        "max": 600.0,
        "min": 60.0
      },
      {
        "default": 2500.0,
        "discrete": false,
        "id": 1,
        "max": 9000.0,
        "min": 900.0
      },
      {
        "default": -18.0,
        "discrete": false,
        "id": 2,
        "max": 0.0,
        "min": -48.0
      },
      {
        "default": 4.0,
        "discrete": false,
        "id": 3,
        "max": 20.0,
        "min": 1.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 5,
        "max": 100.0,
        "min": 0.5
      },
      {
        "default": 90.0,
        "discrete": false,
        "id": 6,
        "max": 800.0,
        "min": 10.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 18.0,
        "min": -18.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 18.0,
        "min": -18.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 18.0,
        "min": -18.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "multiband-split": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 161,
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
        "name": "low",
        "signal": "audio"
      },
      {
        "name": "mid",
        "signal": "audio"
      },
      {
        "name": "high",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 220.0,
        "discrete": false,
        "id": 0,
        "max": 1200.0,
        "min": 40.0
      },
      {
        "default": 2800.0,
        "discrete": false,
        "id": 1,
        "max": 12000.0,
        "min": 800.0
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
        "default": 4.0,
        "discrete": true,
        "id": 0,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.3,
        "discrete": false,
        "id": 1,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 3,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": -0.5,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 240.0,
        "discrete": false,
        "id": 6,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 360.0,
        "discrete": false,
        "id": 9,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.16666667,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": -0.5,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 480.0,
        "discrete": false,
        "id": 12,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.125,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 600.0,
        "discrete": false,
        "id": 15,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.1,
        "discrete": false,
        "id": 16,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": -0.5,
        "discrete": false,
        "id": 17,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 720.0,
        "discrete": false,
        "id": 18,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.083333336,
        "discrete": false,
        "id": 19,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 20,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 840.0,
        "discrete": false,
        "id": 21,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.071428575,
        "discrete": false,
        "id": 22,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": -0.5,
        "discrete": false,
        "id": 23,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 960.0,
        "discrete": false,
        "id": 24,
        "max": 3000.0,
        "min": 1.0
      },
      {
        "default": 0.0625,
        "discrete": false,
        "id": 25,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 26,
        "max": 1.0,
        "min": -1.0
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
        "default": 31.0,
        "discrete": true,
        "id": 0,
        "max": 127.0,
        "min": 1.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 300.0,
        "min": 20.0
      }
    ]
  },
  "neural-amp": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true,
      "transfersState": true
    },
    "code": 197,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "cond1",
        "signal": "control"
      },
      {
        "name": "cond2",
        "signal": "control"
      },
      {
        "name": "cond3",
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "neural-classifier": {
    "args": {},
    "code": 200,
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
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "morphX",
        "signal": "control"
      },
      {
        "name": "morphY",
        "signal": "control"
      },
      {
        "name": "onsetGate",
        "signal": "control"
      },
      {
        "name": "classId",
        "signal": "control"
      },
      {
        "name": "confidence",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 9.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": 2.0
      },
      {
        "default": 3.0,
        "discrete": false,
        "id": 1,
        "max": 12.0,
        "min": 0.5
      },
      {
        "default": -50.0,
        "discrete": false,
        "id": 2,
        "max": -15.0,
        "min": -80.0
      },
      {
        "default": 45.0,
        "discrete": false,
        "id": 3,
        "max": 150.0,
        "min": 15.0
      },
      {
        "default": 0.6,
        "discrete": false,
        "id": 4,
        "max": 0.95,
        "min": 0.3
      },
      {
        "default": 1.2,
        "discrete": false,
        "id": 5,
        "max": 10.0,
        "min": 0.2
      },
      {
        "default": 0.08,
        "discrete": false,
        "id": 6,
        "max": 0.5,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "neural-mlp": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true,
      "transfersState": true
    },
    "code": 198,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "x0",
        "signal": "control"
      },
      {
        "name": "x1",
        "signal": "control"
      },
      {
        "name": "x2",
        "signal": "control"
      },
      {
        "name": "x3",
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
        "signal": "audio"
      },
      {
        "name": "y0",
        "signal": "control"
      },
      {
        "name": "y1",
        "signal": "control"
      },
      {
        "name": "y2",
        "signal": "control"
      },
      {
        "name": "y3",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 12.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": false,
        "id": 3,
        "max": 200.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 5.0,
        "min": 0.0
      }
    ]
  },
  "neural-sampler": {
    "args": {},
    "capabilities": {
      "supportsNoteOccurrenceId": true,
      "supportsPanic": true,
      "transfersLiveState": true,
      "transfersState": true
    },
    "code": 201,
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.08,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "noise-gate": {
    "args": {},
    "code": 114,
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
        "default": -40.0,
        "discrete": false,
        "id": 0,
        "max": 0.0,
        "min": -80.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 100.0,
        "min": 0.1
      },
      {
        "default": 30.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 3,
        "max": 2000.0,
        "min": 5.0
      },
      {
        "default": -60.0,
        "discrete": false,
        "id": 4,
        "max": 0.0,
        "min": -80.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "oscillator": {
    "args": {
      "a": 220.0,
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 16000.0,
        "min": 20.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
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
  "panner": {
    "args": {
      "a": 0.0,
      "b": 0.0
    },
    "code": 111,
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      }
    ]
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
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "partial-set": {
    "args": {},
    "capabilities": {
      "partialTargetSlots": 1
    },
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "phase-vocoder": {
    "args": {},
    "capabilities": {
      "transfersState": true
    },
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 4.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 11.0,
        "discrete": true,
        "id": 4,
        "max": 12.0,
        "min": 9.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "phaser": {
    "args": {
      "a": 0.4,
      "b": 0.7
    },
    "capabilities": {
      "supportsStereoParams": true
    },
    "code": 34,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "modCv",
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
      }
    ],
    "parameters": [
      {
        "default": 0.4,
        "discrete": false,
        "id": 0,
        "max": 10.0,
        "min": 0.1
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 6.0,
        "discrete": true,
        "id": 2,
        "max": 12.0,
        "min": 6.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 3,
        "max": 0.95,
        "min": -0.95
      },
      {
        "default": 90.0,
        "discrete": false,
        "id": 4,
        "max": 180.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4.0,
        "discrete": true,
        "id": 6,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 7,
        "max": 300.0,
        "min": 20.0
      }
    ]
  },
  "phrase-gain": {
    "args": {
      "a": 1.0,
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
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
  "pitch-detector": {
    "args": {},
    "code": 164,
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
        "name": "freqHz",
        "signal": "control"
      },
      {
        "name": "midiNote",
        "signal": "control"
      },
      {
        "name": "confidence",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 65.0,
        "discrete": false,
        "id": 0,
        "max": 300.0,
        "min": 40.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 1,
        "max": 2000.0,
        "min": 200.0
      },
      {
        "default": 0.18,
        "discrete": false,
        "id": 2,
        "max": 0.5,
        "min": 0.05
      },
      {
        "default": 12.0,
        "discrete": false,
        "id": 3,
        "max": 500.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": -1.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 80.0,
        "discrete": false,
        "id": 1,
        "max": 200.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "pitch-sync-mangler": {
    "args": {},
    "code": 165,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "detectedHz",
        "signal": "control"
      },
      {
        "name": "pitchCv",
        "signal": "control"
      },
      {
        "name": "formantCv",
        "signal": "control"
      },
      {
        "name": "targetMidiCv",
        "signal": "control"
      },
      {
        "name": "midiLockCv",
        "signal": "control"
      },
      {
        "name": "altCv",
        "signal": "control"
      },
      {
        "name": "smearCv",
        "signal": "control"
      },
      {
        "name": "altRateCv",
        "signal": "control"
      },
      {
        "name": "confidenceCv",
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 60.0,
        "discrete": false,
        "id": 6,
        "max": 108.0,
        "min": 24.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": false,
        "id": 9,
        "max": 250.0,
        "min": 0.5
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "plucked-string": {
    "args": {},
    "capabilities": {
      "supportsAtomicParameterCommit": true,
      "transfersLiveState": true
    },
    "code": 132,
    "configuration": {},
    "inputs": [
      {
        "name": "exciter",
        "signal": "audio"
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
        "default": 220.0,
        "discrete": false,
        "id": 0,
        "max": 8000.0,
        "min": 20.0
      },
      {
        "default": 2.5,
        "discrete": false,
        "id": 1,
        "max": 20.0,
        "min": 0.05
      },
      {
        "default": 0.72,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.22,
        "discrete": false,
        "id": 3,
        "max": 0.95,
        "min": 0.05
      },
      {
        "default": 0.12,
        "discrete": false,
        "id": 4,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 7,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "pulse-oscillator": {
    "args": {
      "a": 220.0,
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
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 16000.0,
        "min": 20.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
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
  "quadrature-osc": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 172,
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
      },
      {
        "name": "parameter:2",
        "parameter": 2,
        "signal": "control"
      }
    ],
    "outputs": [
      {
        "name": "sin",
        "signal": "audio"
      },
      {
        "name": "cos",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 5.0,
        "discrete": false,
        "id": 0,
        "max": 20000.0,
        "min": -20000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "ramp": {
    "args": {
      "a": 1000.0,
      "b": 0.0
    },
    "code": 90,
    "configuration": {
      "durationMs": {
        "argument": "a",
        "default": 1000.0,
        "max": 600000.0,
        "min": 1.0
      },
      "mode": {
        "argument": "b",
        "default": 0.0,
        "max": 2.0,
        "min": 0.0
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
        "default": 1000.0,
        "discrete": false,
        "id": 0,
        "max": 600000.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      }
    ]
  },
  "record-state": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
  "region-selector": {
    "args": {},
    "capabilities": {
      "supportsAtomicParameterCommit": true,
      "supportsNoteExpression": true,
      "supportsNoteExpressionId": true,
      "supportsNoteOccurrenceId": true,
      "supportsPanic": true,
      "supportsPolyPressure": true,
      "transfersLiveState": true
    },
    "code": 176,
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
      }
    ],
    "outputs": [
      {
        "name": "region1",
        "signal": "midi"
      },
      {
        "name": "region2",
        "signal": "midi"
      },
      {
        "name": "region3",
        "signal": "midi"
      },
      {
        "name": "region4",
        "signal": "midi"
      },
      {
        "name": "region5",
        "signal": "midi"
      },
      {
        "name": "region6",
        "signal": "midi"
      },
      {
        "name": "region7",
        "signal": "midi"
      },
      {
        "name": "region8",
        "signal": "midi"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 3,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 5,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 6,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 10,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 12,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 13,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 15,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 16,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 17,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 18,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 19,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 20,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 21,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 22,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 23,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 24,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 25,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 26,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 27,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 28,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 29,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 30,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 31,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 32,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 33,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 34,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 35,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 36,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 37,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 38,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 39,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 40,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 41,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 42,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 43,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 44,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 45,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 46,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 47,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 48,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 49,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 50,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 51,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 52,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 53,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 127.0,
        "discrete": true,
        "id": 54,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": -1.0,
        "discrete": true,
        "id": 55,
        "max": 127.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 56,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 57,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 58,
        "max": 2.0,
        "min": 0.0
      }
    ]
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 10.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.01
      }
    ]
  },
  "retrospective-capture": {
    "args": {
      "a": 30.0,
      "b": 0.0
    },
    "capabilities": {
      "captureRing": true,
      "transfersState": true
    },
    "code": 66,
    "configuration": {
      "capacitySeconds": {
        "argument": "a",
        "default": 30.0,
        "min": 0.0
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
    "capabilities": {
      "transfersLiveState": true
    },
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
        "default": 0.5,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.33,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "reverse-delay": {
    "args": {
      "a": 0.0
    },
    "code": 47,
    "configuration": {
      "keepHistoryWarm": {
        "argument": "a",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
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
        "default": 420.0,
        "discrete": false,
        "id": 0,
        "max": 2000.0,
        "min": 50.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 400.0,
        "min": 20.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 2,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 5,
        "max": 10.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 6,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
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
        "default": 180.0,
        "discrete": false,
        "id": 0,
        "max": 8000.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 180.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "sample-hold": {
    "args": {
      "a": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "sample-instrument": {
    "args": {},
    "capabilities": {
      "acceptsPcmAsset": true,
      "transfersState": true
    },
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
      },
      {
        "name": "parameter:14",
        "parameter": 14,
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
        "default": 60.0,
        "discrete": false,
        "id": 0,
        "max": 127.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.08,
        "discrete": false,
        "id": 9,
        "max": 0.5,
        "min": 0.0
      },
      {
        "default": 0.01,
        "discrete": false,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 11,
        "max": 4.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 12,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 14,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "sample-region": {
    "args": {},
    "capabilities": {
      "acceptsPcmAsset": true,
      "supportsSampleSharing": true,
      "transfersState": true
    },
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
      },
      {
        "name": "parameter:12",
        "parameter": 12,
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 16.0,
        "min": 0.0625
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.08,
        "discrete": false,
        "id": 8,
        "max": 0.5,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 9,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 10,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "sample-slicer": {
    "args": {},
    "capabilities": {
      "acceptsPcmAsset": true,
      "supportsSampleSharing": true,
      "transfersState": true
    },
    "code": 160,
    "configuration": {},
    "inputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "speed",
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
      },
      {
        "name": "position",
        "signal": "control"
      },
      {
        "name": "active-slice",
        "signal": "control"
      },
      {
        "name": "end-forward",
        "signal": "control"
      },
      {
        "name": "end-reverse",
        "signal": "control"
      },
      {
        "name": "wrap-forward",
        "signal": "control"
      },
      {
        "name": "wrap-reverse",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 4.0,
        "min": 0.125
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 16.0,
        "discrete": true,
        "id": 5,
        "max": 32.0,
        "min": 1.0
      },
      {
        "default": 60.0,
        "discrete": true,
        "id": 6,
        "max": 96.0,
        "min": 0.0
      },
      {
        "default": 1.5,
        "discrete": false,
        "id": 7,
        "max": 150.0,
        "min": 0.2
      },
      {
        "default": 6.0,
        "discrete": false,
        "id": 8,
        "max": 400.0,
        "min": 1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 0.95,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 12,
        "max": 3.0,
        "min": -3.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 14,
        "max": 2.0,
        "min": 0.25
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 15,
        "max": 4.0,
        "min": 0.0
      }
    ]
  },
  "scanned-bank": {
    "args": {},
    "capabilities": {
      "partialTargetSlots": 128
    },
    "code": 192,
    "configuration": {},
    "inputs": [
      {
        "name": "position",
        "signal": "control"
      },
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
        "default": 440.0,
        "discrete": false,
        "id": 0,
        "max": 20000.0,
        "min": 1.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 20.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 12,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 13,
        "max": 64.0,
        "min": 0.0
      }
    ]
  },
  "schmitt-trigger": {
    "args": {},
    "code": 173,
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
      },
      {
        "name": "parameter:3",
        "parameter": 3,
        "signal": "control"
      }
    ],
    "outputs": [
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "rise",
        "signal": "control"
      },
      {
        "name": "fall",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.6,
        "discrete": false,
        "id": 0,
        "max": 10.0,
        "min": -10.0
      },
      {
        "default": 0.4,
        "discrete": false,
        "id": 1,
        "max": 10.0,
        "min": -10.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "shimmer": {
    "args": {},
    "capabilities": {
      "supportsAtomicParameterCommit": true,
      "supportsStereoParams": true
    },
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
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 12.0,
        "discrete": false,
        "id": 1,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 2,
        "max": 0.99,
        "min": 0.0
      },
      {
        "default": 0.45,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 6000.0,
        "discrete": false,
        "id": 5,
        "max": 12000.0,
        "min": 100.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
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
        "default": 50.0,
        "discrete": false,
        "id": 0,
        "max": 2000.0,
        "min": 1.0
      },
      {
        "default": 300.0,
        "discrete": false,
        "id": 1,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 60.0,
        "discrete": false,
        "id": 2,
        "max": 5000.0,
        "min": 20.0
      },
      {
        "default": 2000.0,
        "discrete": false,
        "id": 3,
        "max": 8000.0,
        "min": 20.0
      }
    ]
  },
  "sine-bank": {
    "args": {},
    "capabilities": {
      "partialTargetSlots": 1,
      "transfersState": true
    },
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
        "default": 440.0,
        "discrete": false,
        "id": 0,
        "max": 20000.0,
        "min": 1.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 4,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 20.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 7,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "slew-audio": {
    "args": {
      "a": 64.0,
      "b": 64.0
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
        "default": 64.0,
        "discrete": false,
        "id": 0,
        "max": 96000.0,
        "min": 0.0
      },
      {
        "default": 64.0,
        "discrete": false,
        "id": 1,
        "max": 96000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "slew-control": {
    "args": {
      "a": 16.0,
      "b": 16.0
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
        "default": 16.0,
        "discrete": false,
        "id": 0,
        "max": 96000.0,
        "min": 0.0
      },
      {
        "default": 16.0,
        "discrete": false,
        "id": 1,
        "max": 96000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "spatial-panner": {
    "args": {},
    "code": 140,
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
        "name": "audio",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 180.0,
        "min": -180.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 90.0,
        "min": -90.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 500.0,
        "min": 0.25
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.35,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "spectral-features": {
    "args": {},
    "code": 194,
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
        "name": "centroidHz",
        "signal": "control"
      },
      {
        "name": "spreadHz",
        "signal": "control"
      },
      {
        "name": "rolloffHz",
        "signal": "control"
      },
      {
        "name": "flatness",
        "signal": "control"
      },
      {
        "name": "flux",
        "signal": "control"
      },
      {
        "name": "valid",
        "signal": "control"
      },
      {
        "name": "tick",
        "signal": "control"
      },
      {
        "name": "crest",
        "signal": "control"
      },
      {
        "name": "novelty",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0001,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 1e-6
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.01
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 4096.0,
        "min": 0.001
      }
    ]
  },
  "spectral-freeze": {
    "args": {},
    "code": 179,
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 1,
        "max": 0.995,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "spectral-mask": {
    "args": {},
    "code": 195,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "key",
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 31.0,
        "discrete": false,
        "id": 1,
        "max": 96.0,
        "min": 0.0
      },
      {
        "default": -60.0,
        "discrete": false,
        "id": 2,
        "max": 0.0,
        "min": -96.0
      }
    ]
  },
  "spectral-smear": {
    "args": {},
    "code": 167,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "detectedHz",
        "signal": "control"
      },
      {
        "name": "smearCv",
        "signal": "control"
      },
      {
        "name": "morphCv",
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
        "name": "out",
        "signal": "audio"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 45.0,
        "discrete": false,
        "id": 2,
        "max": 250.0,
        "min": 8.0
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 3,
        "max": 0.99,
        "min": 0.05
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "spectrum-analyzer": {
    "args": {
      "a": 1.0,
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 8.0,
        "min": 0.1
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 1,
        "max": 0.999,
        "min": 0.0
      },
      {
        "default": -72.0,
        "discrete": false,
        "id": 2,
        "max": -12.0,
        "min": -96.0
      }
    ]
  },
  "step-sequencer": {
    "args": {},
    "code": 155,
    "configuration": {},
    "inputs": [
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "reset",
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
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "pitchCv",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": true,
        "id": 1,
        "max": 16.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 3,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 4,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "step-sequencer-v2": {
    "args": {},
    "code": 174,
    "configuration": {},
    "inputs": [
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "reset",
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
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "pitchCv",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "phase",
        "signal": "control"
      },
      {
        "name": "step",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": true,
        "id": 1,
        "max": 16.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 2,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 3,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 4,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 0.75,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 7,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 2.0,
        "min": 0.0
      }
    ]
  },
  "stereo-delay": {
    "args": {
      "a": 250.0,
      "b": 375.0
    },
    "capabilities": {
      "supportsStereoParams": true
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
        "default": 250.0,
        "discrete": false,
        "id": 0,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 375.0,
        "discrete": false,
        "id": 1,
        "max": 5000.0,
        "min": 1.0
      },
      {
        "default": 0.3,
        "discrete": false,
        "id": 2,
        "max": 1.2,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4000.0,
        "discrete": false,
        "id": 5,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 9,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 13,
        "max": 10.0,
        "min": 0.0
      },
      {
        "default": 6.0,
        "discrete": true,
        "id": 14,
        "max": 10.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 15,
        "max": 300.0,
        "min": 20.0
      }
    ]
  },
  "stereo-detector": {
    "args": {},
    "code": 196,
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
        "name": "left",
        "signal": "control"
      },
      {
        "name": "right",
        "signal": "control"
      },
      {
        "name": "linked",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": false,
        "id": 1,
        "max": 500.0,
        "min": 0.0
      },
      {
        "default": 80.0,
        "discrete": false,
        "id": 2,
        "max": 5000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1000.0,
        "min": 0.0
      }
    ]
  },
  "stereo-widener": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
        "default": 1.0,
        "discrete": false,
        "id": 0,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 500.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "stutter": {
    "args": {
      "a": 0.0
    },
    "code": 48,
    "configuration": {
      "keepHistoryWarm": {
        "argument": "a",
        "default": 0.0,
        "max": 1.0,
        "min": 0.0
      }
    },
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "trigger",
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
        "max": 8.0,
        "min": 0.015625
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.3,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.2,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 255.0,
        "discrete": true,
        "id": 5,
        "max": 255.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 6,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 9,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 11,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 14,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "sum2": {
    "args": {
      "a": 1.0,
      "b": 1.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 3200.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 20.0
      },
      {
        "default": 0.75,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 10.0,
        "min": 0.0
      }
    ]
  },
  "tempo-inference": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
        "default": 120.0,
        "discrete": false,
        "id": 0,
        "max": 300.0,
        "min": 20.0
      }
    ]
  },
  "temporal-resynth": {
    "args": {},
    "capabilities": {
      "partialTargetSlots": 128
    },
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
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 64.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 400.0,
        "min": 20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1000.0,
        "discrete": false,
        "id": 3,
        "max": 8000.0,
        "min": 120.0
      },
      {
        "default": 0.7,
        "discrete": false,
        "id": 4,
        "max": 12.0,
        "min": 0.2
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 8000.0,
        "discrete": false,
        "id": 6,
        "max": 16000.0,
        "min": 2000.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 7,
        "max": 24.0,
        "min": -24.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "through-zero-osc": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 190,
    "configuration": {},
    "inputs": [
      {
        "name": "fm",
        "signal": "audio"
      },
      {
        "name": "pm",
        "signal": "audio"
      },
      {
        "name": "sync",
        "signal": "audio"
      },
      {
        "name": "am",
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
        "default": 220.0,
        "discrete": false,
        "id": 0,
        "max": 20000.0,
        "min": 0.0
      },
      {
        "default": 440.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 12.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.5,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "time-shaper": {
    "args": {},
    "code": 162,
    "configuration": {},
    "inputs": [
      {
        "name": "audio",
        "signal": "audio"
      },
      {
        "name": "timeCv",
        "signal": "control"
      },
      {
        "name": "stopCv",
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 1,
        "max": 300.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 4.0,
        "min": 0.125
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 450.0,
        "discrete": false,
        "id": 5,
        "max": 2000.0,
        "min": 20.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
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
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 2,
        "max": 4.0,
        "min": 0.1
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "transport-state": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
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
  "turing-machine": {
    "args": {},
    "code": 156,
    "configuration": {},
    "inputs": [
      {
        "name": "trigger",
        "signal": "control"
      },
      {
        "name": "reset",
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
      }
    ],
    "outputs": [
      {
        "name": "midi",
        "signal": "midi"
      },
      {
        "name": "pitchCv",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "phase",
        "signal": "control"
      },
      {
        "name": "step",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 1.0,
        "discrete": true,
        "id": 0,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.85,
        "discrete": false,
        "id": 1,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 8.0,
        "discrete": true,
        "id": 2,
        "max": 16.0,
        "min": 2.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 5.0,
        "discrete": true,
        "id": 4,
        "max": 7.0,
        "min": 0.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 5,
        "max": 6.0,
        "min": 2.0
      },
      {
        "default": 2.0,
        "discrete": true,
        "id": 6,
        "max": 3.0,
        "min": 1.0
      },
      {
        "default": 3.0,
        "discrete": true,
        "id": 7,
        "max": 5.0,
        "min": 0.0
      },
      {
        "default": 120.0,
        "discrete": false,
        "id": 8,
        "max": 240.0,
        "min": 40.0
      },
      {
        "default": 0.55,
        "discrete": false,
        "id": 9,
        "max": 0.95,
        "min": 0.1
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 11,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 4095.0,
        "min": 0.0
      }
    ]
  },
  "vented-reed": {
    "args": {},
    "capabilities": {
      "transfersLiveState": true
    },
    "code": 193,
    "configuration": {},
    "inputs": [
      {
        "name": "pitchHz",
        "signal": "control"
      },
      {
        "name": "gate",
        "signal": "control"
      },
      {
        "name": "blow",
        "signal": "control"
      },
      {
        "name": "register",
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
        "default": 185.0,
        "discrete": false,
        "id": 0,
        "max": 1200.0,
        "min": 40.0
      },
      {
        "default": 0.51,
        "discrete": false,
        "id": 1,
        "max": 1.4,
        "min": 0.0
      },
      {
        "default": 0.56,
        "discrete": false,
        "id": 2,
        "max": 0.78,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 4000.0,
        "discrete": false,
        "id": 4,
        "max": 10000.0,
        "min": 1500.0
      },
      {
        "default": 0.0005,
        "discrete": false,
        "id": 5,
        "max": 0.02,
        "min": 0.0
      },
      {
        "default": 6.0,
        "discrete": false,
        "id": 6,
        "max": 45.0,
        "min": 1.0
      },
      {
        "default": 0.32,
        "discrete": false,
        "id": 7,
        "max": 0.8,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "vocoder": {
    "args": {},
    "code": 150,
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
        "default": 0.0,
        "discrete": false,
        "id": 0,
        "max": 12.0,
        "min": -12.0
      },
      {
        "default": 8.0,
        "discrete": false,
        "id": 1,
        "max": 80.0,
        "min": 1.0
      },
      {
        "default": 45.0,
        "discrete": false,
        "id": 2,
        "max": 400.0,
        "min": 5.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 3,
        "max": 2.5,
        "min": 0.3
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 2.2,
        "discrete": false,
        "id": 5,
        "max": 4.0,
        "min": 0.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "voice-allocator": {
    "args": {
      "a": 8.0
    },
    "code": 96,
    "configuration": {
      "voices": {
        "argument": "a",
        "default": 8.0,
        "min": 1.0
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
        "name": "gate-1",
        "signal": "control"
      },
      {
        "name": "note-1",
        "signal": "control"
      },
      {
        "name": "pitch-1",
        "signal": "control"
      },
      {
        "name": "velocity-1",
        "signal": "control"
      },
      {
        "name": "gate-2",
        "signal": "control"
      },
      {
        "name": "note-2",
        "signal": "control"
      },
      {
        "name": "pitch-2",
        "signal": "control"
      },
      {
        "name": "velocity-2",
        "signal": "control"
      },
      {
        "name": "gate-3",
        "signal": "control"
      },
      {
        "name": "note-3",
        "signal": "control"
      },
      {
        "name": "pitch-3",
        "signal": "control"
      },
      {
        "name": "velocity-3",
        "signal": "control"
      },
      {
        "name": "gate-4",
        "signal": "control"
      },
      {
        "name": "note-4",
        "signal": "control"
      },
      {
        "name": "pitch-4",
        "signal": "control"
      },
      {
        "name": "velocity-4",
        "signal": "control"
      },
      {
        "name": "gate-5",
        "signal": "control"
      },
      {
        "name": "note-5",
        "signal": "control"
      },
      {
        "name": "pitch-5",
        "signal": "control"
      },
      {
        "name": "velocity-5",
        "signal": "control"
      },
      {
        "name": "gate-6",
        "signal": "control"
      },
      {
        "name": "note-6",
        "signal": "control"
      },
      {
        "name": "pitch-6",
        "signal": "control"
      },
      {
        "name": "velocity-6",
        "signal": "control"
      },
      {
        "name": "gate-7",
        "signal": "control"
      },
      {
        "name": "note-7",
        "signal": "control"
      },
      {
        "name": "pitch-7",
        "signal": "control"
      },
      {
        "name": "velocity-7",
        "signal": "control"
      },
      {
        "name": "gate-8",
        "signal": "control"
      },
      {
        "name": "note-8",
        "signal": "control"
      },
      {
        "name": "pitch-8",
        "signal": "control"
      },
      {
        "name": "velocity-8",
        "signal": "control"
      },
      {
        "name": "pressure-1",
        "signal": "control"
      },
      {
        "name": "slide-1",
        "signal": "control"
      },
      {
        "name": "pressure-2",
        "signal": "control"
      },
      {
        "name": "slide-2",
        "signal": "control"
      },
      {
        "name": "pressure-3",
        "signal": "control"
      },
      {
        "name": "slide-3",
        "signal": "control"
      },
      {
        "name": "pressure-4",
        "signal": "control"
      },
      {
        "name": "slide-4",
        "signal": "control"
      },
      {
        "name": "pressure-5",
        "signal": "control"
      },
      {
        "name": "slide-5",
        "signal": "control"
      },
      {
        "name": "pressure-6",
        "signal": "control"
      },
      {
        "name": "slide-6",
        "signal": "control"
      },
      {
        "name": "pressure-7",
        "signal": "control"
      },
      {
        "name": "slide-7",
        "signal": "control"
      },
      {
        "name": "pressure-8",
        "signal": "control"
      },
      {
        "name": "slide-8",
        "signal": "control"
      }
    ],
    "parameters": [
      {
        "default": 2.0,
        "discrete": false,
        "id": 0,
        "max": 48.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 1,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 48.0,
        "discrete": false,
        "id": 2,
        "max": 96.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1000.0,
        "min": 0.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 0.01,
        "discrete": false,
        "id": 1,
        "max": 2.0,
        "min": 0.001
      },
      {
        "default": 0.12,
        "discrete": false,
        "id": 2,
        "max": 2.0,
        "min": 0.001
      },
      {
        "default": 0.65,
        "discrete": false,
        "id": 3,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.18,
        "discrete": false,
        "id": 4,
        "max": 3.0,
        "min": 0.001
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "wave-shaper": {
    "args": {
      "a": 2.0
    },
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 37,
    "configuration": {
      "oversample": {
        "argument": "a",
        "default": 2.0,
        "max": 8.0,
        "min": 1.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 6.0,
        "min": 0.0
      },
      {
        "default": 12.0,
        "discrete": false,
        "id": 1,
        "max": 40.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 20.0,
        "min": -20.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 3,
        "max": 20000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 20000.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 5,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 6,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "wavefolder": {
    "args": {
      "a": 2.0
    },
    "capabilities": {
      "supportsAtomicParameterCommit": true,
      "transfersLiveState": true
    },
    "code": 127,
    "configuration": {
      "oversample": {
        "argument": "a",
        "default": 2.0,
        "max": 8.0,
        "min": 1.0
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 3.0,
        "min": 0.0
      },
      {
        "default": 2.5,
        "discrete": false,
        "id": 1,
        "max": 8.0,
        "min": 1.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 14000.0,
        "discrete": false,
        "id": 3,
        "max": 20000.0,
        "min": 1000.0
      },
      {
        "default": 1.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": 0.0
      }
    ]
  },
  "wavetable-osc": {
    "args": {},
    "capabilities": {
      "supportsStereoParams": true,
      "transfersLiveState": true
    },
    "code": 129,
    "configuration": {},
    "inputs": [
      {
        "name": "pm",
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
        "default": 0.0,
        "discrete": true,
        "id": 0,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 220.0,
        "discrete": false,
        "id": 1,
        "max": 20000.0,
        "min": 15.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 2,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 3,
        "max": 10.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 4,
        "max": 1.0,
        "min": -1.0
      },
      {
        "default": 1.0,
        "discrete": true,
        "id": 5,
        "max": 16.0,
        "min": 1.0
      },
      {
        "default": 15.0,
        "discrete": false,
        "id": 6,
        "max": 100.0,
        "min": 0.0
      },
      {
        "default": 0.75,
        "discrete": false,
        "id": 7,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.25,
        "discrete": false,
        "id": 8,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 9,
        "max": 8.0,
        "min": 0.0
      },
      {
        "default": 0.8,
        "discrete": false,
        "id": 10,
        "max": 2.0,
        "min": 0.0
      },
      {
        "default": 0.75,
        "discrete": false,
        "id": 11,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 12,
        "max": 6.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 13,
        "max": 1.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": true,
        "id": 14,
        "max": 11.0,
        "min": 0.0
      },
      {
        "default": 0.0,
        "discrete": false,
        "id": 15,
        "max": 1.0,
        "min": -1.0
      }
    ]
  }
};
