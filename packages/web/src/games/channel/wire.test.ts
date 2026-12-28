import { describe, expect, it } from 'vitest';
import { bytesOf, frame, FrameReader, readMessage, writeData, writePing, writeSignal } from './wire';

const bytes = (...values: number[]) => Uint8Array.from(values);

describe('messages to and from the server', () => {
  it('says what a message carries and whom it is for', () => {
    expect([...writeData(255, false, bytes(7, 8))]).toEqual([1, 255, 7, 8]);
    expect([...writeData(3, true, new TextEncoder().encode('hi'))]).toEqual([3, 3, 104, 105]);
  });

  it('gives text back as text and bytes as bytes', () => {
    expect(readMessage(writeData(2, true, new TextEncoder().encode('olá')))).toEqual({ type: 'data', from: 2, data: 'olá' });
    const read = readMessage(writeData(2, false, bytes(1, 2)));
    expect(read).toMatchObject({ type: 'data', from: 2 });
    expect([...new Uint8Array((read as { data: ArrayBuffer }).data)]).toEqual([1, 2]);
  });

  it('finds the time of its own ping in the answer', () => {
    const answer = new Uint8Array(17);
    answer.set(writePing(1234.5));
    expect(readMessage(answer)).toEqual({ type: 'pong', sentAt: 1234.5 });
  });

  it('drops a signal that is no JSON, and what it does not know', () => {
    expect(readMessage(writeSignal(1, { a: 1 }))).toEqual({ type: 'signal', from: 1, signal: { a: 1 } });
    expect(readMessage(bytes(4, 1, 123))).toBeNull();
    expect(readMessage(bytes(99, 1))).toBeNull();
    expect(readMessage(bytes())).toBeNull();
  });

  it('takes text, buffers and views from a game, and nothing else', () => {
    const view = new Uint8Array([1, 2, 3, 4]).subarray(1, 3);
    expect([...bytesOf(view)!.bytes]).toEqual([2, 3]);
    expect(bytesOf('x')!.isText).toBe(true);
    expect(bytesOf({ byteLength: 3 })).toBeNull();
  });
});

describe('a stream', () => {
  it.each([1, 2, 3, 5, 64])('is taken apart when it comes in pieces of %i bytes', (size) => {
    const messages = [bytes(1, 2, 3), bytes(), bytes(4), new Uint8Array(20).fill(9)];
    const stream = messages.flatMap((message) => [...frame(message)]);
    const reader = new FrameReader();

    const read: number[][] = [];
    for (let at = 0; at < stream.length; at += size) {
      for (const message of reader.read(Uint8Array.from(stream.slice(at, at + size)))) {
        read.push([...message]);
      }
    }

    expect(read).toEqual(messages.map((message) => [...message]));
  });

  it('ends at a length that cannot be', () => {
    expect(() => [...new FrameReader().read(bytes(255, 255, 255, 255))]).toThrow(RangeError);
  });
});
