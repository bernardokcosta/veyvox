/**
 * The way from our own page to the app, for `Bridge`: Java hands over one end of a channel once
 * this page is there. It takes only text, so bytes are in base64. A message is who said it (only
 * from here), the bytes or nothing, and the JSON, a line each.
 */
new Promise((ready) => {
  const LONGEST_CALL = 0x8000;

  const write = (bytes) => {
    const all = new Uint8Array(bytes);
    let text = '';
    for (let at = 0; at < all.length; at += LONGEST_CALL) {
      text += String.fromCharCode(...all.subarray(at, at + LONGEST_CALL));
    }
    return btoa(text);
  };
  const read = (text) => Uint8Array.from(atob(text), (sign) => sign.charCodeAt(0)).buffer;

  // Nothing of others is in this page yet, so nobody else can say this.
  window.addEventListener('message', ({ ports: [port] }) => {
    const engine = {
      say(speaker, json, bytes) {
        port.postMessage(`${speaker}\n${bytes ? write(bytes) : ''}\n${json}`);
      },
      hear() {},
    };
    port.onmessage = ({ data }) => {
      const end = data.indexOf('\n');
      engine.hear(data.slice(end + 1), end > 0 ? read(data.slice(0, end)) : null);
    };
    ready(engine);
  }, { once: true });
})
