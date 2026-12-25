"""Extract the installed MIT KEMAR normal pinna set in memory. No files written.
Measurements by Bill Gardner and Keith Martin, MIT Media Laboratory, 1994.
ABI reference https://github.com/hoene/libmysofa/blob/main/src/hrtf/mysofa.h
"""
import ctypes as c
import math
import sys
import struct
import os
import stat

MY = c.CDLL("libmysofa.so.1")

class Array(c.Structure):
    _fields_ = [('data', c.POINTER(c.c_float)), ('count', c.c_uint), ('attr', c.c_void_p)]

    def values(self):
        return self.data[:self.count]

    def unit(self):
        return MY.mysofa_getAttribute(self.attr,b'Units')

class Set(c.Structure):
    _fields_ = [(k,c.c_uint) for k in 'ICRENM'] + [
        (k,Array) for k in ['listener','receivers','sources','emitter','up','view','ir','rate','delay']
    ] + [('attr',c.c_void_p)]

MY.mysofa_load.argtypes = (c.c_char_p, c.POINTER(c.c_int))
MY.mysofa_load.restype = c.POINTER(Set)
MY.mysofa_getAttribute.argtypes = (c.c_void_p, c.c_char_p)
MY.mysofa_getAttribute.restype = c.c_char_p
MY.mysofa_check.argtypes = (c.POINTER(Set),)
MY.mysofa_check.restype = c.c_int
MY.mysofa_free.argtypes = (c.POINTER(Set),)
MY.mysofa_free.restype = None

error = c.c_int()
path = b'/usr/share/libmysofa/MIT_KEMAR_normal_pinna.sofa'
raw = MY.mysofa_load(path, c.byref(error))
if not raw:
    raise ValueError(f'libmysofa error {error.value}')
h = raw.contents
try:
    if not stat.S_ISFIFO(os.fstat(sys.stdout.fileno()).st_mode):
        raise ValueError('pipe directly into the aggregate evaluator')
    if not __debug__:
        raise ValueError('metadata checks require Python assertions')
    assert MY.mysofa_check(raw)==0
    assert MY.mysofa_getAttribute(h.attr,b'SOFAConventions')==b'SimpleFreeFieldHRIR'
    assert (h.I,h.C,h.R,h.E,h.N,h.M)==(1,3,2,1,512,710)
    assert h.rate.unit()==b'hertz' and h.rate.values()==[44100.]
    assert h.delay.values()==[0.,0.]
    assert h.listener.values()==[0.,0.,0.] and h.emitter.values()==[0.,0.,0.]
    assert h.up.values()==[0.,0.,1.] and h.view.values()==[1.,0.,0.]
    assert MY.mysofa_getAttribute(h.receivers.attr,b'Type')==b'cartesian'
    assert h.receivers.unit()==b'metre'
    assert h.receivers.count==6
    assert all(abs(a-b)<1.e-6 for a,b in zip(h.receivers.values(),[0.,.09,0.,0.,-.09,0.]))
    assert MY.mysofa_getAttribute(h.sources.attr,b'Type')==b'spherical'
    assert h.sources.unit()==b'degree, degree, metre'
    assert h.sources.count==3*h.M and h.ir.count==h.M*h.R*h.N
    positions=h.sources.values()
    assert all(abs(d-1.4)<1.e-6 for d in positions[2::3])
    assert all(math.isfinite(x) for x in positions)
    print('MIT KEMAR normal pinna. Bill Gardner and Keith Martin, MIT Media Laboratory, 1994.',file=sys.stderr)
    print('SimpleFreeFieldHRIR. 710 directions, 1.4 m, 512 taps x 2, 44100 Hz, zero extra delays, positive Y left.',file=sys.stderr)
    for i in range(h.M):
        sys.stdout.buffer.write(struct.pack('<1027f',*positions[3*i:3*i+3],*h.ir.data[1024*i:1024*i+1024]))
finally:
    MY.mysofa_free(raw)
