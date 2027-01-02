#!/usr/bin/env python3
"""Manifold MFNN v1 Neural Audio Exporter.

Exports and converts neural audio models into Manifold's compact little-endian
`MFNN` v1 binary format, 100% compatible with `manifold-neural-rt` and
`manifold-pack-neural`:

  - NAM v0.5-v0.7 (.nam: WaveNet, LSTM, Linear) -> MFNN
  - AIDA-X / RTNeural Keras (.aidax / .json: GRU, LSTM, MLP) -> MFNN
  - GuitarML Proteus (.json: LSTM, GRU) -> MFNN
  - DDSP / IRCAM ddsp_pytorch checkpoints -> MFNN-DDSP (MfnnKind::Ddsp = 6)
    with automatic `[mlp]*2` shared-weight unaliasing and GRU (r,z,n)->(z,r,n)
    gate reordering
  - DS-MicroTCN (C=48, 9,367 params) checkpoints -> MFNN-TCN (MfnnKind::MicroTcn = 7)
    with automatic BatchNorm1D folding into Conv1D / Linear weights

Works with the Python 3 standard library alone (and optional `numpy` / `torch`
when loading PyTorch `.pt`/`.pth` checkpoints).

Usage:
  python3 examples/neural-audio/export_mfnn.py --self-test
  python3 examples/neural-audio/export_mfnn.py --demo --out-dir /tmp/mfnn_demo
  python3 examples/neural-audio/export_mfnn.py convert-json input.nam output.mfnn
  python3 examples/neural-audio/export_mfnn.py export-ddsp checkpoint.json output.mfnn
  python3 examples/neural-audio/export_mfnn.py export-tcn checkpoint.json output.mfnn
"""

from __future__ import annotations

import argparse
import copy
import json
import math
import os
import struct
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

try:
    import numpy as np  # type: ignore
except ImportError:
    np = None  # type: ignore

MFNN_MAGIC = b"MFNN\x01\x00\x00\x00"

# Exact MfnnKind tags matching crates/manifold-neural-rt/src/loaders.rs.
KIND_MLP = 1
KIND_GRU = 2
KIND_LSTM = 3
KIND_WAVENET = 4
KIND_LINEAR = 5
KIND_DDSP = 6
KIND_MICRO_TCN = 7

# Exact Activation tags matching crates/manifold-neural-rt/src/loaders.rs.
ACT_IDENTITY = 0
ACT_TANH = 1
ACT_FAST_TANH = 2
ACT_HARD_TANH = 3
ACT_RELU = 4
ACT_LEAKY_RELU = 5
ACT_PRELU = 6
ACT_SIGMOID = 7
ACT_SILU = 8
ACT_HARD_SWISH = 9
ACT_LEAKY_HARD_TANH = 10
ACT_SOFTSIGN = 11
ACT_SIREN = 12

DDSP_PAYLOAD_VERSION = 1
TCN_PAYLOAD_VERSION = 1
TCN_IN_FEATURES = 28
TCN_CHANNELS = 48
TCN_BLOCKS = 3
TCN_KERNEL = 3
TCN_DILATIONS = (1, 2, 4)
TCN_NUM_CLASSES = 5
TCN_MORPH_DIMS = 2
TCN_EXACT_PARAM_COUNT = 9367


@dataclass
class ModelMetadata:
    name: Optional[str] = None
    gear_type: Optional[str] = None
    architecture: str = ""
    sample_rate: Optional[float] = None
    input_level_dbu: Optional[float] = None
    output_level_dbu: Optional[float] = None
    loudness: Optional[float] = None
    gain: Optional[float] = None


# ============================================================================
# Binary Writer & Reader (exact match with manifold-neural-rt BinWriter/BinReader)
# ============================================================================


class BinWriter:
    def __init__(self) -> None:
        self.buf = bytearray()

    def write_bytes(self, data: bytes) -> None:
        self.buf.extend(data)

    def write_u8(self, v: int) -> None:
        self.buf.append(v & 0xFF)

    def write_bool(self, v: bool) -> None:
        self.buf.append(1 if v else 0)

    def write_u16(self, v: int) -> None:
        self.buf.extend(struct.pack("<H", v))

    def write_u32(self, v: int) -> None:
        self.buf.extend(struct.pack("<I", v))

    def write_f32(self, v: float) -> None:
        fv = float(v)
        if not math.isfinite(fv):
            raise ValueError(f"non-finite f32 value: {fv}")
        self.buf.extend(struct.pack("<f", fv))

    def write_f64(self, v: float) -> None:
        fv = float(v)
        if not math.isfinite(fv):
            raise ValueError(f"non-finite f64 value: {fv}")
        self.buf.extend(struct.pack("<d", fv))

    def write_f32_slice(self, values: Sequence[float]) -> None:
        vals = [float(x) for x in values]
        for x in vals:
            if not math.isfinite(x):
                raise ValueError(f"non-finite f32 in tensor: {x}")
        self.write_u32(len(vals))
        if vals:
            self.buf.extend(struct.pack(f"<{len(vals)}f", *vals))

    def write_str(self, s: str) -> None:
        raw = s.encode("utf-8")
        self.write_u32(len(raw))
        self.write_bytes(raw)

    def write_opt_str(self, s: Optional[str]) -> None:
        if s is None:
            self.write_bool(False)
        else:
            self.write_bool(True)
            self.write_str(s)

    def write_opt_f64(self, v: Optional[float]) -> None:
        if v is None:
            self.write_bool(False)
        else:
            self.write_bool(True)
            self.write_f64(v)

    def write_metadata(self, m: ModelMetadata) -> None:
        self.write_opt_str(m.name)
        self.write_opt_str(m.gear_type)
        self.write_str(m.architecture)
        self.write_opt_f64(m.sample_rate)
        self.write_opt_f64(m.input_level_dbu)
        self.write_opt_f64(m.output_level_dbu)
        self.write_opt_f64(m.loudness)
        self.write_opt_f64(m.gain)

    def write_activation(self, act: Any) -> None:
        tag, params = parse_activation_spec(act)
        self.write_u8(tag)
        if tag == ACT_LEAKY_RELU:
            self.write_f32(params["slope"])
        elif tag == ACT_PRELU:
            self.write_f32_slice(params["slopes"])
        elif tag == ACT_LEAKY_HARD_TANH:
            self.write_f32(params["min_val"])
            self.write_f32(params["max_val"])
            self.write_f32(params["min_slope"])
            self.write_f32(params["max_slope"])
        elif tag == ACT_SIREN:
            self.write_f32(params["omega"])

    def write_gating_mode(self, mode: str, primary_act: Any, secondary_act: Any) -> None:
        m = mode.strip().lower()
        if m == "none":
            self.write_u8(0)
        elif m == "gated":
            self.write_u8(1)
            self.write_activation(primary_act)
            self.write_activation(secondary_act)
        elif m == "blended":
            self.write_u8(2)
            self.write_activation(primary_act)
            self.write_activation(secondary_act)
        else:
            raise ValueError(f"unsupported gating_mode: {mode}")

    def write_conv1x1(
        self,
        in_c: int,
        out_c: int,
        groups: int,
        weights: Sequence[float],
        bias: Optional[Sequence[float]],
    ) -> None:
        self.write_u32(in_c)
        self.write_u32(out_c)
        self.write_u32(groups)
        self.write_f32_slice(weights)
        if bias is None:
            self.write_bool(False)
        else:
            self.write_bool(True)
            self.write_f32_slice(bias)

    def write_conv1d(
        self,
        in_c: int,
        out_c: int,
        k: int,
        d: int,
        groups: int,
        weights: Sequence[float],
        bias: Optional[Sequence[float]],
    ) -> None:
        self.write_u32(in_c)
        self.write_u32(out_c)
        self.write_u32(k)
        self.write_u32(d)
        self.write_u32(groups)
        self.write_f32_slice(weights)
        if bias is None:
            self.write_bool(False)
        else:
            self.write_bool(True)
            self.write_f32_slice(bias)

    def to_bytes(self) -> bytes:
        return bytes(self.buf)


class BinReader:
    def __init__(self, data: bytes) -> None:
        self.data = data
        self.pos = 0

    def take(self, n: int) -> bytes:
        end = self.pos + n
        if end > len(self.data):
            raise EOFError("unexpected end of MFNN binary")
        out = self.data[self.pos : end]
        self.pos = end
        return out

    def remaining(self) -> bytes:
        return self.data[self.pos :]

    def read_u8(self) -> int:
        return self.take(1)[0]

    def read_bool(self) -> bool:
        b = self.read_u8()
        if b not in (0, 1):
            raise ValueError(f"invalid bool byte: {b}")
        return b == 1

    def read_u16(self) -> int:
        return struct.unpack("<H", self.take(2))[0]

    def read_u32(self) -> int:
        return struct.unpack("<I", self.take(4))[0]

    def read_f32(self) -> float:
        val = struct.unpack("<f", self.take(4))[0]
        if not math.isfinite(val):
            raise ValueError("non-finite f32 in MFNN")
        return val

    def read_f64(self) -> float:
        val = struct.unpack("<d", self.take(8))[0]
        if not math.isfinite(val):
            raise ValueError("non-finite f64 in MFNN")
        return val

    def read_f32_list(self) -> List[float]:
        n = self.read_u32()
        raw = self.take(n * 4)
        vals = list(struct.unpack(f"<{n}f", raw)) if n else []
        for x in vals:
            if not math.isfinite(x):
                raise ValueError("non-finite f32 in MFNN slice")
        return vals

    def read_str(self) -> str:
        n = self.read_u32()
        return self.take(n).decode("utf-8")

    def read_opt_str(self) -> Optional[str]:
        return self.read_str() if self.read_bool() else None

    def read_opt_f64(self) -> Optional[float]:
        return self.read_f64() if self.read_bool() else None

    def read_metadata(self) -> ModelMetadata:
        return ModelMetadata(
            name=self.read_opt_str(),
            gear_type=self.read_opt_str(),
            architecture=self.read_str(),
            sample_rate=self.read_opt_f64(),
            input_level_dbu=self.read_opt_f64(),
            output_level_dbu=self.read_opt_f64(),
            loudness=self.read_opt_f64(),
            gain=self.read_opt_f64(),
        )


def parse_activation_spec(act: Any) -> Tuple[int, Dict[str, Any]]:
    if act is None:
        return (ACT_IDENTITY, {})
    if isinstance(act, int):
        return (act, {})
    if isinstance(act, str):
        name = act.strip().lower()
        mapping = {
            "": ACT_IDENTITY,
            "identity": ACT_IDENTITY,
            "linear": ACT_IDENTITY,
            "none": ACT_IDENTITY,
            "tanh": ACT_TANH,
            "fasttanh": ACT_FAST_TANH,
            "fast_tanh": ACT_FAST_TANH,
            "hardtanh": ACT_HARD_TANH,
            "hard_tanh": ACT_HARD_TANH,
            "relu": ACT_RELU,
            "sigmoid": ACT_SIGMOID,
            "silu": ACT_SILU,
            "swish": ACT_SILU,
            "hardswish": ACT_HARD_SWISH,
            "hard_swish": ACT_HARD_SWISH,
            "softsign": ACT_SOFTSIGN,
        }
        if name in mapping:
            return (mapping[name], {})
        if name in ("leakyrelu", "leaky_relu"):
            return (ACT_LEAKY_RELU, {"slope": 0.01})
        if name == "prelu":
            return (ACT_PRELU, {"slopes": [0.25]})
        if name in ("leakyhardtanh", "leaky_hard_tanh"):
            return (
                ACT_LEAKY_HARD_TANH,
                {"min_val": -1.0, "max_val": 1.0, "min_slope": 0.01, "max_slope": 0.01},
            )
        if name in ("siren", "sin"):
            return (ACT_SIREN, {"omega": 1.0})
        raise ValueError(f"unknown activation '{act}'")
    if isinstance(act, dict):
        kind = str(act.get("type") or act.get("name") or "identity").strip().lower()
        if kind in ("leakyrelu", "leaky_relu"):
            return (ACT_LEAKY_RELU, {"slope": float(act.get("negative_slope", 0.01))})
        if kind == "prelu":
            if "negative_slopes" in act:
                slopes = [float(x) for x in act["negative_slopes"]]
            else:
                slopes = [float(act.get("negative_slope", 0.25))]
            return (ACT_PRELU, {"slopes": slopes or [0.25]})
        if kind in ("leakyhardtanh", "leaky_hard_tanh"):
            return (
                ACT_LEAKY_HARD_TANH,
                {
                    "min_val": float(act.get("min_val", -1.0)),
                    "max_val": float(act.get("max_val", 1.0)),
                    "min_slope": float(act.get("min_slope", 0.01)),
                    "max_slope": float(act.get("max_slope", 0.01)),
                },
            )
        if kind in ("siren", "sin"):
            omega = float(act.get("omega", act.get("w0", 1.0)))
            return (ACT_SIREN, {"omega": omega})
        return parse_activation_spec(kind)
    raise ValueError(f"unsupported activation descriptor: {act!r}")


def encode_mfnn_blob(kind: int, metadata: ModelMetadata, payload: bytes) -> bytes:
    """Wrap a typed payload (`KIND_DDSP` or `KIND_MICRO_TCN`) in the MFNN v1 header."""
    w = BinWriter()
    w.write_bytes(MFNN_MAGIC)
    w.write_u8(kind)
    w.write_u8(0)  # flags
    w.write_u16(0)  # reserved
    w.write_metadata(metadata)
    w.write_u32(len(payload))
    w.write_bytes(payload)
    return w.to_bytes()


def decode_mfnn_blob(data: bytes) -> Tuple[int, ModelMetadata, bytes]:
    r = BinReader(data)
    magic = r.take(8)
    if magic != MFNN_MAGIC:
        raise ValueError("MFNN magic mismatch")
    kind = r.read_u8()
    _flags = r.read_u8()
    _reserved = r.read_u16()
    meta = r.read_metadata()
    plen = r.read_u32()
    payload = r.take(plen)
    if r.remaining():
        raise ValueError("trailing bytes after MFNN blob payload")
    return kind, meta, payload


# ============================================================================
# BatchNorm1D Folding (Conv1D & Linear)
# ============================================================================


def fold_batchnorm1d_into_conv1d(
    weight: Sequence[float],
    bias: Optional[Sequence[float]],
    out_channels: int,
    in_channels_per_group: int,
    kernel_size: int,
    bn_weight: Sequence[float],
    bn_bias: Sequence[float],
    bn_running_mean: Sequence[float],
    bn_running_var: Sequence[float],
    eps: float = 1e-5,
) -> Tuple[List[float], List[float]]:
    """Fold BatchNorm1d into a preceding Conv1d `(out_c, in_c/g, k)` losslessly.

    For each output channel `o`:
      scale[o] = gamma[o] / sqrt(running_var[o] + eps)
      W_folded[o, :, :] = W[o, :, :] * scale[o]
      b_folded[o] = (b[o] - running_mean[o]) * scale[o] + beta[o]
    """
    stride = in_channels_per_group * kernel_size
    if len(weight) != out_channels * stride:
        raise ValueError(
            f"Conv1d weight len {len(weight)} != {out_channels} * {in_channels_per_group} * {kernel_size}"
        )
    conv_b = list(bias) if bias is not None else [0.0] * out_channels
    if len(conv_b) != out_channels:
        raise ValueError("Conv1d bias length mismatch")

    w_out = [0.0] * len(weight)
    b_out = [0.0] * out_channels
    for o in range(out_channels):
        scale = float(bn_weight[o]) / math.sqrt(float(bn_running_var[o]) + float(eps))
        row_start = o * stride
        for j in range(stride):
            w_out[row_start + j] = float(weight[row_start + j]) * scale
        b_out[o] = (float(conv_b[o]) - float(bn_running_mean[o])) * scale + float(bn_bias[o])
    return w_out, b_out


def fold_batchnorm1d_into_linear(
    weight: Sequence[float],
    bias: Optional[Sequence[float]],
    out_features: int,
    in_features: int,
    bn_weight: Sequence[float],
    bn_bias: Sequence[float],
    bn_running_mean: Sequence[float],
    bn_running_var: Sequence[float],
    eps: float = 1e-5,
) -> Tuple[List[float], List[float]]:
    """Fold BatchNorm1d into a preceding Linear `(out_features, in_features)` layer."""
    return fold_batchnorm1d_into_conv1d(
        weight=weight,
        bias=bias,
        out_channels=out_features,
        in_channels_per_group=in_features,
        kernel_size=1,
        bn_weight=bn_weight,
        bn_bias=bn_bias,
        bn_running_mean=bn_running_mean,
        bn_running_var=bn_running_var,
        eps=eps,
    )


# ============================================================================
# IRCAM ddsp_pytorch `[mlp]*2` Shared-Weight Unaliasing & Gate Reordering
# ============================================================================


def swap_gru_rzn_to_zrn_matrix(src: Sequence[float], hidden: int, cols: int) -> List[float]:
    """Convert PyTorch GRU `(r, z, n)` row-major `(3H, cols)` weights to canonical `(z, r, n)`."""
    block = hidden * cols
    if len(src) != 3 * block:
        raise ValueError(f"GRU matrix length {len(src)} != 3 * {hidden} * {cols}")
    s = [float(x) for x in src]
    return s[block : 2 * block] + s[0:block] + s[2 * block : 3 * block]


def swap_gru_rzn_to_zrn_bias(src: Sequence[float], hidden: int) -> List[float]:
    """Convert PyTorch GRU `(r, z, n)` length-`3H` bias to canonical `(z, r, n)`."""
    if len(src) != 3 * hidden:
        raise ValueError(f"GRU bias length {len(src)} != 3 * {hidden}")
    s = [float(x) for x in src]
    return s[hidden : 2 * hidden] + s[0:hidden] + s[2 * hidden : 3 * hidden]


def unalias_ircam_ddsp_mlps(
    in_mlps: Sequence[Dict[str, Any]],
) -> Tuple[List[Dict[str, Any]], bool]:
    """Detect and unalias IRCAM `ddsp_pytorch`'s `[mlp]*2` shared-reference bug.

    Returns `(unaliased_branches, was_aliased)` where every branch owns distinct
    deep-copied weight lists so mutating or folding one branch never corrupts
    its sibling.
    """
    if len(in_mlps) < 2:
        return ([copy.deepcopy(b) for b in in_mlps], False)

    seen_ids = set()
    was_aliased = False
    for branch in in_mlps:
        bid = id(branch)
        if bid in seen_ids:
            was_aliased = True
        seen_ids.add(bid)
        # Also detect aliased inner layer lists/dicts (common when shallow-copied).
        for layer in branch.get("layers", []):
            lid = id(layer)
            if lid in seen_ids:
                was_aliased = True
            seen_ids.add(lid)
            w = layer.get("weight")
            if w is not None:
                wid = id(w)
                if wid in seen_ids:
                    was_aliased = True
                seen_ids.add(wid)

    unaliased = [copy.deepcopy(branch) for branch in in_mlps]
    return unaliased, was_aliased


def pack_parallel_mlps_block_diagonal(
    branches: Sequence[Dict[str, Any]],
) -> List[Dict[str, Any]]:
    """Combine N parallel same-depth branch MLPs (e.g. f0_mlp and ld_mlp from IRCAM
    ddsp_pytorch) into an equivalent unified block-diagonal `DenseLayer` stack."""
    unaliased, _ = unalias_ircam_ddsp_mlps(branches)
    if not unaliased:
        return []
    depth = len(unaliased[0].get("layers", []))
    if any(len(b.get("layers", [])) != depth for b in unaliased):
        raise ValueError("parallel DDSP input MLPs must have identical layer depth")

    merged_layers: List[Dict[str, Any]] = []
    for layer_idx in range(depth):
        sub_layers = [b["layers"][layer_idx] for b in unaliased]
        total_in = sum(int(l["in_dim"]) for l in sub_layers)
        total_out = sum(int(l["out_dim"]) for l in sub_layers)
        act = sub_layers[0].get("activation", "silu")

        w_block = [0.0] * (total_out * total_in)
        b_block = [0.0] * total_out
        in_off = 0
        out_off = 0
        for l in sub_layers:
            li = int(l["in_dim"])
            lo = int(l["out_dim"])
            lw = [float(x) for x in l["weight"]]
            lb = [float(x) for x in l.get("bias", [0.0] * lo)]
            if len(lw) != lo * li or len(lb) != lo:
                raise ValueError("DDSP branch DenseLayer weight/bias shape mismatch")
            for r in range(lo):
                dst_row = (out_off + r) * total_in + in_off
                src_row = r * li
                w_block[dst_row : dst_row + li] = lw[src_row : src_row + li]
                b_block[out_off + r] = lb[r]
            in_off += li
            out_off += lo

        merged_layers.append(
            {
                "in_dim": total_in,
                "out_dim": total_out,
                "activation": act,
                "weight": w_block,
                "bias": b_block,
            }
        )
    return merged_layers


# ============================================================================
# MFNN-DDSP v1 Encoder / Decoder (matches crates/manifold-pack-neural/src/ddsp.rs)
# ============================================================================


def _write_ddsp_mlp(w: BinWriter, layers: Sequence[Dict[str, Any]]) -> None:
    w.write_u32(len(layers))
    for layer in layers:
        w.write_u32(int(layer["in_dim"]))
        w.write_u32(int(layer["out_dim"]))
        w.write_activation(layer.get("activation", "tanh"))
        w.write_f32_slice(layer["weight"])
        bias = layer.get("bias")
        if bias is None:
            w.write_u8(0)
        else:
            w.write_u8(1)
            w.write_f32_slice(bias)


def encode_mfnn_ddsp(spec: Dict[str, Any]) -> bytes:
    """Encode a DDSP model dict into `MFNN-DDSP` v1 bytes (`MfnnKind::Ddsp = 6`).

    Accepts either unified `in_layers` or IRCAM-style parallel `in_mlps`
    (automatically unaliasing `[mlp]*2` shared references and folding optional
    BatchNorm1d parameters).
    """
    in_layers: List[Dict[str, Any]]
    if "in_mlps" in spec and spec["in_mlps"]:
        in_layers = pack_parallel_mlps_block_diagonal(spec["in_mlps"])
    else:
        in_layers = list(spec.get("in_layers", []))

    # Fold optional BatchNorm1d attached to any dense layer.
    for layer in in_layers:
        if "bn" in layer and layer["bn"] is not None:
            bn = layer["bn"]
            w_f, b_f = fold_batchnorm1d_into_linear(
                layer["weight"],
                layer.get("bias"),
                int(layer["out_dim"]),
                int(layer["in_dim"]),
                bn["weight"],
                bn["bias"],
                bn["running_mean"],
                bn["running_var"],
                float(bn.get("eps", 1e-5)),
            )
            layer["weight"] = w_f
            layer["bias"] = b_f

    in_dim = int(spec["in_dim"])
    n_harmonics = int(spec.get("n_harmonics", 32))
    n_noise_bands = int(spec.get("n_noise_bands", 65))
    noise_bias = float(spec.get("noise_bias", -5.0))
    hop_ms = float(spec.get("hop_ms", 10.0))
    source_sr = float(spec.get("source_sample_rate", 16000.0))

    gru_layers = spec["gru_layers"]
    if not gru_layers:
        raise ValueError("MFNN-DDSP requires at least one GRU layer")

    pytorch_order = bool(spec.get("gru_pytorch_order", False))

    pw = BinWriter()
    pw.write_u32(DDSP_PAYLOAD_VERSION)
    pw.write_u32(in_dim)
    pw.write_u32(n_harmonics)
    pw.write_u32(n_noise_bands)
    pw.write_f32(noise_bias)
    pw.write_f32(hop_ms)
    pw.write_f32(source_sr)

    _write_ddsp_mlp(pw, in_layers)

    pw.write_u32(len(gru_layers))
    for g in gru_layers:
        l_in = int(g["in_dim"])
        h = int(g["hidden_size"])
        w_ih = g["w_ih"]
        w_hh = g["w_hh"]
        b_ih = g["b_ih"]
        b_hh = g["b_hh"]
        if pytorch_order or g.get("pytorch_order", False):
            w_ih = swap_gru_rzn_to_zrn_matrix(w_ih, h, l_in)
            w_hh = swap_gru_rzn_to_zrn_matrix(w_hh, h, h)
            b_ih = swap_gru_rzn_to_zrn_bias(b_ih, h)
            b_hh = swap_gru_rzn_to_zrn_bias(b_hh, h)
        h_init = g.get("h_init", [0.0] * h)
        pw.write_u32(l_in)
        pw.write_u32(h)
        pw.write_f32_slice(w_ih)
        pw.write_f32_slice(w_hh)
        pw.write_f32_slice(b_ih)
        pw.write_f32_slice(b_hh)
        pw.write_f32_slice(h_init)

    head_b = spec["gru_head_bias"]
    pw.write_u32(len(head_b))
    pw.write_f32_slice(spec["gru_head_weight"])
    pw.write_f32_slice(head_b)

    out_layers = list(spec.get("out_layers", []))
    _write_ddsp_mlp(pw, out_layers)

    meta = ModelMetadata(
        name=spec.get("name", "DDSP Export"),
        gear_type="DDSP Voice",
        architecture="MFNN-DDSP v1",
        sample_rate=source_sr,
    )
    return encode_mfnn_blob(KIND_DDSP, meta, pw.to_bytes())


def inspect_mfnn_ddsp(data: bytes) -> Dict[str, Any]:
    """Validate and decode header fields of an `MFNN-DDSP` binary."""
    kind, meta, payload = decode_mfnn_blob(data)
    if kind != KIND_DDSP:
        raise ValueError(f"expected KIND_DDSP ({KIND_DDSP}), got {kind}")
    r = BinReader(payload)
    version = r.read_u32()
    in_dim = r.read_u32()
    n_harmonics = r.read_u32()
    n_noise_bands = r.read_u32()
    noise_bias = r.read_f32()
    hop_ms = r.read_f32()
    source_sr = r.read_f32()
    return {
        "name": meta.name,
        "version": version,
        "in_dim": in_dim,
        "n_harmonics": n_harmonics,
        "n_noise_bands": n_noise_bands,
        "noise_bias": noise_bias,
        "hop_ms": hop_ms,
        "source_sample_rate": source_sr,
        "payload_bytes": len(payload),
    }


# ============================================================================
# MFNN-TCN v1 Encoder / Decoder (matches crates/manifold-pack-neural/src/classifier.rs)
# ============================================================================


def encode_mfnn_tcn(spec: Dict[str, Any]) -> bytes:
    """Encode a 9,367-param `C=48` DS-MicroTCN model into `MFNN-TCN` v1 (`MfnnKind::MicroTcn = 7`).

    Automatically folds any attached BatchNorm1d (`bn`) objects on `stem`,
    `dw`, or `pw` convolutions into their preceding Conv1d weights and biases.
    """
    stem_w = list(spec["stem_weight"])
    stem_b = list(spec.get("stem_bias", [0.0] * TCN_CHANNELS))
    if spec.get("stem_bn") is not None:
        bn = spec["stem_bn"]
        stem_w, stem_b = fold_batchnorm1d_into_conv1d(
            stem_w,
            stem_b,
            TCN_CHANNELS,
            TCN_IN_FEATURES,
            1,
            bn["weight"],
            bn["bias"],
            bn["running_mean"],
            bn["running_var"],
            float(bn.get("eps", 1e-5)),
        )

    blocks = spec["blocks"]
    if len(blocks) != TCN_BLOCKS:
        raise ValueError(f"MFNN-TCN requires {TCN_BLOCKS} blocks, got {len(blocks)}")

    pw = BinWriter()
    pw.write_u32(TCN_PAYLOAD_VERSION)
    pw.write_u32(TCN_IN_FEATURES)
    pw.write_u32(TCN_CHANNELS)
    pw.write_u32(TCN_BLOCKS)
    pw.write_u32(TCN_NUM_CLASSES)
    pw.write_u32(TCN_MORPH_DIMS)

    pw.write_f32_slice(stem_w)
    pw.write_f32_slice(stem_b)

    for idx, blk in enumerate(blocks):
        dil = int(blk.get("dilation", TCN_DILATIONS[idx]))
        k = int(blk.get("kernel_size", TCN_KERNEL))
        if dil != TCN_DILATIONS[idx] or k != TCN_KERNEL:
            raise ValueError(f"block {idx}: expected (d={TCN_DILATIONS[idx]}, k={TCN_KERNEL})")

        dw_w = list(blk["dw_weight"])
        dw_b = list(blk.get("dw_bias", [0.0] * TCN_CHANNELS))
        if blk.get("dw_bn") is not None:
            bn = blk["dw_bn"]
            dw_w, dw_b = fold_batchnorm1d_into_conv1d(
                dw_w,
                dw_b,
                TCN_CHANNELS,
                1,
                TCN_KERNEL,
                bn["weight"],
                bn["bias"],
                bn["running_mean"],
                bn["running_var"],
                float(bn.get("eps", 1e-5)),
            )

        pw_w = list(blk["pw_weight"])
        pw_b = list(blk.get("pw_bias", [0.0] * TCN_CHANNELS))
        if blk.get("pw_bn") is not None:
            bn = blk["pw_bn"]
            pw_w, pw_b = fold_batchnorm1d_into_conv1d(
                pw_w,
                pw_b,
                TCN_CHANNELS,
                TCN_CHANNELS,
                1,
                bn["weight"],
                bn["bias"],
                bn["running_mean"],
                bn["running_var"],
                float(bn.get("eps", 1e-5)),
            )

        pw.write_u32(dil)
        pw.write_u32(k)
        pw.write_f32_slice(dw_w)
        pw.write_f32_slice(dw_b)
        pw.write_f32_slice(pw_w)
        pw.write_f32_slice(pw_b)

    pw.write_f32_slice(spec["class_weight"])
    pw.write_f32_slice(spec["class_bias"])
    pw.write_f32_slice(spec["morph_weight"])
    pw.write_f32_slice(spec["morph_bias"])

    meta = ModelMetadata(
        name=spec.get("name", "DS-MicroTCN Export"),
        gear_type="Neural Classifier",
        architecture="MFNN-TCN v1 (C=48, 9367p)",
        sample_rate=float(spec.get("sample_rate", 48000.0)),
    )
    return encode_mfnn_blob(KIND_MICRO_TCN, meta, pw.to_bytes())


def inspect_mfnn_tcn(data: bytes) -> Dict[str, Any]:
    """Validate and count exact parameters of an `MFNN-TCN` binary."""
    kind, meta, payload = decode_mfnn_blob(data)
    if kind != KIND_MICRO_TCN:
        raise ValueError(f"expected KIND_MICRO_TCN ({KIND_MICRO_TCN}), got {kind}")
    r = BinReader(payload)
    version = r.read_u32()
    in_f = r.read_u32()
    ch = r.read_u32()
    n_blk = r.read_u32()
    n_cls = r.read_u32()
    n_morph = r.read_u32()

    total_params = 0
    total_params += len(r.read_f32_list()) + len(r.read_f32_list())
    for _ in range(n_blk):
        _dil = r.read_u32()
        _k = r.read_u32()
        total_params += len(r.read_f32_list()) + len(r.read_f32_list())
        total_params += len(r.read_f32_list()) + len(r.read_f32_list())
    total_params += len(r.read_f32_list()) + len(r.read_f32_list())
    total_params += len(r.read_f32_list()) + len(r.read_f32_list())
    if r.remaining():
        raise ValueError("trailing bytes in MFNN-TCN payload")
    return {
        "name": meta.name,
        "version": version,
        "shape": (in_f, ch, n_blk, n_cls, n_morph),
        "param_count": total_params,
    }


# ============================================================================
# NAM / AIDA-X / Proteus JSON -> MFNN v1 Converter
# ============================================================================


def _flatten_tensor(val: Any) -> Tuple[List[float], Optional[Tuple[int, int]]]:
    if not isinstance(val, list):
        raise ValueError("expected JSON list for tensor")
    if not val:
        return ([], (0, 0))
    if isinstance(val[0], list):
        rows = len(val)
        cols = len(val[0])
        out: List[float] = []
        for row in val:
            if len(row) != cols:
                raise ValueError("jagged 2D JSON tensor")
            out.extend(float(x) for x in row)
        return (out, (rows, cols))
    return ([float(x) for x in val], None)


def _transpose_2d(src: Sequence[float], rows: int, cols: int) -> List[float]:
    dst = [0.0] * (rows * cols)
    for r in range(rows):
        for c in range(cols):
            dst[c * rows + r] = float(src[r * cols + c])
    return dst


def _convert_nam_json(doc: Dict[str, Any]) -> bytes:
    arch = doc["architecture"]
    cfg = doc["config"]
    weights = [float(x) for x in doc["weights"]]
    pos = 0

    def take(n: int) -> List[float]:
        nonlocal pos
        end = pos + n
        if end > len(weights):
            raise ValueError(f"NAM weights exhausted: need {end}, have {len(weights)}")
        chunk = weights[pos:end]
        pos = end
        return chunk

    m_in = doc.get("metadata") or {}
    meta = ModelMetadata(
        name=m_in.get("name"),
        gear_type=m_in.get("gear_type"),
        architecture=arch,
        sample_rate=doc.get("sample_rate", m_in.get("sample_rate")),
        input_level_dbu=m_in.get("input_level_dbu"),
        output_level_dbu=m_in.get("output_level_dbu"),
        loudness=m_in.get("loudness"),
        gain=m_in.get("gain"),
    )

    w = BinWriter()
    w.write_bytes(MFNN_MAGIC)

    if arch == "Linear":
        rf = int(cfg["receptive_field"])
        has_bias = bool(cfg.get("bias", False))
        fw = take(rf)
        fb = take(1) if has_bias else None
        if pos != len(weights):
            raise ValueError("unused weights in NAM Linear")
        w.write_u8(KIND_LINEAR)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_u32(1)
        w.write_u32(1)
        w.write_u32(rf)
        w.write_f32_slice(fw)
        w.write_bool(fb is not None)
        if fb is not None:
            w.write_f32_slice(fb)
        return w.to_bytes()

    if arch == "LSTM":
        num_layers = int(cfg["num_layers"])
        input_size = int(cfg["input_size"])
        hidden_size = int(cfg["hidden_size"])
        output_size = int(cfg.get("output_size", 1))
        w.write_u8(KIND_LSTM)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_bool(False)  # residual_skip
        w.write_u32(num_layers)
        for l in range(num_layers):
            l_in = input_size if l == 0 else hidden_size
            w_comb = take(4 * hidden_size * (l_in + hidden_size))
            bias = take(4 * hidden_size)
            h_init = take(hidden_size)
            c_init = take(hidden_size)
            w.write_u32(l_in)
            w.write_u32(hidden_size)
            w.write_f32_slice(w_comb)
            w.write_f32_slice(bias)
            w.write_f32_slice(h_init)
            w.write_f32_slice(c_init)
        head_w = take(output_size * hidden_size)
        head_b = take(output_size)
        if pos != len(weights):
            raise ValueError("unused weights in NAM LSTM")
        w.write_f32_slice(head_w)
        w.write_f32_slice(head_b)
        return w.to_bytes()

    if arch == "WaveNet":
        # Parse all arrays first so trailing head_scale is available for MFNN header order.
        cond_dsp_bytes: Optional[bytes] = None
        if cfg.get("condition_dsp") is not None:
            cond_dsp_bytes = _convert_nam_json(cfg["condition_dsp"])

        def parse_film(obj: Dict[str, Any], key: str, alt: str) -> Tuple[bool, bool, int]:
            v = obj.get(key, obj.get(alt))
            if v is None:
                return (False, True, 1)
            if isinstance(v, bool):
                return (v, True, 1)
            return (bool(v.get("active", True)), bool(v.get("shift", True)), int(v.get("groups", 1)))

        def take_film(spec: Tuple[bool, bool, int], cond_d: int, in_d: int) -> Optional[Dict[str, Any]]:
            active, shift, groups = spec
            if not active:
                return None
            out_d = 2 * in_d if shift else in_d
            fw = take(out_d * (cond_d // groups))
            fb = take(out_d)
            return {
                "cond_dim": cond_d,
                "input_dim": in_d,
                "shift": shift,
                "groups": groups,
                "weights": fw,
                "bias": fb,
            }

        parsed_arrays: List[Dict[str, Any]] = []
        for arr in cfg["layers"]:
            input_size = int(arr.get("input_size", 1))
            condition_size = int(arr.get("condition_size", 1))
            head_size = int(arr["head_size"])
            channels = int(arr["channels"])
            bottleneck = int(arr.get("bottleneck", channels))
            dilations = [int(d) for d in arr["dilations"]]
            n_layers = len(dilations)
            kernel_sizes = (
                [int(k) for k in arr["kernel_sizes"]]
                if "kernel_sizes" in arr
                else [int(arr["kernel_size"])] * n_layers
            )
            g_in = int(arr.get("groups_input", 1))
            g_mix = int(arr.get("groups_input_mixin", 1))
            g_1x1_def = int(arr.get("groups_1x1", 1))
            head_bias = bool(arr.get("head_bias", False))

            l1_cfg = arr.get("layer1x1")
            if isinstance(l1_cfg, dict):
                l1_active = bool(l1_cfg.get("active", True))
                l1_groups = int(l1_cfg.get("groups", g_1x1_def))
            else:
                l1_active = True
                l1_groups = g_1x1_def

            h1_cfg = arr.get("head1x1")
            if isinstance(h1_cfg, dict):
                h1_active = bool(h1_cfg.get("active", False))
                h1_out = int(h1_cfg.get("out_channels", bottleneck))
                h1_groups = int(h1_cfg.get("groups", 1))
            else:
                h1_active = False
                h1_out = bottleneck
                h1_groups = 1
            head_in_ch = h1_out if h1_active else bottleneck

            primary_acts = (
                list(arr["activations"])
                if "activations" in arr
                else [arr.get("activation", "Tanh")] * n_layers
            )
            if "secondary_activations" in arr:
                secondary_acts = list(arr["secondary_activations"])
            elif arr.get("secondary_activation") is not None:
                secondary_acts = [arr["secondary_activation"]] * n_layers
            else:
                secondary_acts = ["Sigmoid"] * n_layers

            if "gating_mode" in arr and arr["gating_mode"] is not None:
                gating_tag = str(arr["gating_mode"]).strip().lower()
            elif arr.get("gated", False):
                gating_tag = "gated"
            else:
                gating_tag = "none"

            f_specs = [
                parse_film(arr, "conv_pre_film", "conv_pre_film_params"),
                parse_film(arr, "conv_post_film", "conv_post_film_params"),
                parse_film(arr, "input_mixin_pre_film", "input_mixin_pre_film_params"),
                parse_film(arr, "input_mixin_post_film", "input_mixin_post_film_params"),
                parse_film(arr, "activation_pre_film", "activation_pre_film_params"),
                parse_film(arr, "activation_post_film", "activation_post_film_params"),
                parse_film(arr, "layer1x1_post_film", "layer1x1_post_film_params"),
                parse_film(arr, "head1x1_post_film", "head1x1_post_film_params"),
            ]

            rechannel_w = take(channels * input_size)
            layers_out: List[Dict[str, Any]] = []
            for i in range(n_layers):
                conv_out = 2 * bottleneck if gating_tag != "none" else bottleneck
                conv_w = take(conv_out * (channels // g_in) * kernel_sizes[i])
                conv_b = take(conv_out)
                mixin_w = take(conv_out * (condition_size // g_mix))
                l1 = None
                if l1_active:
                    l1 = (bottleneck, channels, l1_groups, take(channels * (bottleneck // l1_groups)), take(channels))
                h1 = None
                if h1_active:
                    h1 = (bottleneck, h1_out, h1_groups, take(h1_out * (bottleneck // h1_groups)), take(h1_out))
                films = [
                    take_film(f_specs[0], condition_size, channels),
                    take_film(f_specs[1], condition_size, conv_out),
                    take_film(f_specs[2], condition_size, condition_size),
                    take_film(f_specs[3], condition_size, conv_out),
                    take_film(f_specs[4], condition_size, conv_out),
                    take_film(f_specs[5], condition_size, bottleneck),
                    take_film(f_specs[6], condition_size, channels),
                    take_film(f_specs[7], condition_size, head_in_ch),
                ]
                layers_out.append(
                    {
                        "act": primary_acts[i],
                        "sec_act": secondary_acts[i],
                        "gating_mode": gating_tag,
                        "conv": (channels, conv_out, kernel_sizes[i], dilations[i], g_in, conv_w, conv_b),
                        "mixin": (condition_size, conv_out, g_mix, mixin_w),
                        "layer1x1": l1,
                        "head1x1": h1,
                        "films": films,
                    }
                )
            hr_w = take(head_size * head_in_ch)
            hr_b = take(head_size) if head_bias else None
            parsed_arrays.append(
                {
                    "input_size": input_size,
                    "condition_size": condition_size,
                    "head_size": head_size,
                    "channels": channels,
                    "bottleneck": bottleneck,
                    "head_bias": head_bias,
                    "rechannel": (input_size, channels, 1, rechannel_w),
                    "layers": layers_out,
                    "head_rechannel": (head_in_ch, head_size, 1, hr_w, hr_b),
                }
            )

        post_head = None
        if cfg.get("head") is not None:
            h_obj = cfg["head"]
            in_c = int(h_obj.get("in_channels", parsed_arrays[-1]["head_size"]))
            mid_c = int(h_obj.get("channels", in_c))
            out_c = int(h_obj.get("out_channels", 1))
            h_act = h_obj.get("activation", "ReLU")
            ks = [int(k) for k in h_obj["kernel_sizes"]]
            post_head = []
            cur_in = in_c
            for idx, k in enumerate(ks):
                cur_out = out_c if idx + 1 == len(ks) else mid_c
                post_head.append((h_act, cur_in, cur_out, k, take(cur_out * cur_in * k), take(cur_out)))
                cur_in = cur_out

        head_scale = take(1)[0]
        if pos != len(weights):
            raise ValueError(f"unused weights in NAM WaveNet: consumed {pos}/{len(weights)}")

        w.write_u8(KIND_WAVENET)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_f32(head_scale)
        if cond_dsp_bytes is not None:
            w.write_bool(True)
            w.write_u32(len(cond_dsp_bytes))
            w.write_bytes(cond_dsp_bytes)
        else:
            w.write_bool(False)
        w.write_u32(len(parsed_arrays))
        for arr in parsed_arrays:
            w.write_u32(arr["input_size"])
            w.write_u32(arr["condition_size"])
            w.write_u32(arr["head_size"])
            w.write_u32(arr["channels"])
            w.write_u32(arr["bottleneck"])
            w.write_bool(arr["head_bias"])
            rc = arr["rechannel"]
            w.write_conv1x1(rc[0], rc[1], rc[2], rc[3], None)
            w.write_u32(len(arr["layers"]))
            for l in arr["layers"]:
                w.write_activation(l["act"])
                w.write_gating_mode(l["gating_mode"], l["act"], l["sec_act"])
                c = l["conv"]
                w.write_conv1d(c[0], c[1], c[2], c[3], c[4], c[5], c[6])
                mx = l["mixin"]
                w.write_conv1x1(mx[0], mx[1], mx[2], mx[3], None)
                if l["layer1x1"] is not None:
                    w.write_bool(True)
                    l1 = l["layer1x1"]
                    w.write_conv1x1(l1[0], l1[1], l1[2], l1[3], l1[4])
                else:
                    w.write_bool(False)
                if l["head1x1"] is not None:
                    w.write_bool(True)
                    h1 = l["head1x1"]
                    w.write_conv1x1(h1[0], h1[1], h1[2], h1[3], h1[4])
                else:
                    w.write_bool(False)
                for film in l["films"]:
                    if film is None:
                        w.write_bool(False)
                    else:
                        w.write_bool(True)
                        w.write_u32(film["cond_dim"])
                        w.write_u32(film["input_dim"])
                        w.write_bool(film["shift"])
                        w.write_u32(film["groups"])
                        w.write_f32_slice(film["weights"])
                        w.write_f32_slice(film["bias"])
            hr = arr["head_rechannel"]
            w.write_conv1x1(hr[0], hr[1], hr[2], hr[3], hr[4])
        if post_head is not None:
            w.write_bool(True)
            w.write_u32(len(post_head))
            for h_act, ci, co, k, hw, hb in post_head:
                w.write_activation(h_act)
                w.write_conv1d(ci, co, k, 1, 1, hw, hb)
        else:
            w.write_bool(False)
        return w.to_bytes()

    raise ValueError(f"unsupported NAM architecture '{arch}'")


def _convert_aidax_json(doc: Dict[str, Any]) -> bytes:
    layers = doc["layers"]
    residual_skip = bool(doc.get("in_skip", False))
    m_in = doc.get("metadata") or {}
    meta = ModelMetadata(
        name=m_in.get("name"),
        gear_type=m_in.get("gear_type"),
        sample_rate=doc.get("sample_rate", m_in.get("sample_rate", 48000.0)),
        gain=m_in.get("gain"),
    )
    first_type = str(layers[0]["type"]).lower()

    w = BinWriter()
    w.write_bytes(MFNN_MAGIC)

    if first_type == "gru":
        meta.architecture = "AIDA-X GRU"
        gru_layers = []
        head = None
        for l in layers:
            lt = str(l["type"]).lower()
            if lt == "gru":
                k_flat, k_shape = _flatten_tensor(l["weights"][0])
                rk_flat, rk_shape = _flatten_tensor(l["weights"][1])
                b_flat, b_shape = _flatten_tensor(l["weights"][2])
                assert rk_shape is not None and k_shape is not None
                h = rk_shape[0]
                in_d = k_shape[0]
                gates = 3 * h
                w_ih = _transpose_2d(k_flat, in_d, gates)
                w_hh = _transpose_2d(rk_flat, h, gates)
                if b_shape == (2, gates) or len(b_flat) == 2 * gates:
                    b_ih, b_hh = b_flat[:gates], b_flat[gates : 2 * gates]
                else:
                    b_ih, b_hh = b_flat, [0.0] * gates
                gru_layers.append((in_d, h, w_ih, w_hh, b_ih, b_hh))
            elif lt == "dense":
                k_flat, k_shape = _flatten_tensor(l["weights"][0])
                assert k_shape is not None
                in_d, out_d = k_shape
                hw = _transpose_2d(k_flat, in_d, out_d)
                hb = _flatten_tensor(l["weights"][1])[0] if len(l["weights"]) >= 2 else [0.0] * out_d
                head = (hw, hb)
        if head is None:
            last_h = gru_layers[-1][1]
            eye = [1.0 if r == c else 0.0 for r in range(last_h) for c in range(last_h)]
            head = (eye, [0.0] * last_h)
        w.write_u8(KIND_GRU)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_bool(residual_skip)
        w.write_u32(len(gru_layers))
        for in_d, h, w_ih, w_hh, b_ih, b_hh in gru_layers:
            w.write_u32(in_d)
            w.write_u32(h)
            w.write_f32_slice(w_ih)
            w.write_f32_slice(w_hh)
            w.write_f32_slice(b_ih)
            w.write_f32_slice(b_hh)
            w.write_f32_slice([0.0] * h)
        w.write_f32_slice(head[0])
        w.write_f32_slice(head[1])
        return w.to_bytes()

    if first_type == "dense":
        meta.architecture = "AIDA-X MLP"
        w.write_u8(KIND_MLP)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_bool(residual_skip)
        w.write_u32(len(layers))
        for l in layers:
            k_flat, k_shape = _flatten_tensor(l["weights"][0])
            assert k_shape is not None
            in_d, out_d = k_shape
            hw = _transpose_2d(k_flat, in_d, out_d)
            hb = _flatten_tensor(l["weights"][1])[0] if len(l["weights"]) >= 2 else None
            w.write_u32(in_d)
            w.write_u32(out_d)
            w.write_activation(l.get("activation", "identity"))
            w.write_f32_slice(hw)
            w.write_bool(hb is not None)
            if hb is not None:
                w.write_f32_slice(hb)
        return w.to_bytes()

    raise ValueError(f"unsupported AIDA-X first layer '{first_type}'")


def _convert_proteus_json(doc: Dict[str, Any]) -> bytes:
    md = doc["model_data"]
    sd = doc["state_dict"]
    unit = str(md.get("unit_type", "LSTM")).upper()
    hidden = int(md["hidden_size"])
    in_size = int(md.get("input_size", 1))
    num_layers = int(md.get("num_layers", 1))
    meta = ModelMetadata(
        name=md.get("name"),
        architecture=f"Proteus {unit}",
        sample_rate=float(doc.get("sample_rate", md.get("sample_rate", 44100.0))),
    )
    lin_w, _ = _flatten_tensor(sd["lin.weight"])
    lin_b, _ = _flatten_tensor(sd["lin.bias"])

    w = BinWriter()
    w.write_bytes(MFNN_MAGIC)

    if unit == "GRU":
        w.write_u8(KIND_GRU)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_bool(True)  # Proteus always has residual skip
        w.write_u32(num_layers)
        for l in range(num_layers):
            l_in = in_size if l == 0 else hidden
            w_ih = swap_gru_rzn_to_zrn_matrix(_flatten_tensor(sd[f"rec.weight_ih_l{l}"])[0], hidden, l_in)
            w_hh = swap_gru_rzn_to_zrn_matrix(_flatten_tensor(sd[f"rec.weight_hh_l{l}"])[0], hidden, hidden)
            b_ih = swap_gru_rzn_to_zrn_bias(_flatten_tensor(sd[f"rec.bias_ih_l{l}"])[0], hidden)
            b_hh = swap_gru_rzn_to_zrn_bias(_flatten_tensor(sd[f"rec.bias_hh_l{l}"])[0], hidden)
            w.write_u32(l_in)
            w.write_u32(hidden)
            w.write_f32_slice(w_ih)
            w.write_f32_slice(w_hh)
            w.write_f32_slice(b_ih)
            w.write_f32_slice(b_hh)
            w.write_f32_slice([0.0] * hidden)
        w.write_f32_slice(lin_w)
        w.write_f32_slice(lin_b)
        return w.to_bytes()

    if unit == "LSTM":
        w.write_u8(KIND_LSTM)
        w.write_u8(0)
        w.write_u16(0)
        w.write_metadata(meta)
        w.write_bool(True)
        w.write_u32(num_layers)
        for l in range(num_layers):
            l_in = in_size if l == 0 else hidden
            w_ih, _ = _flatten_tensor(sd[f"rec.weight_ih_l{l}"])
            w_hh, _ = _flatten_tensor(sd[f"rec.weight_hh_l{l}"])
            b_ih, _ = _flatten_tensor(sd[f"rec.bias_ih_l{l}"])
            b_hh, _ = _flatten_tensor(sd[f"rec.bias_hh_l{l}"])
            # Combine w_ih [4H, l_in] and w_hh [4H, H] row-wise into [4H, l_in + H].
            w_comb: List[float] = []
            for r in range(4 * hidden):
                w_comb.extend(w_ih[r * l_in : (r + 1) * l_in])
                w_comb.extend(w_hh[r * hidden : (r + 1) * hidden])
            bias = [a + b for a, b in zip(b_ih, b_hh)]
            w.write_u32(l_in)
            w.write_u32(hidden)
            w.write_f32_slice(w_comb)
            w.write_f32_slice(bias)
            w.write_f32_slice([0.0] * hidden)
            w.write_f32_slice([0.0] * hidden)
        w.write_f32_slice(lin_w)
        w.write_f32_slice(lin_b)
        return w.to_bytes()

    raise ValueError(f"unsupported Proteus unit_type '{unit}'")


def convert_json_to_mfnn(doc: Dict[str, Any]) -> bytes:
    """Auto-detect NAM, AIDA-X, or GuitarML Proteus JSON and convert to `MFNN` v1."""
    if "architecture" in doc and "config" in doc and "weights" in doc:
        return _convert_nam_json(doc)
    if "model_data" in doc and "state_dict" in doc:
        return _convert_proteus_json(doc)
    if "layers" in doc:
        return _convert_aidax_json(doc)
    raise ValueError("unrecognized JSON model format (expected NAM, AIDA-X, or Proteus)")


# ============================================================================
# Demo Model Generators (Pure Python / Optional NumPy)
# ============================================================================


def build_demo_mlp_mfnn() -> bytes:
    """Build a small valid `MFNN` MLP waveshaper binary (1 -> 8 -> 1)."""
    w = BinWriter()
    w.write_bytes(MFNN_MAGIC)
    w.write_u8(KIND_MLP)
    w.write_u8(0)
    w.write_u16(0)
    w.write_metadata(
        ModelMetadata(
            name="Demo MLP Waveshaper",
            gear_type="Waveshaper",
            architecture="MLP",
            sample_rate=48000.0,
        )
    )
    w.write_bool(True)  # residual skip
    w.write_u32(2)
    # Layer 0: 1 -> 8 Tanh
    w.write_u32(1)
    w.write_u32(8)
    w.write_activation("tanh")
    w.write_f32_slice([0.25 * (i + 1) for i in range(8)])
    w.write_bool(True)
    w.write_f32_slice([0.0] * 8)
    # Layer 1: 8 -> 1 Identity
    w.write_u32(8)
    w.write_u32(1)
    w.write_activation("identity")
    w.write_f32_slice([0.05] * 8)
    w.write_bool(True)
    w.write_f32_slice([0.0])
    return w.to_bytes()


def build_demo_ddsp_mfnn() -> bytes:
    """Build a small valid `MFNN-DDSP` binary (using IRCAM-style parallel `[mlp]*2`)."""
    h = 8
    out_dim = 1 + 32 + 65
    shared_mlp = {
        "layers": [
            {
                "in_dim": 1,
                "out_dim": 4,
                "activation": "silu",
                "weight": [0.5, -0.4, 0.8, 0.3],
                "bias": [0.0, 0.1, -0.1, 0.05],
            }
        ]
    }
    # Deliberately alias `[shared_mlp] * 2` to exercise IRCAM unaliasing!
    spec = {
        "name": "Demo DDSP Voice",
        "in_dim": 2,
        "n_harmonics": 32,
        "n_noise_bands": 65,
        "noise_bias": -5.0,
        "hop_ms": 10.0,
        "source_sample_rate": 16000.0,
        "in_mlps": [shared_mlp] * 2,
        "gru_pytorch_order": True,
        "gru_layers": [
            {
                "in_dim": 8,
                "hidden_size": h,
                "w_ih": [0.05 * ((i % 7) - 3) for i in range(3 * h * 8)],
                "w_hh": [0.02 * ((i % 5) - 2) for i in range(3 * h * h)],
                "b_ih": [0.0] * (3 * h),
                "b_hh": [0.0] * (3 * h),
                "h_init": [0.0] * h,
            }
        ],
        "gru_head_weight": [0.03 * ((i % 9) - 4) for i in range(out_dim * h)],
        "gru_head_bias": [0.2] + [-0.15 * k for k in range(32)] + [1.5] * 65,
    }
    return encode_mfnn_ddsp(spec)


def build_demo_tcn_mfnn() -> bytes:
    """Build a valid 9,367-parameter `C=48` `MFNN-TCN` binary with folded BatchNorm1d."""
    stem_w = [0.0] * (TCN_CHANNELS * TCN_IN_FEATURES)
    for i in range(TCN_IN_FEATURES):
        stem_w[i * TCN_IN_FEATURES + i] = 1.0

    blocks = []
    for dil in TCN_DILATIONS:
        dw_w = []
        for _ in range(TCN_CHANNELS):
            dw_w.extend([0.1, 0.2, 0.7])
        pw_w = [0.0] * (TCN_CHANNELS * TCN_CHANNELS)
        for c in range(TCN_CHANNELS):
            pw_w[c * TCN_CHANNELS + c] = 0.1
        blocks.append(
            {
                "dilation": dil,
                "kernel_size": TCN_KERNEL,
                "dw_weight": dw_w,
                "dw_bias": [0.0] * TCN_CHANNELS,
                "dw_bn": {
                    "weight": [1.0] * TCN_CHANNELS,
                    "bias": [0.0] * TCN_CHANNELS,
                    "running_mean": [0.0] * TCN_CHANNELS,
                    "running_var": [1.0] * TCN_CHANNELS,
                    "eps": 1e-5,
                },
                "pw_weight": pw_w,
                "pw_bias": [0.0] * TCN_CHANNELS,
            }
        )

    spec = {
        "name": "Demo DS-MicroTCN",
        "sample_rate": 48000.0,
        "stem_weight": stem_w,
        "stem_bias": [0.0] * TCN_CHANNELS,
        "blocks": blocks,
        "class_weight": [0.01 * ((i % 7) - 3) for i in range(TCN_NUM_CLASSES * TCN_CHANNELS)],
        "class_bias": [0.5, -0.2, -0.2, -0.2, -0.2],
        "morph_weight": [0.02 * ((i % 5) - 2) for i in range(TCN_MORPH_DIMS * TCN_CHANNELS)],
        "morph_bias": [0.0, 0.0],
    }
    return encode_mfnn_tcn(spec)


# ============================================================================
# Self-Test Suite
# ============================================================================


def run_self_test() -> None:
    # 1. BatchNorm1D folding numerical parity (< 1e-6).
    out_c, in_c, k = 3, 2, 3
    w = [0.3, -0.2, 0.5, 0.1, 0.4, -0.6, -0.3, 0.7, 0.2, -0.5, 0.1, 0.8, 0.4, 0.2, -0.1, 0.6, -0.3, 0.2]
    b = [0.1, -0.2, 0.05]
    gamma = [1.3, 0.7, 2.1]
    beta = [-0.4, 0.25, 0.9]
    mean = [0.2, -0.3, 0.5]
    var = [0.8, 1.4, 0.35]
    eps = 1e-5
    wf, bf = fold_batchnorm1d_into_conv1d(w, b, out_c, in_c, k, gamma, beta, mean, var, eps)
    # Test on an input patch of shape (in_c, k).
    x = [0.7, -0.4, 0.9, -0.2, 0.5, 0.3]
    for o in range(out_c):
        raw = b[o] + sum(w[o * 6 + j] * x[j] for j in range(6))
        y_bn = gamma[o] * (raw - mean[o]) / math.sqrt(var[o] + eps) + beta[o]
        y_folded = bf[o] + sum(wf[o * 6 + j] * x[j] for j in range(6))
        assert abs(y_bn - y_folded) < 1e-6, f"BN fold mismatch: {y_bn} vs {y_folded}"

    # 2. IRCAM ddsp_pytorch `[mlp]*2` shared-weight unaliasing.
    shared = {"layers": [{"in_dim": 1, "out_dim": 2, "weight": [1.0, 2.0], "bias": [0.0, 0.0]}]}
    aliased = [shared] * 2
    unaliased, was_aliased = unalias_ircam_ddsp_mlps(aliased)
    assert was_aliased, "expected IRCAM [mlp]*2 aliasing to be detected"
    assert unaliased[0] is not unaliased[1]
    assert unaliased[0]["layers"][0]["weight"] is not unaliased[1]["layers"][0]["weight"]
    unaliased[0]["layers"][0]["weight"][0] = 99.0
    assert unaliased[1]["layers"][0]["weight"][0] == 1.0

    # 3. Demo MLP, MFNN-DDSP, MFNN-TCN encoding and structural validation.
    mlp_bytes = build_demo_mlp_mfnn()
    assert mlp_bytes[:8] == MFNN_MAGIC and mlp_bytes[8] == KIND_MLP

    ddsp_bytes = build_demo_ddsp_mfnn()
    ddsp_info = inspect_mfnn_ddsp(ddsp_bytes)
    assert ddsp_info["version"] == 1
    assert ddsp_info["in_dim"] == 2
    assert ddsp_info["n_harmonics"] == 32
    assert ddsp_info["n_noise_bands"] == 65
    assert abs(ddsp_info["noise_bias"] - (-5.0)) < 1e-6

    tcn_bytes = build_demo_tcn_mfnn()
    tcn_info = inspect_mfnn_tcn(tcn_bytes)
    assert tcn_info["shape"] == (28, 48, 3, 5, 2)
    assert tcn_info["param_count"] == TCN_EXACT_PARAM_COUNT

    # 4. NAM Linear, AIDA-X GRU, and Proteus GRU JSON -> MFNN conversions.
    nam_lin = {
        "version": "0.5.4",
        "architecture": "Linear",
        "config": {"receptive_field": 4, "bias": True},
        "weights": [0.5, 0.25, 0.125, 0.0625, 0.01],
    }
    nam_mfnn = convert_json_to_mfnn(nam_lin)
    assert nam_mfnn[:8] == MFNN_MAGIC and nam_mfnn[8] == KIND_LINEAR

    aidax_gru = {
        "in_skip": True,
        "layers": [
            {
                "type": "gru",
                "weights": [
                    [[0.1] * 6],
                    [[0.05] * 6, [0.05] * 6],
                    [[0.0] * 6, [0.0] * 6],
                ],
            },
            {"type": "dense", "weights": [[[0.5], [0.5]], [0.0]]},
        ],
    }
    aidax_mfnn = convert_json_to_mfnn(aidax_gru)
    assert aidax_mfnn[:8] == MFNN_MAGIC and aidax_mfnn[8] == KIND_GRU

    proteus_gru = {
        "model_data": {"unit_type": "GRU", "hidden_size": 2, "input_size": 1, "num_layers": 1},
        "state_dict": {
            "rec.weight_ih_l0": [[0.1]] * 6,
            "rec.weight_hh_l0": [[0.05, 0.05]] * 6,
            "rec.bias_ih_l0": [0.0] * 6,
            "rec.bias_hh_l0": [0.0] * 6,
            "lin.weight": [[0.5, 0.5]],
            "lin.bias": [0.0],
        },
    }
    proteus_mfnn = convert_json_to_mfnn(proteus_gru)
    assert proteus_mfnn[:8] == MFNN_MAGIC and proteus_mfnn[8] == KIND_GRU

    print(
        f"export_mfnn.py self-test OK "
        f"(BN1D fold <1e-6, IRCAM [mlp]*2 unaliased, "
        f"MLP={len(mlp_bytes)}B, DDSP={len(ddsp_bytes)}B, "
        f"TCN={len(tcn_bytes)}B [{tcn_info['param_count']} params], "
        f"NAM/AIDA-X/Proteus OK)"
    )


def _load_checkpoint_dict(path: Path) -> Dict[str, Any]:
    if path.suffix.lower() == ".json":
        with path.open("r", encoding="utf-8") as f:
            return json.load(f)
    try:
        import torch  # type: ignore
    except ImportError as exc:
        raise RuntimeError(
            "PyTorch (`torch`) is required to read `.pt`/`.pth` checkpoints; "
            "pass a `.json` checkpoint or install PyTorch."
        ) from exc
    ckpt = torch.load(str(path), map_location="cpu", weights_only=True)
    if isinstance(ckpt, dict):
        return {
            k: (v.detach().cpu().tolist() if hasattr(v, "detach") else v)
            for k, v in ckpt.items()
        }
    raise ValueError("unsupported PyTorch checkpoint container")


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Manifold MFNN v1 neural audio exporter")
    parser.add_argument("--self-test", action="store_true", help="Run built-in verification suite")
    parser.add_argument("--demo", action="store_true", help="Write demo MFNN/DDSP/TCN binaries")
    parser.add_argument("--out-dir", type=Path, default=Path("mfnn_demo"), help="Output dir for --demo")

    sub = parser.add_subparsers(dest="cmd")
    p_json = sub.add_parser("convert-json", help="Convert NAM / AIDA-X / Proteus JSON to MFNN")
    p_json.add_argument("input", type=Path)
    p_json.add_argument("output", type=Path)

    p_ddsp = sub.add_parser("export-ddsp", help="Export DDSP checkpoint to MFNN-DDSP")
    p_ddsp.add_argument("input", type=Path)
    p_ddsp.add_argument("output", type=Path)

    p_tcn = sub.add_parser("export-tcn", help="Export DS-MicroTCN checkpoint to MFNN-TCN")
    p_tcn.add_argument("input", type=Path)
    p_tcn.add_argument("output", type=Path)

    args = parser.parse_args(argv)

    if args.self_test:
        run_self_test()
        return 0

    if args.demo:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        (args.out_dir / "demo_mlp.mfnn").write_bytes(build_demo_mlp_mfnn())
        (args.out_dir / "demo_ddsp.mfnn").write_bytes(build_demo_ddsp_mfnn())
        (args.out_dir / "demo_tcn.mfnn").write_bytes(build_demo_tcn_mfnn())
        print(f"Wrote demo MFNN binaries to {args.out_dir}")
        return 0

    if args.cmd == "convert-json":
        with args.input.open("r", encoding="utf-8") as f:
            doc = json.load(f)
        out_bytes = convert_json_to_mfnn(doc)
        args.output.write_bytes(out_bytes)
        print(f"Wrote {args.output} ({len(out_bytes)} bytes)")
        return 0

    if args.cmd == "export-ddsp":
        spec = _load_checkpoint_dict(args.input)
        out_bytes = encode_mfnn_ddsp(spec)
        args.output.write_bytes(out_bytes)
        print(f"Wrote {args.output} ({len(out_bytes)} bytes)")
        return 0

    if args.cmd == "export-tcn":
        spec = _load_checkpoint_dict(args.input)
        out_bytes = encode_mfnn_tcn(spec)
        args.output.write_bytes(out_bytes)
        print(f"Wrote {args.output} ({len(out_bytes)} bytes)")
        return 0

    parser.print_help()
    return 1


if __name__ == "__main__":
    sys.exit(main())
