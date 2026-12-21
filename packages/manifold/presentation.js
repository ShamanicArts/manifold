// @ts-self-types="./presentation.d.ts"
// Presentation-host support: the project, file and view helpers a UI layer
// (such as @shamanicarts/manifold-ui-web) needs to render a live project.
// Everything here runs on the control/UI side, never on the audio thread.
export { compositionOrder } from './composition.js';
export { isPresentationType, isResourceType, projectParameterValue } from './presentation-types.js';
export { evaluateProjectModules, prepareProjectModules } from './project-modules.js';
export { projectFileDataUrl } from './project-files.js';
export { evaluateSource } from './project-source.js';
export { validateWebView } from './web-view.js';
export { WORKSPACE_TYPES } from './workspace-types.js';
