import { dispatch, type Reply } from "./protocol";

export const MAX_FRAME_BYTES = 4096;
const invalid = (): Reply => ({ id: null, ok: false, error: "invalid_request" });

// Bounded byte framing before decoding. An oversized line is discarded through
// the next newline without allocating storage for the discarded bytes.
export class FrameReader {
  private readonly buffer = new Uint8Array(MAX_FRAME_BYTES);
  private readonly decoder = new TextDecoder("utf-8", { fatal: true });
  private length = 0;
  private oversized = false;

  *push(chunk: Uint8Array): Generator<Reply> {
    for (const byte of chunk) {
      if (byte === 10) {
        const reply = this.decode();
        this.length = 0;
        this.oversized = false;
        yield reply;
      } else if (!this.oversized) {
        if (this.length === MAX_FRAME_BYTES) {
          this.oversized = true;
        } else {
          this.buffer[this.length++] = byte;
        }
      }
    }
  }

  finish(): Reply | undefined {
    if (!this.length && !this.oversized) return;
    this.length = 0;
    this.oversized = false;
    return invalid(); // A request must end with LF.
  }

  private decode(): Reply {
    if (this.oversized) return invalid();
    const length = this.length && this.buffer[this.length - 1] === 13 ? this.length - 1 : this.length;
    try {
      return dispatch(this.decoder.decode(this.buffer.subarray(0, length)));
    } catch {
      return invalid();
    }
  }
}
