import { createDevice, audio, oscillator, svf } from '@shamanicarts/manifold';

// Drag the tone in 3D: left–right sets its pitch, up–down its brightness.
const device = createDevice({ id: 'three-tone', name: 'Three.js tone' });
device.output('audio', audio.stereo);

const voice = device.add('voice', oscillator);
const filter = device.add('filter', svf);
voice.configure({ waveform: 1 });
filter.configure({ resonance: 0.6 });

const sound = { accent: '#38bdf8' };
device.control('pitch', voice.parameters.frequency, {
  label: 'Pitch',
  min: 55,
  max: 880,
  default: 220,
  unit: 'Hz',
  group: 'Sound',
  style: sound,
});
device.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff',
  min: 80,
  max: 8000,
  default: 2400,
  unit: 'Hz',
  group: 'Sound',
  style: sound,
});
device.control('level', voice.parameters.level, {
  label: 'Level',
  min: 0,
  max: 0.3,
  default: 0.12,
  group: 'Sound',
  style: sound,
});

device.connect(voice.outputs.out, filter.inputs.audio);
device.connect(filter.outputs.out, device.outputs.audio);

// The face is its own module, with an exact dependency on three. The web
// host bundles it; it never runs on the audio or control thread.
const webViewSource = `import * as THREE from 'three';

export default function createView() {
  return {
    mount(element, api) {
      // Scene — replace these shapes/materials to make the instrument yours.
      const palette = { background: '#101b29', tone: '#38bdf8', rail: '#354259' };
      const scene = new THREE.Scene();
      scene.background = new THREE.Color(palette.background);
      const camera = new THREE.OrthographicCamera(-1.6, 1.6, 1.2, -1.2, 0.1, 20);
      camera.position.set(0, 0, 5);
      const renderer = new THREE.WebGLRenderer({ antialias: true });
      renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
      const canvas = renderer.domElement;
      canvas.setAttribute('aria-label', 'Three.js pitch and cutoff surface');
      canvas.style.cssText = 'width:100%;height:100%;display:block;touch-action:none';
      element.append(canvas);

      const geometry = new THREE.IcosahedronGeometry(0.18, 1);
      const material = new THREE.MeshNormalMaterial();
      const tone = new THREE.Mesh(geometry, material);
      scene.add(tone);
      const railGeometry = new THREE.PlaneGeometry(2.8, 1.8);
      const railMaterial = new THREE.MeshBasicMaterial({ color: palette.rail, wireframe: true });
      scene.add(new THREE.Mesh(railGeometry, railMaterial));
      const glowGeometry = new THREE.RingGeometry(0.26, 0.28, 48);
      const glowMaterial = new THREE.MeshBasicMaterial({ color: palette.tone });
      const glow = new THREE.Mesh(glowGeometry, glowMaterial);
      scene.add(glow);

      // The device's control paths: the scene and the sliders read the same values.
      const pitch = '/pitch';
      const cutoff = '/cutoff';
      const unit = (value, low, high) => Math.log(value / low) / Math.log(high / low);
      function update() {
        tone.position.x = (unit(api.value(pitch), 55, 880) - 0.5) * 2.8;
        tone.position.y = (unit(api.value(cutoff), 80, 8000) - 0.5) * 1.8;
        glow.position.copy(tone.position);
        canvas.dataset.pitch = String(api.value(pitch));
        canvas.dataset.cutoff = String(api.value(cutoff));
      }

      // Gesture — ray projection keeps dragging correct at every aspect ratio.
      const ray = new THREE.Raycaster();
      const pointer = new THREE.Vector2();
      const plane = new THREE.Plane(new THREE.Vector3(0, 0, 1), 0);
      const point = new THREE.Vector3();
      let held = null;
      function move(event) {
        if (event.pointerId !== held) return;
        const rect = canvas.getBoundingClientRect();
        pointer.set((event.clientX - rect.left) / rect.width * 2 - 1,
          1 - (event.clientY - rect.top) / rect.height * 2);
        ray.setFromCamera(pointer, camera);
        ray.ray.intersectPlane(plane, point);
        const x = Math.max(0, Math.min(1, point.x / 2.8 + 0.5));
        const y = Math.max(0, Math.min(1, point.y / 1.8 + 0.5));
        api.set(pitch, 55 * Math.pow(16, x)).catch(() => {});
        api.set(cutoff, 80 * Math.pow(100, y)).catch(() => {});
      }
      function down(event) {
        if (held !== null || event.button !== 0) return;
        held = event.pointerId;
        canvas.setPointerCapture(held);
        move(event);
      }
      function up(event) {
        if (event.pointerId !== held) return;
        move(event);
        if (canvas.hasPointerCapture(held)) canvas.releasePointerCapture(held);
        held = null;
      }
      function cancel() { held = null; }
      canvas.addEventListener('pointerdown', down);
      canvas.addEventListener('pointermove', move);
      canvas.addEventListener('pointerup', up);
      canvas.addEventListener('pointercancel', cancel);
      canvas.addEventListener('lostpointercapture', cancel);

      const resize = new ResizeObserver(() => {
        const width = Math.max(1, element.clientWidth);
        const height = Math.max(1, element.clientHeight);
        camera.left = -1.2 * width / height;
        camera.right = 1.2 * width / height;
        camera.updateProjectionMatrix();
        renderer.setSize(width, height, false);
      });
      resize.observe(element);
      renderer.setAnimationLoop(() => {
        tone.rotation.y += 0.006;
        const rms = api.analysis()?.rms ?? 0;
        glow.scale.setScalar(1 + Math.min(1, rms * 8));
        renderer.render(scene, camera);
      });
      return { update, dispose() {
        resize.disconnect();
        renderer.setAnimationLoop(null);
        canvas.removeEventListener('pointerdown', down);
        canvas.removeEventListener('pointermove', move);
        canvas.removeEventListener('pointerup', up);
        canvas.removeEventListener('pointercancel', cancel);
        canvas.removeEventListener('lostpointercapture', cancel);
        geometry.dispose(); material.dispose();
        railGeometry.dispose(); railMaterial.dispose();
        glowGeometry.dispose(); glowMaterial.dispose();
        renderer.dispose(); renderer.forceContextLoss();
        canvas.remove();
      } };
    },
  };
}`;

device.webView({ source: webViewSource, dependencies: { three: '0.184.0' }, height: 300 });

export default device;
