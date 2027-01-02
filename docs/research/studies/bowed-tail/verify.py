import csv
from pathlib import Path
def read(name):
 return list(csv.DictReader(Path(__file__).with_name(name).open(),delimiter=' '))
a,b=read('old.txt'),read('new.txt')
assert len(a)==len(b)==48
for a0,b0 in zip(a,b):
 for key in b0:
  if key in ['tail','compile']:
   assert int(b0[key])==4294967295
   assert int(a0[key])!=int(b0[key])
  else: assert a0[key]==b0[key],(key,a0,b0)
print('48 paired renders match entirely including digital digests, with updated metadata')
print('exceed -100 dBFS after 10s',sum(float(v['s11'])>1e-5 for v in b))
print('max peak during 10-11s',max(float(v['s11']) for v in b))
