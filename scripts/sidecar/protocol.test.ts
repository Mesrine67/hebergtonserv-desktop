import { expect, test } from "bun:test";
import { dispatch } from "./protocol";
test("typed version handshake", () => {
  expect(dispatch('{"id":"a","version":1,"method":"diagnostic.version"}')).toEqual({id:"a",ok:true,result:{protocol:1,runtime:"bun"}});
});
test("reject malformed, oversized, unexpected fields and protocol versions", () => {
  for (const input of ["not json", "x".repeat(4097), '{"id":"a","version":2,"method":"diagnostic.version"}', '{"id":"a","version":1,"method":"diagnostic.version","extra":true}']) expect(dispatch(input)).toEqual({id:null,ok:false,error:"invalid_request"});
});
test("reject unknown methods", () => {
  expect(dispatch('{"id":"a","version":1,"method":"unknown"}')).toEqual({id:"a",ok:false,error:"unsupported_method"});
});

import { FrameReader, MAX_FRAME_BYTES } from "./framing";
const encoder = new TextEncoder();
const handshake = '{"id":"frame","version":1,"method":"diagnostic.version"}';
const invalid = { id: null, ok: false, error: "invalid_request" };

test("framing accepts fragmented lines and CRLF", () => {
  const reader = new FrameReader();
  const data = encoder.encode(handshake + "\r\n" + handshake + "\n");
  expect([...reader.push(data.subarray(0, 12))]).toEqual([]);
  const replies = [...reader.push(data.subarray(12))];
  expect(replies).toHaveLength(2);
  expect(replies.every(reply => reply.ok && reply.id === "frame")).toBe(true);
  expect(reader.finish()).toBeUndefined();
});

test("oversized frames are discarded and the next line resynchronizes", () => {
  const reader = new FrameReader();
  const chunk = new Uint8Array(MAX_FRAME_BYTES).fill(120);
  for (let i = 0; i < 32; i++) expect([...reader.push(chunk)]).toEqual([]);
  expect([...reader.push(encoder.encode("\n" + handshake + "\n"))]).toEqual([
    invalid,
    { id: "frame", ok: true, result: { protocol: 1, runtime: "bun" } },
  ]);
});

test("invalid UTF-8 and unfinished frames are rejected", () => {
  const reader = new FrameReader();
  expect([...reader.push(Uint8Array.from([0xff, 10]))]).toEqual([invalid]);
  expect([...reader.push(encoder.encode(handshake))]).toEqual([]);
  expect(reader.finish()).toEqual(invalid);
  expect(reader.finish()).toBeUndefined();
});
