import test from 'node:test';
import assert from 'node:assert/strict';
import {createParameterGesture} from '../../packages/manifold-ui-web/parameter-gesture.js';
import {mountDeviceView} from '../../packages/manifold-ui-web/project-view.js';
import {createEffect, lowPassFilter} from '../../packages/manifold/index.js';

test('program retirement waits for the latest coalesced pointer target',async()=>{
  const previous=globalThis.requestAnimationFrame,frames=[],receipts=[],sent=[];
  globalThis.requestAnimationFrame=callback=>frames.push(callback);
  const snapshot=()=>({graph:{signal:{initialParameters:[]}},view:[]});
  const runtime={snapshot,presentation:snapshot,subscribe:()=>()=>{}};
  const gesture=createParameterGesture(runtime,command=>{
    sent.push(command);return new Promise(resolve=>receipts.push(resolve));
  },error=>{throw error;});
  try{
    const first=gesture.set('/old-program/gain',.3);
    frames.shift()();
    const latest=gesture.set('/old-program/gain',.8);
    let retired=false;
    const retirement=gesture.settled().then(()=>{retired=true;});
    receipts.shift()();await Promise.resolve();await Promise.resolve();
    assert.equal(retired,false,'the first receipt must not discard the newer target');
    frames.shift()();
    assert.equal(sent[1].edits[0].value,.8);
    receipts.shift()();
    await Promise.all([first,latest,retirement]);
    assert.equal(retired,true);
  }finally{gesture.destroy();globalThis.requestAnimationFrame=previous;}
});

test('XY intent publishes once, coalesces both targets and preserves the final pair during acknowledgement',async()=>{
  const previous=globalThis.requestAnimationFrame,frames=[],receipts=[],sent=[];
  globalThis.requestAnimationFrame=callback=>frames.push(callback);
  const snapshot=()=>({graph:{endpoints:[{path:'/focus',nodeId:1,id:0},{path:'/shift',nodeId:2,id:0}],signal:{initialParameters:[{nodeId:1,id:0,value:100},{nodeId:2,id:0,value:0}]}}});
  const runtime={snapshot,presentation:snapshot,subscribe:()=>()=>{}};
  const gesture=createParameterGesture(runtime,command=>{sent.push(command);return new Promise(resolve=>receipts.push(resolve));});
  const views=[];gesture.subscribe(state=>views.push(state.graph.signal.initialParameters.map(p=>p.value)));
  try{
    const first=gesture.setBatch([{path:'/focus',value:200},{path:'/shift',value:3}]);
    assert.deepEqual(views,[[200,3]],'never paint a half-updated XY target');frames.shift()();
    const next=gesture.setBatch([{path:'/focus',value:300},{path:'/shift',value:6}]);
    const latest=gesture.setBatch([{path:'/focus',value:400},{path:'/shift',value:9}]);
    receipts.shift()();await Promise.resolve();await Promise.resolve();
    assert.deepEqual(views.at(-1),[400,9],'old acknowledgement cannot move the pad backwards');
    frames.shift()();assert.deepEqual(sent[1].edits,[{path:'/focus',value:400},{path:'/shift',value:9}]);
    receipts.shift()();await Promise.all([first,next,latest,gesture.settled()]);
    assert.equal(sent.length,2);
  }finally{gesture.destroy();globalThis.requestAnimationFrame=previous;}
});

test('mountDeviceView never snaps back sliders or reactive present() readouts during async drag roundtrips',async()=>{
  const previous={
    document:globalThis.document,
    window:globalThis.window,
    devicePixelRatio:globalThis.devicePixelRatio,
    ResizeObserver:globalThis.ResizeObserver,
    requestAnimationFrame:globalThis.requestAnimationFrame,
  };
  const frames=[];
  globalThis.requestAnimationFrame=cb=>{frames.push(cb);return frames.length;};
  globalThis.devicePixelRatio=1;
  const ctx2d={save(){},restore(){},beginPath(){},rect(){},clip(){},roundRect(){},fill(){},fillRect(){},stroke(){},moveTo(){},lineTo(){},scale(){},setTransform(){},clearRect(){},fillText(){},measureText:t=>({width:t.length*6})};
  const el=tag=>{
    const attrs=new Map(),listeners=new Map(),classes=new Set();
    const node={
      tagName:tag.toUpperCase(),children:[],dataset:{},style:{},clientWidth:200,clientHeight:24,
      classList:{add:c=>classes.add(c),toggle:(c,on)=>on?classes.add(c):classes.delete(c)},
      append(...kids){for(const k of kids)node.children.push(k);},
      prepend(...kids){node.children.unshift(...kids);},
      insertBefore(k,ref){const i=node.children.indexOf(k);if(i>=0)node.children.splice(i,1);const r=ref?node.children.indexOf(ref):-1;if(r<0)node.children.push(k);else node.children.splice(r,0,k);},
      replaceChildren(...kids){node.children=[...kids];},
      get lastElementChild(){return node.children.at(-1);},
      setAttribute:(k,v)=>{attrs.set(k,String(v));if(k==='aria-valuenow')node.onAriaValue?.(Number(v));},
      getAttribute:k=>attrs.get(k)??null,
      addEventListener:(t,fn)=>{if(!listeners.has(t))listeners.set(t,[]);listeners.get(t).push(fn);},
      removeEventListener(){},
      dispatch:(t,e)=>{for(const fn of listeners.get(t)??[])fn(e);},
      getBoundingClientRect:()=>({left:0,top:0,width:200,height:24}),
      getContext:()=>ctx2d,
      focus(){},setPointerCapture(){},remove(){},
    };
    return node;
  };
  globalThis.document={createElement:el};
  globalThis.window={devicePixelRatio:1,addEventListener(){},removeEventListener(){}};
  globalThis.ResizeObserver=class{observe(){}disconnect(){}};
  const all=r=>[r,...r.children.flatMap(all)];
  try{
    const fx=createEffect({id:'drag-proof',name:'Drag Proof'});
    const tone=fx.add('tone',lowPassFilter);
    fx.chain(fx.inputs.audio,tone,fx.outputs.audio);
    const cutoff=fx.control('cutoff',tone.parameters.cutoff,{label:'Cutoff',min:100,max:10000,default:500});
    fx.present((ui,live)=>{
      ui.label(String(Math.round(live.value(cutoff))),{id:'readout'});
      ui.control(cutoff);
    });
    let accepted=500;
    const listeners=new Set(),inflight=[];
    const player={
      get values(){return Object.freeze({cutoff:accepted});},
      controls:{cutoff:{id:'cutoff',path:'/cutoff',min:100,max:10000,default:500}},
      presets:[],
      setControl(_path,val){
        return new Promise(resolve=>inflight.push(()=>{
          accepted=Math.fround(val);
          for(const fn of listeners)fn({name:'cutoff',path:'/cutoff',value:accepted,values:player.values});
          resolve(accepted);
        }));
      },
      setControls(map){return player.setControl('/cutoff',map['/cutoff']??map.cutoff);},
      onControl(fn){listeners.add(fn);return()=>listeners.delete(fn);},
    };
    const root=el('div');
    const view=mountDeviceView(root,fx,player);
    const slider=all(root).find(n=>n.dataset.parameterPath==='/cutoff');
    const readout=all(root).find(n=>n.dataset.componentId==='readout');
    const sliderVals=[],readoutVals=[];
    slider.onAriaValue=v=>sliderVals.push(v);

    // Drag strictly right across 15 steps while stale async host receipts arrive mid-drag.
    slider.dispatch('pointerdown',{button:0,pointerId:1,clientX:20,shiftKey:false});
    readoutVals.push(Number(readout.textContent));
    for(let i=1;i<=15;i++){
      slider.dispatch('pointermove',{button:0,pointerId:1,clientX:20+i*10,shiftKey:false});
      readoutVals.push(Number(readout.textContent));
      if(i===3||i===7||i===11){
        // Flush one frame and deliver an older async acknowledgement mid-drag.
        while(frames.length)frames.shift()();
        if(inflight.length){inflight.shift()();await new Promise(r=>setTimeout(r,0));}
        readoutVals.push(Number(readout.textContent));
      }
    }
    slider.dispatch('pointerup',{button:0,pointerId:1,clientX:170,shiftKey:false});
    // Drain remaining frames & in-flight receipts until settled.
    for(let step=0;step<8;step++){
      while(frames.length)frames.shift()();
      while(inflight.length){inflight.shift()();await new Promise(r=>setTimeout(r,0));}
    }
    readoutVals.push(Number(readout.textContent));

    for(let i=1;i<sliderVals.length;i++){
      assert.ok(sliderVals[i]>=sliderVals[i-1]-1e-4,`slider snapped back: ${sliderVals[i-1]} -> ${sliderVals[i]}`);
    }
    for(let i=1;i<readoutVals.length;i++){
      assert.ok(readoutVals[i]>=readoutVals[i-1],`present() readout snapped back: ${readoutVals[i-1]} -> ${readoutVals[i]}`);
    }
    assert.ok(Math.abs(accepted-Number(slider.getAttribute('aria-valuenow')))<1e-2,'host settled on final drag target');
    assert.ok(accepted>8000,`expected final cutoff near 8515, got ${accepted}`);
    view.dispose();
  }finally{Object.assign(globalThis,previous);}
});
