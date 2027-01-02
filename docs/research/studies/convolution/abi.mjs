import fs from 'node:fs';
import assert from 'node:assert/strict';
const {instance:{exports:e}} = await WebAssembly.instantiate(fs.readFileSync(process.argv[2]),{});
const run=(block,ir)=>{
  const type=Buffer.from("manifold/convolver");
  const p=e.manifold_node_buffer(type.length);
  new Uint8Array(e.memory.buffer,p,type.length).set(type);
  const h=e.manifold_node_create(p,type.length,0,0,48000,512);
  assert.ok(h);
  const r=e.manifold_node_resource_buffer(ir.length+2);
  new Float32Array(e.memory.buffer,r,ir.length+2).set([48000,ir.length,...ir]);
  assert.equal(e.manifold_node_receive_resource(h,0,1,2,ir.length),1);
  assert.equal(e.manifold_node_set_parameter(h,4,1),1);
  assert.equal(e.manifold_node_set_parameter(h,0,4),1);
  e.manifold_node_reset(h);
  const out=[];
  for(let start=0; start<1536;){
    if(start===512)assert.equal(e.manifold_node_set_parameter(h,0,0),1);
    const len=start===0?512:Math.min(block,1536-start);
    for(let i=0;i<2;i++){
      const ptr=e.manifold_node_input_ptr(h,0,i);
      new Float32Array(e.memory.buffer,ptr,len).fill(i===0?.5:.25);
    }
    assert.equal(e.manifold_node_process(h,len),1);
    for(let i=0;i<2;i++){
      const ptr=e.manifold_node_output_ptr(h,0,i);
      const samples=new Float32Array(e.memory.buffer,ptr,len);
      for(let j=0;j<len;j++)out[(start+j)*2+i]=samples[j];
    }
    start+=len;
  }
  const frames=e.manifold_node_meter(h,0);
  e.manifold_node_destroy(h);
  return {out,frames};
};
let passed=true;
for(const [ir,l,r] of [[[0,1],0,.25],[[0,1,0,0],0,.5],[[0,0,1,0],.25,0],[[0,0],0,0],[[1,1],.5,.25]]){
  const a=run(128,ir),b=run(1,ir);
  const diff=Math.max(...a.out.map((v,i)=>Math.abs(v-b.out[i])));
  const error=Math.max(Math.abs(a.out.at(-2)-l),Math.abs(a.out.at(-1)-r));
  console.log(JSON.stringify({ir,frames:a.frames,diff,error}));
  passed &&= a.frames===1 && b.frames===1 && diff<1e-6 && error<1e-5;
}
assert.ok(passed);
