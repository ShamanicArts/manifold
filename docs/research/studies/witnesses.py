"""Offline numerical witnesses for the Manifold capability atlas.
Python 3, NumPy, SciPy. All signals and labels are synthetic.
Run with one BLAS thread for repeatable timing comparisons.
"""
import json
from pathlib import Path

import numpy as np
from scipy import signal, special

RATE = 48000
OUT = Path(__file__).parent
def rms(x):
    return np.sqrt(np.mean(np.square(x)))

def db(x):
    return float(20*np.log10(max(float(x), 1e-15)))

def drift():
    """Predict the next callback's cursor using only past anchors."""
    rows = []
    for ppm in (-100, 100):
        for seconds in (.03, .3, 3.):
            anchor = np.arange(81)*seconds
            observed = RATE*(1+ppm*1e-6)*anchor + 271.25
            for jitter in (0., .1):
                stamps = observed+jitter*np.random.default_rng(991).normal(size=anchor.size)
                residuals = []
                for i in range(8,len(stamps)-1):
                    t = anchor[i-7:i+1]-anchor[i]
                    fit = np.polyfit(t, stamps[i-7:i+1]-stamps[i], 1)
                    residuals.append([stamps[i]+RATE*seconds-observed[i+1],
                                      stamps[i]+np.polyval(fit, seconds)-observed[i+1]])
                residuals = np.array(residuals)
                if jitter==0:
                    assert np.max(abs(residuals[:,1])) < 1e-6
                rows.append(dict(ppm=ppm, cadence_s=seconds, jitter_sd_frames=jitter,
                                 rms_hold_frames=rms(residuals[:,0]), rms_fit_frames=rms(residuals[:,1]),
                                 p99_fit_frames=np.percentile(abs(residuals[:,1]),99)))
    return rows

def ratio_mask():
    """Two-input STFT with a shared mask on a stereo pair. Identity pads both ends."""
    n = 2048
    t = np.arange(RATE*2)/RATE
    # Three bins apart. This is a controlled case, separate from leakage off grid.
    freqs = np.arange(40,44,3)*RATE/n
    def test(offset):
        f,g = freqs+offset
        target = np.sin(2*np.pi*f*t)
        neighbour = np.sin(2*np.pi*g*t)
        stereo = np.stack([target+neighbour,-target+.35*neighbour])
        def stft(x):
            return signal.stft(x, fs=RATE, window='hann', nperseg=n, noverlap=3*n//4)[2]
        def inverse(x):
            return signal.istft(x, fs=RATE, window='hann', nperseg=n, noverlap=3*n//4)[1][...,:len(t)]
        z = stft(stereo)
        power = abs(z[0])**2
        key = abs(stft(target))**2
        mask = power/(power+31*key+1e-24)
        y = inverse(z*mask)
        null = float(np.max(abs(inverse(z)-stereo)))
        assert null < 2e-12
        inner = slice(n,-n)
        ref = np.stack([target,neighbour],axis=1)[inner]
        gains = np.linalg.lstsq(ref,y[:,inner].T,rcond=None)[0]
        assert db(gains[0,0]) < -18 and abs(db(gains[1,0])) < 1
        return dict(offset_hz=offset,unity_max=null,attenuation_db=db(gains[0,0]),
                    neighbour_db=db(gains[1,0]),right_left_ratio=gains[0,1]/gains[0,0])
    return [test(0.),test(9.25)]

def solve():
    """Frozen nonlinear feedback surrogate u + a*tanh(u) = b."""
    rows = []
    for hz in (55,997,9001):
        t = np.arange(4800)/RATE
        for drive in (.25,2,18):
            x = drive*np.sin(2*np.pi*hz*t)
            x[1000:1024] = drive
            x[1024:1048] = -drive
            a = 6.0
            b = x-1.2*np.roll(x,1)
            def residual(u):
                return u+a*np.tanh(u)-b
            def step(u):
                return u-residual(u)/(1+a*(1-np.tanh(u)**2))
            # Strictly increasing, F(lo) <= 0 <= F(hi).
            lo,hi = b-a,b+a
            initial = b/(1+a)
            u = initial.copy()
            iterations = 12
            for _ in range(iterations):
                r = residual(u)
                lo = np.where(r<0,u,lo)
                hi = np.where(r>0,u,hi)
                trial = step(u)
                candidate = np.where((trial>lo)&(trial<hi),trial,(lo+hi)/2)
                u = np.where(abs(r)<1e-12,u,candidate)
            worst = float(np.max(abs(residual(u))))
            # Independent long bisection on the same monotone bracket.
            l,h = b-a,b+a
            for _ in range(60):
                m = (l+h)/2
                l,h = np.where(residual(m)<0,m,l),np.where(residual(m)<0,h,m)
            assert np.max(abs(u-(l+h)/2)) < 1e-8
            rows.append(dict(hz=hz,drive=drive,iterations=iterations,
                             worst_linear=float(np.max(abs(residual(initial)))),
                             worst_newton1=float(np.max(abs(residual(step(initial))))),
                             worst_final=worst,p99_final=np.percentile(abs(residual(u)),99)))
    return rows

def rotor():
    """Far-field point radiator with no gain modulation or reflections."""
    t = np.arange(2*RATE)/RATE
    radius=0.19
    speed=7.
    tau=radius/343
    omega=2*np.pi*speed
    carrier=1000.
    theta=omega*t
    left=np.sin(2*np.pi*carrier*(t-tau*np.cos(theta)))
    right=np.sin(2*np.pi*carrier*(t+tau*np.cos(theta)))
    spectrum=np.fft.rfft(left)/len(left)*2
    other=np.fft.rfft(right)/len(left)*2
    orders=np.arange(9)
    bins=(2*(carrier+orders*speed)).astype(int)
    predicted=abs(special.jv(orders,2*np.pi*carrier*tau))
    assert np.max(abs(abs(spectrum[bins])-predicted))<1e-10
    assert np.max(abs(spectrum[bins]-other[bins]*(-1)**orders))<1e-10
    # Integrate a first-order motor analytically, compare phase read at block ends.
    phase_errors=[]
    for start,goal,ramp in ((.6,7,.52),(-.4,-5,1.7),(7,.6,1.1)):
        def phase(x):
            return (goal*x+(start-goal)*ramp*(1-np.exp(-x/ramp)))
        for block in (1,127,511,1024):
            x=0.
            w=start
            for i in range(0,len(t),block):
                dt=min(block,len(t)-i)/RATE
                d=np.exp(-dt/ramp)
                x+=goal*dt+(w-goal)*ramp*(1-d)
                w=goal+(w-goal)*d
            phase_errors.append(abs(x-phase(2)))
    assert max(phase_errors)<1e-8
    return dict(excursion_samples=tau*RATE,peak_shift_hz=omega*tau*carrier,
                spacing_hz=speed,magnitudes=abs(spectrum[bins]).tolist(),
                max_turn_error=max(phase_errors))

def partials():
    """Short additive capture with stable, known lines and independent noise."""
    rng = np.random.default_rng(210)
    t = np.arange(RATE)/RATE
    matrix = np.stack([np.sin(2*np.pi*f*t+p) for f in [211,422,632.5,843] for p in [0,np.pi/2]],axis=1)
    y=matrix@np.array([.4,.1,.02,.17,.08,.011,.1,.025])+rng.normal(0,.041,len(t))
    tonal=matrix@np.linalg.lstsq(matrix,y,rcond=None)[0]
    residual=y-tonal
    assert abs(np.dot(tonal,residual))<1e-8
    assert np.max(abs(tonal+residual-y))<1e-12
    return dict(tonal_only_error_db=db(rms(residual)/rms(y)),
                residual_only_error_db=db(rms(tonal)/rms(y)),
                sum_error=float(np.max(abs(tonal+residual-y))),
                independently_resampled_error_db=db(rms(rng.permutation(residual)-residual)/rms(y)))

def gestures():
    """L04. Simulated X/Y touch paths. Ten players, three days per player."""
    rng=np.random.default_rng(118)
    t=np.linspace(0,1,24)
    records=[]
    for player in range(10):
        rotation=rng.normal(0,.10)
        for day in range(3):
            drift=rotation+rng.normal(0,.06)
            for kind in range(4):
                for _ in range(14):
                    # Unprescribed stroke direction. Never use the direction as a label.
                    a=(kind*np.pi/3 if kind<3 else .5*np.pi)+drift+rng.normal(0,.08)
                    axis=np.array([np.cos(a),np.sin(a)])
                    x=(2*t**rng.uniform(.74,1.35)-1)[:,None]*axis
                    if kind==3: # held out circular gestures
                        x=np.column_stack([np.sin(2*np.pi*t),np.cos(2*np.pi*t)])
                    x=x[::rng.choice([-1,1])]*rng.uniform(.65,1.6)+rng.normal(size=(1,2))
                    x+=rng.normal(0,.08,x.shape)
                    x-=x.mean(axis=0)
                    x/=np.sqrt(np.mean(np.sum(x*x,axis=1)))
                    # Circular paths have little preferred orientation.
                    cov=x.T@x/len(x)
                    axial=np.array([cov[0,0]-cov[1,1],2*cov[0,1]])
                    records.append((player,day,kind,x.ravel(),axial))
    player,day,label,raw,axial=map(np.array,zip(*records))
    known=label<3
    train=(player<6)&(day<2)&known
    cal=(player<6)&(day==2)&known
    # Hold out complete players including all their days.
    hold=player>=6
    reports=[]
    for name,x in [('mean_path',raw),('two_direction_prototypes',raw),('axial',axial)]:
        centers=[]
        labels=[]
        for k in range(3):
            group=x[train&(label==k)]
            if name=='two_direction_prototypes':
                side=(group@group[0])>0
                centers.extend([group[side].mean(axis=0),group[~side].mean(axis=0)])
                labels.extend([k,k])
            else:
                centers.append(group.mean(axis=0))
                labels.append(k)
        d=np.linalg.norm(x[:,None,:]-np.array(centers)[None,:,:],axis=-1)
        nearest=d.min(axis=1)
        threshold=np.quantile(nearest[cal],.99)
        pred=np.array(labels)[d.argmin(axis=1)]
        decision=np.where(nearest<=threshold,pred,3)
        rows=hold&known
        cm=np.zeros((4,4),int)
        np.add.at(cm,(label[hold],decision[hold]),1)
        reports.append(dict(name=name,threshold=threshold,closed_accuracy=np.mean(pred[rows]==label[rows]),
                            correct_including_rejection=np.mean(decision[rows]==label[rows]),
                            reject_unknown=np.mean(decision[hold&~known]==3),confusion=cm.tolist()))
    assert reports[-1]['closed_accuracy']>reports[0]['closed_accuracy']
    assert reports[-1]['reject_unknown']>.9
    return reports

def recurrent():
    """L06. Eight-state scalar-input tanh cell and simulated 64-frame queue.
    This tests state transitions, not the duration of any shipping callback."""
    rng=np.random.default_rng(11)
    w=rng.normal(size=(8,8))
    w*=.89/np.linalg.norm(w,2)
    v=rng.normal(size=8)
    out=rng.normal(size=8)/8
    x=rng.uniform(-.65,.65,64*192)
    def process(xs,h):
        result=np.empty_like(xs)
        for i,s in enumerate(xs):
            h=np.tanh(w@h+v*s)
            result[i]=h@out
        return result,h
    h0=np.zeros(8)
    one,_=process(x,h0)
    errors={}
    for size in (1,7,64,127,1024):
        h=h0
        chunks=[]
        for i in range(0,len(x),size):
            y,h=process(x[i:i+size],h)
            chunks.append(y)
        errors[str(size)]=float(np.max(abs(one-np.concatenate(chunks))))
    assert max(errors.values())==0
    def pipeline(drop,restart):
        # Simulate a missed publication and discard the tardy result by generation.
        # Bypass is exactly one old dry block, never a more recent input block.
        output=[np.zeros(64)]
        h=h0
        generation=0
        discarded=[]
        mix=1.
        for i,block in enumerate(x.reshape(-1,64)):
            if i in restart:
                generation+=1
                h=h0
            ticket=generation
            wet,next_state=process(block,h)
            if i in drop:
                generation+=1
                h=h0
                if ticket!=generation:
                    discarded.append(i)
                mix=0.
                output.append(block)
            else:
                h=next_state
                blend=np.linspace(mix,1,64)
                output.append((1-blend)*block+blend*wet)
                mix=1.
        return np.concatenate(output),discarded
    exact,_=pipeline(set(),set())
    assert np.array_equal(exact[64:],one)
    fail={29,30,101}
    hot,discarded=pipeline(fail,{135})
    for i in fail:
        assert np.array_equal(hot[(i+1)*64:(i+2)*64],x[i*64:(i+1)*64])
    for i in (31,102,135):
        expected,_=process(x[i*64:(i+3)*64],h0)
        assert np.array_equal(hot[(i+2)*64:(i+4)*64],expected[64:])
    return dict(block_errors=errors,latency_frames=64,late_discarded=discarded,
                reset_at_block=135,max_jump_during_faults=float(np.max(abs(np.diff(hot)))),
                peak=float(np.max(abs(hot))),resume_transition_frames=64,
                wet_disagreement_after_recovery=float(np.max(abs(exact[-512:]-hot[-512:]))))

def diode():
    """F06. Antiparallel Shockley pair driven through a resistor."""
    rows=[]
    # Reference component values for a numerical exercise, no hardware fit.
    saturation=2e-9
    resistance=1000.
    thermal=.046
    k=2*resistance*saturation
    x=np.r_[np.linspace(-12,12,16385),np.tile([12,-12,0],32)]
    b=abs(x)
    # F(v)=v+k*sinh(v/thermal)-b monotone. The open-load result
    # and the diode-only solution both upper-bound the positive root.
    hi=np.minimum(b,thermal*np.arcsinh(b/k))
    lo=np.zeros_like(hi)
    def f(v): return v+k*np.sinh(v/thermal)-b
    reflo,refhi=lo.copy(),hi.copy()
    for _ in range(64):
        m=(reflo+refhi)/2
        reflo,refhi=np.where(f(m)<0,m,reflo),np.where(f(m)<0,refhi,m)
    exact=(reflo+refhi)/2
    v=hi
    for i in range(1,13):
        r=f(v)
        lo,hi=np.where(r<0,v,lo),np.where(r>0,v,hi)
        candidate=v-r/(1+k*np.cosh(v/thermal)/thermal)
        v=np.where(abs(r)<1e-12,v,np.where((candidate>=lo)&(candidate<=hi),candidate,(lo+hi)/2))
        if i in (1,2,4,8,12):
            rows.append(dict(iteration=i,worst_voltage_error=np.max(abs(v-exact)),
                             worst_residual=np.max(abs(f(v)))))
    assert rows[-1]['worst_voltage_error']<1e-8
    return rows

def noise_bands():
    """S12. Reconstruct a nonstationary residual with envelope-only random phase."""
    rng=np.random.default_rng(10)
    t=np.arange(RATE)/RATE
    # Known changing frequency, continuous phase and a second, drifting line.
    a=2*np.pi*(190*t+22*t*t)
    b=2*np.pi*(433*t-16*t*t)
    atoms=np.stack([np.sin(a),np.cos(a),np.sin(b),np.cos(b)],axis=1)
    played=atoms@np.array([.45,.09,.11,-.2])
    y=played+signal.lfilter([.11,-.07],[1,-.39],rng.normal(size=t.size))*(.13+.87*np.sin(np.pi*t)**2)
    ton=atoms@np.linalg.lstsq(atoms,y,rcond=None)[0]
    noise=y-ton
    def spectra(x): return signal.stft(x,nperseg=1024,noverlap=768)[2]
    z=spectra(noise)
    def bands(z):
        return np.sqrt(np.mean(abs(z[:512].reshape(16,32,-1))**2,axis=1))
    target=bands(z)
    random=spectra(rng.normal(size=t.size))
    scaled=random.copy()
    scaled[:512]*=np.repeat(target/np.maximum(bands(random),1e-12),32,axis=0)
    scaled[-1]=0
    restored=signal.istft(scaled,nperseg=1024,noverlap=768)[1][:len(t)]
    def err(e): return db(rms(e)/rms(y))
    assert np.max(abs(ton+noise-y))<1e-12
    return dict(exact_residual_error=np.max(abs(ton+noise-y)),mute_noise_db=err(noise),
                mute_tonal_db=err(ton),stochastic_error_db=err(noise-restored),
                measured_band_error_db=db(rms(bands(spectra(restored))-target)/rms(target)))

if __name__=='__main__':
    results={f.__name__:f() for f in [drift,ratio_mask,solve,diode,rotor,partials,noise_bands,gestures,recurrent]}
    (OUT/'witnesses.json').write_text(json.dumps(results,indent=2,allow_nan=False)+'\n')
