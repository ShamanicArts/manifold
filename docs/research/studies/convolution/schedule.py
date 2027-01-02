"""Deterministic operation counts for candidate nonuniform tiers."""
from math import log2,ceil
from collections import Counter

N=576000
callback=128
tiers=[(256,256,4096),(1024,4096,32768),(4096,32768,N)]
def schedule(offsets,spread):
    # One repeating 4096-frame period. Packed stereo FFT pair. Four complex routes.
    frames=4096//callback
    ticks=[[0,0,0] for _ in range(frames)]
    filters=0
    for (hop,start,end),shift in zip(tiers,offsets):
        assert shift % callback == 0 and start>=hop+shift and start%hop==0
        k=ceil((end-start)/hop)
        bins=hop+1
        butterflies=2*hop*int(log2(2*hop))
        filters+=k*4*bins*8
        for t in range(0,frames,hop//callback):
            now=t+shift//callback
            bucket=ticks[now%frames]
            bucket[0]+=1
            bucket[1]+=butterflies
            for part in range(k):
                # For the first tier, partition one is due at the boundary.
                # Spread older products over *preceding* callbacks, preserving
                # their history ages. Each offset is strictly less than a hop.
                age=0 if part==0 or not spread else 1+(part-1)%(hop//callback-1)
                assert age*callback<=part*hop
                ticks[(now-age)%frames][2]+=bins*4
    print('offsets',offsets,'spread',spread,'collisions',dict(Counter(t[0] for t in ticks)),'peak FFT butterflies',max(t[1] for t in ticks),'peak complex products',max(t[2] for t in ticks),'total complex products',sum(t[2] for t in ticks),'immutable tail bytes',filters)
    return ticks
print('Analytical only. Four routes, 576000 frames, direct head 256, host callback 128.')
schedules=[schedule(*p) for p in [([0,0,0],False),([0,128,384],False),([0,128,384],True)]]
assert all(sum(v[1] for v in s)==sum(v[1] for v in schedules[0]) and sum(v[2] for v in s)==sum(v[2] for v in schedules[0]) for s in schedules)
assert max(t[0] for t in schedules[1])==1
