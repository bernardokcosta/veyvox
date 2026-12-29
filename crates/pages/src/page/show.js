/** Shows the page of others. `guest` is written by `own.rs`. */
function show(engine, guest) {
  const frame = document.createElement('iframe');
  for (const [name, value] of guest.attributes) {
    frame.setAttribute(name, value);
  }
  // Whoever clicks into this page means the one in the frame, and so do keys.
  const focus = () => frame.focus();
  frame.addEventListener('load', focus);
  window.addEventListener('focus', focus);
  if (guest.assets) {
    new Bridge(engine, frame, guest.assets);
  }
  document.body.append(frame);
}
