import { mountCustomView } from '@shamanicarts/manifold/ui/custom-view';
import { mountProjectView } from '@shamanicarts/manifold/ui/project-view';
import { applyTheme } from '@shamanicarts/manifold/ui/theme';
import '@shamanicarts/manifold/ui/project-view.css';
import { pluginRuntime } from './plugin-runtime.js';
import { editorModules } from '../editor-modules.js';

const send = (command) => window.ipc.postMessage(JSON.stringify({ version: 1, ...command }));
const reportEditorError = (reason, source = 'editor') => {
  const message = reason instanceof Error ? reason.message : String(reason);
  const stack = reason instanceof Error ? String(reason.stack ?? '') : '';
  window.__manifoldLastEditorError = { source, message, stack };
  try {
    send({ kind: 'editor-error', source, message, stack });
  } catch {}
};
function reveal() {
  document.documentElement.removeAttribute('data-loading');
}
const error = (reason) => {
  reveal();
  const el = document.getElementById('error');
  if (el) el.textContent = String(reason);
  console.error(reason);
  reportEditorError(reason, 'plugin-editor');
};
let runtime,
  face,
  panel,
  disposed = false;
async function mount(device) {
  const webView = device.presentation?.webView;
  if (device.presentation?.theme) {
    applyTheme(document.documentElement, device.presentation.theme);
  }
  document.title = device.name;
  if (webView?.role !== 'instrument') {
    document.querySelector('h1').textContent = device.name;
    panel = mountProjectView(document.getElementById('panel'), runtime, {
      onError: error,
      undo: false,
    });
  }
  if (webView) {
    if (webView.role === 'instrument') document.getElementById('face').className = 'instrument';
    face = await mountCustomView(document.getElementById('face'), webView, runtime, {
      modules: editorModules,
      analysis: () => runtime.analysis(),
      onError: error,
    });
    if (disposed) face.dispose();
  }
}
window.manifoldEditorReceive = (message) => {
  if (disposed) return;
  if (!runtime) {
    if (!message.device) return error('Missing packaged instrument definition');
    runtime = pluginRuntime(message.device, send);
    runtime.receive(message);
    mount(message.device).then(reveal, error);
  } else runtime.receive(message);
};
window.manifoldResourceResult = (message) => {
  if (disposed) return;
  runtime?.receiveResourceResult?.(message);
};
window.manifoldNetworkStatus = (status) => {
  if (disposed) return;
  runtime?.receiveNetworkStatus?.(status);
};
window.manifoldQualityStatus = (quality) => {
  if (disposed) return;
  runtime?.receiveQualityStatus?.(quality);
};
window.manifoldParameterDeltas = (changes) => {
  if (disposed) return;
  runtime?.receiveParameterDeltas?.(changes);
};
window.addEventListener(
  'pagehide',
  () => {
    disposed = true;
    panel?.destroy();
    face?.dispose();
  },
  { once: true },
);
if (window.__manifoldPendingState) {
  const pending = window.__manifoldPendingState;
  delete window.__manifoldPendingState;
  window.manifoldEditorReceive(pending);
}
send({ kind: 'editor-ready' });
