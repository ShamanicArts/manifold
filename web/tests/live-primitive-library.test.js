import {test}from 'node:test';
import assert from 'node:assert/strict';
import{LiveProjectRuntime}from '../../packages/manifold/live-project.js';
import{getProgram}from '../../packages/manifold/examples/primitive-library.mjs';
test('library programs are Device source and Studio edits rewrite their declarations',async()=>{
 const runtime=new LiveProjectRuntime(null,getProgram('midi-arpeggiator').source);
 assert.doesNotMatch(runtime.source,/@manifold\/author|createGraphWorkspace/);
 const fx=runtime.project.instances.find(i=>i.path==='/device/midi-arpeggiator/processors/fx').nodeId;
 assert.ok(runtime.snapshot().view.some(c=>c.group==='MIDI arpeggiator'));
 await runtime.request({operation:'graph.remove',id:fx});
 assert.ok(!runtime.project.signal.nodes.some(n=>n.type==='midi-arpeggiator'));
 assert.doesNotMatch(runtime.source,/midiArpeggiator\)/);
 assert.ok(!runtime.snapshot().view.some(c=>c.group==='MIDI arpeggiator'));
 await runtime.request({operation:'graph.add',type:'gain'});
 assert.match(runtime.source,/instrument\.add\('gain', gain\)/);
 assert.match(runtime.source,/import \{ createInstrument, voiceSynth, gain \} from '(?:@shamanicarts\/)?manifold';/);
});
test('an instrument declares MIDI in and audio out, and no audio input',async()=>{
 const runtime=new LiveProjectRuntime(null,getProgram('voice-synth').source);
 assert.deepEqual(runtime.project.signal.io.inputs,[]);
 assert.deepEqual(runtime.snapshot().audioNodes.map(n=>n.label),['MIDI input','voice','Output · audio']);
});
test('sounding notes are published to every keyboard, whoever plays them',async()=>{
 const events=[];
 const runtime=new LiveProjectRuntime({ready:true,replaceGraph:async()=>true,setParameterBatch:async()=>true,sendEvent:async e=>{events.push(e);return true;}},getProgram('voice-synth').source);
 await runtime.request({operation:'event.send',event:{type:'note-on',note:62,velocity:90,owner:'midi:device'}});
 await runtime.request({operation:'event.send',event:{type:'note-on',note:65,velocity:90,owner:'agent'}});
 assert.deepEqual(runtime.snapshot().heldNotes.map(n=>n.note),[62,65]);
 assert.deepEqual(runtime.presentation().components.find(c=>c.type==='keyboard').activeNotes,[62,65]);
 await runtime.request({operation:'event.send',event:{type:'note-off',note:62,owner:'midi:device'}});
 assert.deepEqual(runtime.presentation().components.find(c=>c.type==='keyboard').activeNotes,[65]);
});
test('played notes are performance: they never move the document revision',async()=>{
 const runtime=new LiveProjectRuntime({ready:true,replaceGraph:async()=>true,setParameterBatch:async()=>true,sendEvent:async()=>true},getProgram('voice-synth').source);
 const seen=[];runtime.subscribe(state=>seen.push(state.heldNotes.length));
 const before=runtime.revision;
 await runtime.request({operation:'event.send',event:{type:'note-on',note:60,velocity:100,owner:'midi:a'}});
 await runtime.request({operation:'event.send',event:{type:'note-off',note:60,owner:'midi:a'}});
 assert.equal(runtime.revision,before);
 assert.deepEqual(seen.slice(-2),[1,0],'subscribers still see the sounding notes');
});
test('turning a knob is performance: no revision, and an agent edit against the prior revision still applies',async()=>{
 const runtime=new LiveProjectRuntime({ready:true,replaceGraph:async()=>true,setParameterBatch:async()=>true},getProgram('voice-synth').source);
 const seen=[];runtime.subscribe(state=>seen.push(state.graph.signal.initialParameters.length));
 const before=runtime.revision;
 await runtime.request({operation:'parameter.set',path:'/attack',value:0.5});
 assert.equal(runtime.revision,before);
 assert.ok(seen.length,'subscribers still see the new value');
 await runtime.request({operation:'graph.add',type:'noise',expectedRevision:before});
 assert.equal(runtime.revision,before+1,'adding a node is an edit');
});
