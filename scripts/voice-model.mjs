#!/usr/bin/env node
// Packs the weights of DeepFilterNet3 for `crates/voice`, which runs the model itself.
//
//   node scripts/voice-model.mjs <folder with enc.onnx, erb_dec.onnx and df_dec.onnx>
//
// The three files are in `models/DeepFilterNet3_onnx.tar.gz` of
// https://github.com/Rikorose/DeepFilterNet (commit d375b2d, MIT or Apache-2.0). What comes out
// is every weight as a half (binary16, little endian), in the order in which
// `crates/voice/src/deep/network.rs` reads them.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const TARGET = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'crates', 'voice', 'model', 'deep-filter-net-3.bin');
const HIDDEN = 256;
const GATES = 3;
const FLOAT = 1;
const VARINT = 0;
const DOUBLE = 1;
const BYTES = 2;
const SINGLE = 5;

/** The fields of a message of protocol buffers, as `[number, value]`. */
function fields(buffer) {
  const found = [];
  let at = 0;
  const varint = () => {
    let value = 0n;
    for (let shift = 0n; ; shift += 7n) {
      const byte = buffer[at++];
      value |= BigInt(byte & 127) << shift;
      if (byte < 128) return Number(BigInt.asIntN(64, value));
    }
  };
  const take = (length) => {
    at += length;
    return buffer.subarray(at - length, at);
  };
  while (at < buffer.length) {
    const key = varint();
    const kind = key & 7;
    if (kind === VARINT) found.push([key >> 3, varint()]);
    else if (kind === BYTES) found.push([key >> 3, take(varint())]);
    else if (kind === SINGLE) found.push([key >> 3, take(4)]);
    else if (kind === DOUBLE) found.push([key >> 3, take(8)]);
    else throw new Error(`Unknown kind of field: ${kind}`);
  }
  return found;
}

const all = (message, number) => message.filter(([it]) => it === number).map(([, value]) => value);
const first = (message, number) => all(message, number)[0];
const text = (message, number) => String(first(message, number) ?? '');

function tensor(buffer) {
  const message = fields(buffer);
  const raw = first(message, 9);
  if (first(message, 2) !== FLOAT || !raw) return undefined;
  return new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
}

/** The steps of a model that have weights, in their order, each with its weights. */
function steps(file) {
  const graph = fields(first(fields(fs.readFileSync(file)), 7));
  const known = new Map(all(graph, 5).map((it) => [text(fields(it), 8), tensor(it)]));
  const nodes = all(graph, 1).map((it) => {
    const node = fields(it);
    return { kind: text(node, 4), takes: all(node, 1).map(String), gives: all(node, 2).map(String), node };
  });
  for (const { kind, gives, node } of nodes) {
    if (kind === 'Constant') known.set(gives[0], tensor(first(fields(first(node, 5)), 5)));
  }
  const weighs = ['Conv', 'ConvTranspose', 'Einsum', 'GRU', 'MatMul'];
  return nodes.filter(({ kind }) => weighs.includes(kind)).map(({ kind, takes, gives }) => {
    const weights = takes.map((it) => known.get(it)).filter(Boolean);
    const bias = nodes.find((it) => kind === 'MatMul' && it.kind === 'Add' && it.takes.includes(gives[0]));
    return { kind, weights: bias ? [...weights, known.get(bias.takes[0])] : weights };
  });
}

/** From a row for each output to a row for each input: that is how they are multiplied. */
function turned(weights, outputs) {
  const inputs = weights.length / outputs;
  return weights.map((_, at) => weights[(at % outputs) * inputs + Math.floor(at / outputs)]);
}

const source = process.argv[2];
if (!source) {
  console.error('Usage: node scripts/voice-model.mjs <folder of the three ONNX files>');
  process.exit(1);
}
const read = (name) => steps(path.join(source, `${name}.onnx`));
// What the only product of matrices there gives is used by nothing.
const filter = read('df_dec').filter(({ kind }) => kind !== 'MatMul');
const packed = [...read('enc'), ...read('erb_dec'), ...filter].flatMap(({ kind, weights }) => {
  if (kind !== 'GRU') return weights;
  const [input, state, biases] = weights;
  return [turned(input, GATES * HIDDEN), turned(state, GATES * HIDDEN), biases];
});
const halves = new DataView(new ArrayBuffer(2 * packed.reduce((sum, it) => sum + it.length, 0)));
let at = 0;
for (const weight of packed.flatMap((it) => [...it])) {
  halves.setFloat16(at, weight, true);
  at += 2;
}
fs.mkdirSync(path.dirname(TARGET), { recursive: true });
fs.writeFileSync(TARGET, new Uint8Array(halves.buffer));
console.log(`${halves.byteLength} bytes, sha256 ${createHash('sha256').update(new Uint8Array(halves.buffer)).digest('hex')}`);
