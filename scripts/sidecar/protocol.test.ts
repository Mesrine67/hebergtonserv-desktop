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
