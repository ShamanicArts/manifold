import { createEffect, loopCapture, sum2 } from '@shamanicarts/manifold';

// Four loop layers record the same input. Each layer has its own record, play,
// overdub, speed and direction; the layers are summed with the dry signal.
// Add a layer by adding another loop and summing it in, from code or the graph.
const effect = createEffect({ id: 'layered-looper', name: 'Layered looper' });

const one = effect.add('layer-1', loopCapture);
const two = effect.add('layer-2', loopCapture);
const three = effect.add('layer-3', loopCapture);
const four = effect.add('layer-4', loopCapture);
const withOne = effect.add('with-1', sum2);
const withTwo = effect.add('with-2', sum2);
const withThree = effect.add('with-3', sum2);
const withFour = effect.add('with-4', sum2);

// Each layer plays only its loop; the dry signal is summed in once below.
one.configure({ loopMix: 1 });
two.configure({ loopMix: 1 });
three.configure({ loopMix: 1 });
four.configure({ loopMix: 1 });

effect.control('record-1', one.parameters.record, {
  label: 'Record',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 1',
});
effect.control('play-1', one.parameters.play, {
  label: 'Play',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 1',
});
effect.control('overdub-1', one.parameters.overdub, {
  label: 'Overdub',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 1',
});
effect.control('speed-1', one.parameters.speed, {
  label: 'Speed',
  min: 0.25,
  max: 2,
  default: 1,
  group: 'Layer 1',
});
effect.control('reverse-1', one.parameters.reverse, {
  label: 'Reverse',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 1',
});

effect.control('record-2', two.parameters.record, {
  label: 'Record',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 2',
});
effect.control('play-2', two.parameters.play, {
  label: 'Play',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 2',
});
effect.control('overdub-2', two.parameters.overdub, {
  label: 'Overdub',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 2',
});
effect.control('speed-2', two.parameters.speed, {
  label: 'Speed',
  min: 0.25,
  max: 2,
  default: 1,
  group: 'Layer 2',
});
effect.control('reverse-2', two.parameters.reverse, {
  label: 'Reverse',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 2',
});

effect.control('record-3', three.parameters.record, {
  label: 'Record',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 3',
});
effect.control('play-3', three.parameters.play, {
  label: 'Play',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 3',
});
effect.control('overdub-3', three.parameters.overdub, {
  label: 'Overdub',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 3',
});
effect.control('speed-3', three.parameters.speed, {
  label: 'Speed',
  min: 0.25,
  max: 2,
  default: 1,
  group: 'Layer 3',
});
effect.control('reverse-3', three.parameters.reverse, {
  label: 'Reverse',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 3',
});

effect.control('record-4', four.parameters.record, {
  label: 'Record',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 4',
});
effect.control('play-4', four.parameters.play, {
  label: 'Play',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 4',
});
effect.control('overdub-4', four.parameters.overdub, {
  label: 'Overdub',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 4',
});
effect.control('speed-4', four.parameters.speed, {
  label: 'Speed',
  min: 0.25,
  max: 2,
  default: 1,
  group: 'Layer 4',
});
effect.control('reverse-4', four.parameters.reverse, {
  label: 'Reverse',
  min: 0,
  max: 1,
  default: 0,
  group: 'Layer 4',
});

effect.connect(effect.inputs.audio, one.inputs.audio);
effect.connect(effect.inputs.audio, two.inputs.audio);
effect.connect(effect.inputs.audio, three.inputs.audio);
effect.connect(effect.inputs.audio, four.inputs.audio);
effect.connect(effect.inputs.audio, withOne.inputs.a);
effect.connect(one.outputs.out, withOne.inputs.b);
effect.connect(withOne.outputs.out, withTwo.inputs.a);
effect.connect(two.outputs.out, withTwo.inputs.b);
effect.connect(withTwo.outputs.out, withThree.inputs.a);
effect.connect(three.outputs.out, withThree.inputs.b);
effect.connect(withThree.outputs.out, withFour.inputs.a);
effect.connect(four.outputs.out, withFour.inputs.b);
effect.connect(withFour.outputs.out, effect.outputs.audio);

export default effect;
