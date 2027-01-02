/** Draws boxes: that is all there is in the arena. */

const VERTEX = `#version 300 es
in vec3 corner; in vec3 face; in vec3 low; in vec3 high; in vec3 color;
uniform mat4 view; out vec3 shade;
void main() {
  gl_Position = view * vec4(mix(low, high, corner), 1.0);
  shade = color * (0.55 + 0.45 * max(0.0, dot(face, normalize(vec3(0.35, 0.85, 0.4)))));
}`;
const FRAGMENT = `#version 300 es
precision mediump float; in vec3 shade; out vec4 result;
void main() { result = vec4(shade, 1.0); }`;

/** Numbers of one box: its lowest corner, its highest one, and its color. */
const BOX = 9;
const MOST_BOXES = 128;
const SIGHT = 1.35;
const NEAR = 0.05;
const FAR = 90;

/** A cube as 36 corners, each with where its side looks. */
function cube() {
  const corners = [];
  for (let axis = 0; axis < 3; axis += 1) {
    for (const end of [0, 1]) {
      const at = (one, other) => {
        const corner = [0, 0, 0];
        corner[axis] = end;
        corner[(axis + 1) % 3] = one;
        corner[(axis + 2) % 3] = other;
        return corner;
      };
      const face = [0, 0, 0];
      face[axis] = 2 * end - 1;
      const around = [at(0, 0), at(1, 0), at(1, 1), at(0, 0), at(1, 1), at(0, 1)];
      for (const corner of end ? around : around.reverse()) corners.push(...corner, ...face);
    }
  }
  return new Float32Array(corners);
}

/** What somebody sees from here, looking there. */
function sight([x, y, z], yaw, pitch, aspect) {
  const [sy, cy, sp, cp] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
  const right = [cy, 0, -sy];
  const up = [sy * sp, cp, cy * sp];
  const back = [sy * cp, -sp, cy * cp];
  const scale = 1 / Math.tan(SIGHT / 2);
  const depth = (FAR + NEAR) / (NEAR - FAR);
  const away = (axis) => -(axis[0] * x + axis[1] * y + axis[2] * z);
  const columns = [0, 1, 2].map((at) => [
    (right[at] * scale) / aspect,
    up[at] * scale,
    back[at] * depth,
    -back[at],
  ]);
  const last = [
    (away(right) * scale) / aspect,
    away(up) * scale,
    away(back) * depth + (2 * FAR * NEAR) / (NEAR - FAR),
    -away(back),
  ];
  return new Float32Array([...columns.flat(), ...last]);
}

export function makeScene(canvas) {
  const gl = canvas.getContext('webgl2', { antialias: true, powerPreference: 'high-performance' });
  if (!gl) throw new Error('This needs WebGL 2.');
  const program = gl.createProgram();
  for (const [kind, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.CULL_FACE);
  gl.clearColor(0.42, 0.56, 0.74, 1);

  const attribute = (name, numbers, at, perBox) => {
    const place = gl.getAttribLocation(program, name);
    gl.enableVertexAttribArray(place);
    gl.vertexAttribPointer(place, 3, gl.FLOAT, false, numbers * 4, at * 4);
    gl.vertexAttribDivisor(place, perBox ? 1 : 0);
  };
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, cube(), gl.STATIC_DRAW);
  attribute('corner', 6, 0, false);
  attribute('face', 6, 3, false);
  const boxes = new Float32Array(BOX * MOST_BOXES);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, boxes.byteLength, gl.DYNAMIC_DRAW);
  attribute('low', BOX, 0, true);
  attribute('high', BOX, 3, true);
  attribute('color', BOX, 6, true);
  const view = gl.getUniformLocation(program, 'view');

  let count = 0;
  return {
    clear() {
      count = 0;
    },
    add(low, high, color) {
      if (count === MOST_BOXES) return;
      boxes.set(low, count * BOX);
      boxes.set(high, count * BOX + 3);
      boxes.set(color, count * BOX + 6);
      count += 1;
    },
    draw(from, yaw, pitch) {
      const [width, height] = [innerWidth, innerHeight].map((side) => Math.round(side * devicePixelRatio));
      if (!width || !height) return;
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
        gl.viewport(0, 0, width, height);
      }
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.uniformMatrix4fv(view, false, sight(from, yaw, pitch, width / height));
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, boxes, 0, count * BOX);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 36, count);
    },
  };
}
