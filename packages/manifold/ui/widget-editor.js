// Native controls for the optional no-drag editors. The owner supplies a
// separate container so canvas positioning and pointer handling stay intact.
export function widgetEditor(element, container, label) {
  const disposers = [];
  function listen(target, event, handler) {
    target.addEventListener(event, handler);
    disposers.push(() => target.removeEventListener(event, handler));
  }
  function destroy() {
    for (const dispose of disposers.splice(0)) dispose();
  }
  if (!container) return { listen, destroy };
  if (container === element || element.contains(container)) {
    throw new TypeError('Place the editor outside the widget canvas container');
  }

  const group = document.createElement('div');
  group.className = 'mf-widget-editor';
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', label);
  Object.assign(group.style, {
    display: 'flex',
    flexWrap: 'wrap',
    alignItems: 'end',
    gap: '0.5rem',
  });
  container.append(group);
  disposers.push(() => group.remove());

  const status = document.createElement('span');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-live', 'polite');
  status.style.flexBasis = '100%';
  group.append(status);
  function field(tag, name) {
    const wrapper = document.createElement('label');
    wrapper.style.display = 'grid';
    wrapper.style.maxWidth = '100%';
    wrapper.textContent = name;
    const control = document.createElement(tag);
    control.setAttribute('aria-label', name);
    control.style.minHeight = '2.25rem';
    control.style.minWidth = '0';
    if (tag === 'input') {
      control.type = 'number';
      control.step = 'any';
      control.style.width = '8em';
    }
    wrapper.append(control);
    group.insertBefore(wrapper, status);
    return control;
  }
  function options(select, entries) {
    select.replaceChildren(
      ...entries.map(([value, label]) => {
        const option = document.createElement('option');
        option.value = String(value);
        option.textContent = label;
        return option;
      }),
    );
    select.disabled = !entries.length;
    select.value = String(entries[0]?.[0] ?? '');
  }
  function button(name, callback) {
    const control = document.createElement('button');
    control.type = 'button';
    control.textContent = name;
    control.style.minHeight = '2.25rem';
    listen(control, 'click', callback);
    group.insertBefore(control, status);
    return control;
  }
  return { listen, destroy, status, field, options, button };
}
